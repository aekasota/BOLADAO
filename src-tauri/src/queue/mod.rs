use crate::args::ExecContext;
use crate::bins::BinManager;
use crate::classify::{classify_url, normalize_url_for_dedup, SourceKind};
use crate::cookies::prepare_cookie_source;
use crate::gamemode::GameModeMonitor;
use crate::job::{
    execute_job_pipeline, job_temp_dir, staging_dir, ActiveJobHandle, Job, JobState, Progress,
    SourceMeta,
};
use crate::library::{analyze_completed_file, LibraryEntry, LibraryStore};
use crate::limiter::BandwidthLimiter;
use crate::paths::{app_config_dir, cleanup_stale_temp_dirs};
use crate::probe::{cache_thumbnail_to_disk, is_kept_cover, PlaylistEntryPreview};
use crate::settings::AppSettings;
use crate::spec::DownloadSpec;
use crate::winproc::{JobGroup, ProcessPriority};
use chrono::Utc;
use parking_lot::{Mutex, RwLock};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::window::{ProgressBarState, ProgressBarStatus};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_notification::NotificationExt;
use tokio::sync::Notify;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EnqueueRequest {
    #[serde(default)]
    pub at: Option<i64>,
    #[serde(default)]
    pub delivery: Option<crate::mobile::Delivery>,
    pub url: String,
    pub title: Option<String>,
    pub channel_or_artist: Option<String>,
    pub thumb_url: Option<String>,
    pub duration_s: Option<f64>,
    pub estimated_bytes: Option<u64>,
    pub extractor_key: Option<String>,
    pub spec: DownloadSpec,
    pub high_priority: bool, // Ctrl+Enter = Baixar agora (top of queue)
    pub force_duplicate: bool,
    pub group_id: Option<Uuid>,
    #[serde(default)]
    pub collection_url: Option<String>,
    pub group_title: Option<String>,
    pub playlist_index: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum EnqueueOutcome {
    Enqueued { jobs: Vec<Job> },
    AlreadyQueued { existing_id: Uuid },
    AlreadyInLibrary { entry: LibraryEntry },
}

mod follow_store;
mod receipts;
pub struct QueueManager {
    db: Mutex<Connection>,
    jobs: RwLock<Vec<Job>>,
    active_handles: Mutex<HashMap<Uuid, Arc<ActiveJobHandle>>>,
    group_sizes: RwLock<HashMap<Uuid, usize>>,
    scheduler_notify: Notify,
    bins: Arc<BinManager>,
    limiter: Arc<BandwidthLimiter>,
    gamemode: Arc<GameModeMonitor>,
    library: Arc<LibraryStore>,
    settings: Arc<RwLock<AppSettings>>,
    app_handle: RwLock<Option<AppHandle>>,
    completed_since_notify: Mutex<(usize, Instant)>,
    /// Job folders whose deletion waits for a file to be released.
    pending_dirs: PendingDirs,
    /// The app is closing: workers stop and nothing new starts.
    stopping: AtomicBool,
    /// Jobs whose retained files are being kept or discarded right now.
    originals: Mutex<std::collections::HashSet<Uuid>>,
    /// How the queue's database opened: a degraded session records Library entries through the
    /// Library's own store (F10-12).
    health: crate::ipc::startup::StoreHealth,
    /// This profile's mark in the job folders it creates (F10-3).
    profile_tag: String,
}

/// One "keep" or "discard" at a time per job: a double click, or the phone and the PC together,
/// never publishes twice.
struct OriginalClaim<'a>(&'a Mutex<std::collections::HashSet<Uuid>>, Uuid);

impl Drop for OriginalClaim<'_> {
    fn drop(&mut self) {
        self.0.lock().remove(&self.1);
    }
}

pub(crate) static RESERVE: Mutex<()> = Mutex::new(());
static UNREADABLE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
static EVENTS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static PAYLOAD: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static PEAK: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
pub fn measurements() -> serde_json::Value {
    serde_json::json!({"count":EVENTS.load(Ordering::Relaxed),"bytes":PAYLOAD.load(Ordering::Relaxed),"maxBytes":PEAK.load(Ordering::Relaxed)})
}
pub fn unreadable_count() -> usize {
    UNREADABLE.load(Ordering::Relaxed)
}

pub(crate) fn intent(
    spec: &DownloadSpec,
    delivery: Option<&crate::mobile::Delivery>,
) -> Result<String, String> {
    let mut normalized = spec.clone();
    normalized.normalize_download();
    // A temporary destination includes a job UUID and must not defeat deduplication.
    if delivery.is_some_and(|d| d.temporary) {
        normalized.output_root.clear()
    }
    normalized.use_download_archive = false;
    serde_json::to_string(&(normalized, delivery)).map_err(|e| e.to_string())
}

impl QueueManager {
    /// The profile's queue. It opens even over a read-only or damaged database; only an
    /// error building an empty in-memory one fails.
    pub fn open_default(
        bins: Arc<BinManager>,
        limiter: Arc<BandwidthLimiter>,
        gamemode: Arc<GameModeMonitor>,
        library: Arc<LibraryStore>,
        settings: Arc<RwLock<AppSettings>>,
    ) -> Result<Arc<Self>, String> {
        crate::ipc::startup::prepare_profile();
        let db_path = app_config_dir().join("boladao.db");
        let (mgr, health) = Self::open_at(&db_path, bins, limiter, gamemode, library, settings)?;
        crate::ipc::startup::record_health(crate::ipc::startup::Store::Queue, health);
        Ok(mgr)
    }

    /// Opens the queue stored at `db_path`, with its health. `open_default` uses the
    /// profile's database; integration tests use a temporary one.
    pub fn open_at(
        db_path: &Path,
        bins: Arc<BinManager>,
        limiter: Arc<BandwidthLimiter>,
        gamemode: Arc<GameModeMonitor>,
        library: Arc<LibraryStore>,
        settings: Arc<RwLock<AppSettings>>,
    ) -> Result<(Arc<Self>, crate::ipc::startup::StoreHealth), String> {
        let (conn, (mut loaded_jobs, unreadable), health) =
            crate::ipc::startup::open_store(db_path, init_queue_db)?;
        UNREADABLE.store(unreadable, Ordering::Relaxed);
        // Jobs that were active when the app closed return as `Queued` and resume `.part`!
        for j in &mut loaded_jobs {
            j.remote_origin = j
                .remote_origin
                .or_else(|| j.delivery.as_ref().filter(|d| d.remote).map(|d| d.device));
            if j.state.is_active() {
                j.state = JobState::Queued;
                j.progress.stage = tr!(
                    "Na fila (retomando)",
                    "Queued (resuming)",
                    "En cola (reanudando)"
                );
                j.progress.speed_bps = 0;
                j.progress.eta_s = None;
                // The job resumes either way; a failed write only repeats this next time.
                if let Err(e) = persist_job_row(&conn, j) {
                    eprintln!("[boladao] {e}");
                }
            }
        }

        let mut group_sizes: HashMap<Uuid, usize> = HashMap::new();
        for j in &loaded_jobs {
            if let Some(gid) = j.group_id {
                *group_sizes.entry(gid).or_insert(0) += 1;
            }
        }

        let mgr = Arc::new(Self {
            db: Mutex::new(conn),
            jobs: RwLock::new(loaded_jobs),
            active_handles: Mutex::new(HashMap::new()),
            group_sizes: RwLock::new(group_sizes),
            scheduler_notify: Notify::new(),
            bins,
            limiter,
            gamemode,
            library,
            settings,
            app_handle: RwLock::new(None),
            completed_since_notify: Mutex::new((0, Instant::now())),
            pending_dirs: PendingDirs::default(),
            stopping: AtomicBool::new(false),
            originals: Mutex::new(Default::default()),
            health,
            profile_tag: crate::paths::profile_tag_for(db_path.parent().unwrap_or(db_path)),
        });

        // Folders of jobs that no longer exist go away off the main thread: a destination on a
        // slow or disconnected drive must not hold the window.
        // A queue that was not read in full cannot tell whose folders those are (F10-1).
        if health != crate::ipc::startup::StoreHealth::Ok || unreadable > 0 {
            eprintln!("[boladao] Fila não lida por inteiro: a limpeza do .boladao-tmp fica para a próxima abertura.");
        } else {
            let reconcile = mgr.clone();
            tokio::task::spawn_blocking(move || reconcile.reconcile_temp_dirs());
        }
        let cleanup = mgr.clone();
        tokio::spawn(async move { cleanup.cleanup_loop().await });
        let mgr_bg = mgr.clone();
        tokio::spawn(async move {
            mgr_bg.scheduler_loop().await;
        });

        Ok((mgr, health))
    }

    /// Startup: deletes job folders no queued job can use (removed, finished or canceled jobs,
    /// including a publication whose release failed), then the empty `.boladao-tmp` of folders
    /// where nothing can resume.
    fn reconcile_temp_dirs(&self) {
        let (roots, jobs, idle) = {
            let cfg = self.settings.read();
            let list = self.jobs.read();
            let defaults = [cfg.music_root.as_path(), cfg.video_root.as_path()];
            let roots: BTreeSet<PathBuf> = list
                .iter()
                .map(|j| j.spec.output_root.as_path())
                .chain(defaults)
                .map(Path::to_path_buf)
                .collect();
            let jobs: Vec<(Uuid, JobState)> = list.iter().map(|j| (j.id, j.state)).collect();
            let idle = idle_temp_roots(
                list.iter().map(|j| (j.spec.output_root.as_path(), j.state)),
                defaults,
            );
            (roots, jobs, idle)
        };
        for dir in stale_job_dirs(roots.iter().map(PathBuf::as_path), &jobs, &self.profile_tag) {
            // A job retried or added since the snapshot may own it now: checked again under the
            // folders' lock, right before deleting.
            let Some(name) = dir.file_name().map(|n| n.to_string_lossy().into_owned()) else {
                continue;
            };
            self.pending_dirs.discard_if(dir, || {
                let current: Vec<(Uuid, JobState)> =
                    self.jobs.read().iter().map(|j| (j.id, j.state)).collect();
                !job_dir_in_use(&name, &current)
            });
        }
        // A finished Studio job releases its stage the way the Studio does after a commit.
        let finished: Vec<Job> = self
            .jobs
            .read()
            .iter()
            .filter(|j| j.local.is_some() && j.state == JobState::Done)
            .cloned()
            .collect();
        for job in &finished {
            crate::studio::release_stage(job);
        }
        cleanup_stale_temp_dirs(&idle);
    }

    /// Retries the job folders a locked file kept, every 30 s while there are any.
    async fn cleanup_loop(self: Arc<Self>) {
        loop {
            if self.pending_dirs.len() == 0 {
                self.pending_dirs.wake.notified().await;
            }
            tokio::time::sleep(Duration::from_secs(30)).await;
            let me = self.clone();
            let _ = tokio::task::spawn_blocking(move || me.pending_dirs.retry()).await;
        }
    }

    /// Everything a canceled or removed job left in `.boladao-tmp`: its folder and, for a public
    /// 1.3.0 job, the partial files it wrote loose (M2), unless another job of the same media
    /// can still resume them.
    fn discard_job_files(&self, job: &Job) {
        // A job that never finished leaves nothing in the destination (F10-4): what an unfinished
        // publication placed there goes too, each file checked against the manifest.
        if job.state != JobState::Done && job.private_work && job.local.is_none() {
            let root = &job.spec.output_root;
            crate::paths::publication::unpublish(&staging_dir(job.id, root, true), root);
        }
        self.pending_dirs.discard(job_dir(job));
        if job.private_work || job.local.is_some() {
            return;
        }
        let Some(id) = media_id(job) else {
            return;
        };
        let shared = self.jobs.read().iter().any(|other| {
            other.id != job.id
                && other.state.keeps_partial_files()
                && media_id(other).as_deref() == Some(id.as_str())
        });
        if shared {
            return;
        }
        let tmp = job.spec.output_root.join(crate::paths::TEMP_SUBDIR_NAME);
        for file in loose_partials(&tmp, &id) {
            let _ = fs::remove_file(file);
        }
    }

    /// FFmpeg's features once the engines have been probed.
    fn probed_capabilities(&self) -> Option<crate::bins::FfmpegCapabilities> {
        let status = self.bins.status();
        status.ready.then_some(status.capabilities)
    }

    /// The downloaded files the Workshop could not convert go to the destination as they
    /// are, and the job finishes with them.
    pub async fn keep_original(self: &Arc<Self>, id: Uuid) -> Result<(), String> {
        let _claim = self.claim_original(id)?;
        let job = self.retained_job(id)?;
        let me = self.clone();
        let (job, entry) = tokio::task::spawn_blocking(move || me.publish_original(job))
            .await
            .map_err(|_| "worker".to_string())??;
        self.emit_queue_changed();
        self.update_taskbar_progress();
        if let Some(app) = self.app_handle.read().clone() {
            let _ = app.emit("job:completed", &job.id);
        }
        self.wake_scheduler();
        if let Some(entry) = entry {
            let me = self.clone();
            tokio::spawn(async move { me.measure(entry).await });
        }
        Ok(())
    }

    /// "Keep" or "discard" is running on `id`: the other commands wait for it (F10-11).
    fn refuse_while_handled(&self, id: Uuid) -> Result<(), String> {
        if self.originals.lock().contains(&id) {
            return Err(tr!(
                "Este item já está sendo tratado.",
                "This item is already being handled.",
                "Este elemento ya se está procesando."
            ));
        }
        Ok(())
    }

    /// The job is back in the queue: a pending deletion of its folder must not run (F10-2).
    fn reclaim_folder(&self, id: Uuid) {
        if let Some(job) = self.get_job(id).filter(|j| j.state == JobState::Queued) {
            self.pending_dirs.forget(&job_dir(&job));
        }
    }

    fn claim_original(&self, id: Uuid) -> Result<OriginalClaim<'_>, String> {
        if !self.originals.lock().insert(id) {
            return Err(tr!(
                "Este item já está sendo tratado.",
                "This item is already being handled.",
                "Este elemento ya se está procesando."
            ));
        }
        Ok(OriginalClaim(&self.originals, id))
    }

    /// A failed download that still holds the files its Workshop step could not convert.
    fn retained_job(&self, id: Uuid) -> Result<Job, String> {
        self.get_job(id)
            .filter(|j| {
                j.state == JobState::Failed
                    && j.local.is_none()
                    && j.private_work
                    && j.delivery.is_none()
                    && !j.retained.is_empty()
            })
            .filter(|_| !self.active_handles.lock().contains_key(&id))
            .ok_or_else(|| {
                tr!(
                    "Este item não guarda mais o arquivo original.",
                    "This item no longer keeps the original file.",
                    "Este elemento ya no guarda el archivo original."
                )
            })
    }

    /// Publishes the retained files as the pipeline would have, then commits the job as done
    /// with its Library entry and lets its folder go.
    fn publish_original(&self, mut job: Job) -> Result<(Job, Option<LibraryEntry>), String> {
        let root = job.spec.output_root.clone();
        let out = staging_dir(job.id, &root, true);
        // What is really there (W2-I1): a conversion may have replaced the download before a
        // later step failed. Nothing is deleted when nothing can be kept.
        job.retained = crate::job::kept_after_failure(&out, &job.retained);
        if job.retained.is_empty() {
            return Err(tr!(
                "Este item não guarda mais o arquivo original.",
                "This item no longer keeps the original file.",
                "Este elemento ya no guarda el archivo original."
            ));
        }
        // Only a run's intermediates are dropped; every other file is published.
        for file in crate::paths::walk_files(&out) {
            if crate::workshop::is_intermediate(&file) {
                let _ = fs::remove_file(&file);
            }
        }
        let primary = job.retained.first().cloned().unwrap_or_default();
        let moved = crate::paths::publication::publish(&out, &root, &primary).map_err(|e| {
            tr!(
                "Não foi possível mover o original para o destino: {e}",
                "Could not move the original to the destination: {e}",
                "No se pudo mover el original al destino: {e}"
            )
        })?;
        job.outputs = job
            .retained
            .iter()
            .filter_map(|kept| {
                moved
                    .iter()
                    .find(|(from, _)| crate::paths::same_path(from, kept))
                    .map(|(_, to)| to.clone())
            })
            .collect();
        job.retained.clear();
        job.state = JobState::Done;
        job.error = None;
        job.finished_at = Some(Utc::now());
        job.progress.pct = 1.;
        job.progress.stage = tr!(
            "Concluído com o original",
            "Done with the original",
            "Terminado con el original"
        );
        let size = job
            .outputs
            .first()
            .and_then(|p| fs::metadata(p).ok())
            .map_or(0, |m| m.len());
        let fingerprints: Vec<Option<String>> =
            crate::paths::publication::fingerprints(&out, &root, &job.outputs)
                .map(|all| all.into_iter().map(Some).collect())
                .unwrap_or_else(|| {
                    job.outputs
                        .iter()
                        .map(|p| crate::library::sample_hash(p))
                        .collect()
                });
        let entry = library_entry(&job, size, &fingerprints);
        self.commit_result(&job, entry.as_ref())?;
        crate::maintenance::record_result(&job);
        self.pending_dirs.discard(job_temp_dir(job.id, &root, true));
        Ok((job, entry))
    }

    /// The downloaded files the Workshop could not convert are deleted; the job stays
    /// failed and can be retried.
    pub fn discard_original(&self, id: Uuid) -> Result<(), String> {
        let _claim = self.claim_original(id)?;
        let job = self.retained_job(id)?;
        self.mutate_job_checked(id, |j| j.retained.clear())?;
        let root = &job.spec.output_root;
        crate::paths::publication::unpublish(&staging_dir(id, root, true), root);
        self.pending_dirs
            .discard(job_temp_dir(id, &job.spec.output_root, job.private_work));
        Ok(())
    }

    /// Job folders waiting for a file to be released, for the diagnostic report.
    pub fn pending_cleanup(&self) -> usize {
        self.pending_dirs.len()
    }

    pub fn bind_app_handle(self: &Arc<Self>, app: AppHandle) {
        *self.app_handle.write() = Some(app);
        self.wake_scheduler();
        // A playlist queued right before the app closed.
        let jobs = self.jobs.read().clone();
        self.cache_covers(&jobs);
    }

    /// The items of a playlist bring the site's address of their cover, and the interface only
    /// shows what the app keeps: the covers of the waiting jobs come in, a few at a time and in
    /// the order given. A cover that doesn't come leaves the job as it was.
    pub fn cache_covers(self: &Arc<Self>, jobs: &[Job]) {
        let missing: Vec<(Uuid, String)> = jobs
            .iter()
            .filter(|j| !j.state.is_terminal() && j.remote_origin.is_none())
            .filter_map(|j| Some((j.id, j.thumb_url.clone()?)))
            .filter(|(_, url)| !is_kept_cover(url))
            .collect();
        if missing.is_empty() {
            return;
        }
        let me = self.clone();
        tauri::async_runtime::spawn(async move {
            let mut told: Option<Instant> = None;
            for batch in missing.chunks(6) {
                if me.stopping.load(Ordering::SeqCst) {
                    return;
                }
                let waiting: Vec<&(Uuid, String)> = {
                    let list = me.jobs.read();
                    let waits = |id| list.iter().any(|j| j.id == id && !j.state.is_terminal());
                    batch.iter().filter(|(id, _)| waits(*id)).collect()
                };
                let proxy = me.limiter.proxy_url();
                let covers = waiting
                    .iter()
                    .map(|(_, url)| cache_thumbnail_to_disk(url, proxy.as_deref()));
                let covers = futures_util::future::join_all(covers).await;
                for ((id, _), cover) in waiting.iter().zip(covers) {
                    if cover.is_some() {
                        let _ = me.save_change(*id, |j| j.thumb_url = cover);
                    }
                }
                // The whole queue goes in each event: a long playlist shows up in steps.
                if told.is_none_or(|t| t.elapsed() > Duration::from_secs(2)) {
                    told = Some(Instant::now());
                    me.emit_queue_changed();
                }
            }
            me.emit_queue_changed();
        });
    }

    pub fn wake_scheduler(&self) {
        self.scheduler_notify.notify_one();
    }

    /// Every source due for a check, oldest first.
    pub fn due_follows(&self) -> Vec<String> {
        let moved = follow_store::retime(&self.db.lock(), Utc::now().timestamp_millis());
        if matches!(moved, Ok(true)) {
            if let Some(app) = self.app_handle.read().clone() {
                let _ = app.emit_to("main", "follow:changed", ());
            }
        }
        if !self.bins.status().ready
            || self.gamemode.status().active
            || !self.settings.read().agenda.current().0
        {
            return Vec::new();
        }
        follow_store::due(&self.db.lock(), Utc::now().timestamp_millis()).unwrap_or_default()
    }
    pub fn scan_source(&self, id: &str) -> Result<Option<serde_json::Value>, String> {
        follow_store::scan_row(&self.db.lock(), id)
    }
    pub fn append_page(
        &self,
        id: &str,
        before: &serde_json::Value,
        row: &mut serde_json::Value,
    ) -> Result<usize, String> {
        follow_store::append_page(&mut self.db.lock(), id, before, row)
    }
    pub fn follow_row(&self, id: &str) -> Result<Option<serde_json::Value>, String> {
        follow_store::get(&self.db.lock(), id)
    }
    pub fn confirmed_review(
        &self,
        id: &str,
        version: Option<&str>,
    ) -> Result<serde_json::Value, String> {
        // Hold the same lock across the version check and capture of the selected rows.
        follow_store::confirmed_review(&self.db.lock(), id, version)
    }
    pub fn follow_history(&self, id: &str, offset: u32) -> Result<Vec<serde_json::Value>, String> {
        follow_store::history(&self.db.lock(), id, offset)
    }
    pub fn follow_summaries(&self) -> Result<Vec<serde_json::Value>, String> {
        follow_store::summaries(&self.db.lock())
    }
    pub fn follow_page(
        &self,
        id: &str,
        after: Option<(i64, i64)>,
    ) -> Result<serde_json::Value, String> {
        follow_store::page(&self.db.lock(), id, after)
    }
    pub(crate) fn create_follow(&self, row: serde_json::Value) -> Result<(), String> {
        let mut db = self.db.lock();
        let tx = db.transaction().map_err(|e| e.to_string())?;
        let id = row["id"].as_str().ok_or("id")?;
        let url = row["url"].as_str().ok_or("url")?;
        if !crate::follow::valid_follow_url(url) {
            return Err("invalid_url".into());
        }
        let exists:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM follow_sources WHERE id=? OR json_extract(meta,'$.url')=?)",params![id,url],|r|r.get(0)).map_err(|e|e.to_string())?;
        if exists {
            return Err("duplicate".into());
        }
        follow_store::put(&tx, None, row)?;
        tx.commit().map_err(|e| e.to_string())
    }
    pub fn patch_follow(
        &self,
        id: &str,
        patch: Option<serde_json::Value>,
        expected: Option<&serde_json::Value>,
    ) -> Result<(), String> {
        use serde_json::{json, Value};
        let mut db = self.db.lock();
        let tx = db.transaction().map_err(|e| e.to_string())?;
        let current = follow_store::get(&tx, id)?;
        if expected.is_some() && current.as_ref() != expected {
            return Err("changed".into());
        }
        if let Some(p) = patch {
            if current.is_none() && (p["id"] != id || !p["url"].is_string()) {
                return Err("removed".into());
            }
            if p.get("url").is_some()
                && !p["url"]
                    .as_str()
                    .is_some_and(crate::follow::valid_follow_url)
            {
                return Err("invalid_url".into());
            }
            let mut row = current.clone().unwrap_or_else(|| json!({}));
            if expected.is_none() {
                if [
                    "url",
                    "min",
                    "max",
                    "include",
                    "exclude",
                    "shorts",
                    "live",
                    "premieres",
                    "since",
                ]
                .iter()
                .any(|k| p.get(*k).is_some() && p[*k] != row[*k])
                {
                    row["cursor"] = Value::Null;
                }
                if ["spec", "presetId", "pending", "url"]
                    .iter()
                    .any(|k| p.get(*k).is_some())
                {
                    row["reservation"] = Value::Null;
                }
            }
            row.as_object_mut()
                .ok_or("invalid")?
                .extend(p.as_object().ok_or("invalid")?.clone());
            if row["id"] != id {
                return Err("invalid".into());
            }
            follow_store::put(&tx, current.as_ref(), row)?;
        } else {
            follow_store::remove(&tx, id)?
        }
        tx.commit().map_err(|e| e.to_string())
    }
    pub fn wait_reasons(&self) -> HashMap<Uuid, Vec<String>> {
        self.wait_reasons_for(None)
    }
    fn wait_reasons_for(&self, device: Option<Uuid>) -> HashMap<Uuid, Vec<String>> {
        let cfg = self.settings.read().clone();
        let game = self.gamemode.status().active;
        let (window, battery, _) = cfg.agenda.conditions();
        let cap = if game {
            cfg.game_concurrency
        } else {
            cfg.global_concurrency
        }
        .clamp(1, 6);
        let jobs = self.jobs.read();
        let mut hosts = HashMap::new();
        let mut active = 0;
        for j in jobs.iter().filter(|j| j.state.is_active()) {
            active += 1;
            *hosts
                .entry(normalize_host_bucket(&j.source.platform_id))
                .or_insert(0usize) += 1;
        }
        let now = Utc::now().timestamp();
        let mut reasons = HashMap::new();
        for job in jobs
            .iter()
            .filter(|j| matches!(j.state, JobState::Queued | JobState::Paused))
            .filter(|j| {
                device.is_none_or(|id| {
                    j.remote_origin == Some(id)
                        || j.delivery.as_ref().is_some_and(|d| d.device == id)
                })
            })
        {
            let host = normalize_host_bucket(&job.source.platform_id);
            let local = job.local.is_some();
            let host_max = if local {
                1
            } else {
                cfg.host_concurrency.get(&host).copied().unwrap_or(2)
            };
            let mut why = vec![];
            if job.state == JobState::Paused {
                why.push(tr!("Em pausa", "Paused", "En pausa"))
            }
            if job.not_before.is_some_and(|t| t > now) {
                why.push(tr!("Agendado", "Scheduled", "Programado"))
            }
            if window && !job.outside_once {
                why.push(tr!(
                    "Fora do horário",
                    "Outside schedule",
                    "Fuera de horario"
                ))
            }
            if battery {
                why.push(tr!("Na bateria", "On battery", "Con batería"))
            }
            if local && game && cfg.game_pause_workshop {
                why.push(tr!("Modo Jogo", "Game Mode", "Modo Juego"))
            }
            if active >= cap {
                why.push(tr!(
                    "Limite simultâneo",
                    "Concurrency limit",
                    "Límite simultáneo"
                ))
            }
            if hosts.get(&host).copied().unwrap_or(0) >= host_max {
                why.push(if local {
                    tr!("Oficina em uso", "Workshop busy", "Taller ocupado")
                } else {
                    tr!("Limite do site", "Site limit", "Límite del sitio")
                })
            }
            if !why.is_empty() {
                reasons.insert(job.id, why);
            }
        }
        reasons
    }
    pub fn snapshot(&self) -> Vec<Job> {
        self.jobs.read().clone()
    }

    pub fn public_snapshot(&self) -> Vec<Job> {
        self.jobs.read().iter().map(Job::without_log).collect()
    }
    pub fn job_log(&self, id: Uuid) -> Vec<String> {
        self.jobs
            .read()
            .iter()
            .find(|j| j.id == id)
            .map(|j| j.log_tail.iter().cloned().collect())
            .unwrap_or_default()
    }

    pub fn for_device(&self, id: Uuid) -> Vec<serde_json::Value> {
        // Reuse the same translated, path-free reasons as the desktop queue.
        // Avoid evaluating schedule and battery status for idle connections.
        let waiting = self.jobs.read().iter().any(|j| {
            matches!(j.state, JobState::Queued | JobState::Paused)
                && (j.remote_origin == Some(id)
                    || j.delivery.as_ref().is_some_and(|d| d.device == id))
        });
        let reasons = waiting.then(|| self.wait_reasons_for(Some(id)));
        self.jobs.read().iter().filter_map(|j|{
            let remote=j.remote_origin==Some(id);
            if !remote && !j.delivery.as_ref().is_some_and(|d|d.device==id){return None;}
            Some(serde_json::json!({"id":j.id,"title":j.title,"state":j.state,"localOnly":remote && j.delivery.is_none(),"at":j.not_before,"remote":remote,"retry":remote && j.attempts<4 && j.state==JobState::Failed,
                "waiting":reasons.as_ref().and_then(|r|r.get(&j.id)),
                "progress":j.progress.pct,"speed":j.progress.speed_bps,"eta":j.progress.eta_s,"format":j.format_badge(),
                "error":j.error.as_ref().map(|e|&e.code)}))
        }).collect()
    }

    /// The phones with something still to come: a download of theirs that has not ended.
    pub(crate) fn expected_by(&self) -> std::collections::HashSet<Uuid> {
        self.jobs
            .read()
            .iter()
            .filter(|j| !j.state.is_terminal())
            .flat_map(|j| [j.remote_origin, j.delivery.as_ref().map(|d| d.device)])
            .flatten()
            .collect()
    }

    pub fn has_active_jobs(&self) -> bool {
        self.jobs.read().iter().any(|j| j.state.is_active())
    }

    pub fn relink(&self, id: Uuid, path: PathBuf) {
        self.mutate_job(id, |j| {
            if j.state == JobState::Done {
                j.outputs = vec![path]
            }
        });
        self.emit_queue_changed();
    }
    pub fn owns_output(&self, path: &Path) -> bool {
        self.jobs
            .read()
            .iter()
            .any(|j| j.state == JobState::Done && j.outputs.iter().any(|p| p == path))
    }
    pub fn get_job(&self, id: Uuid) -> Option<Job> {
        self.jobs.read().iter().find(|j| j.id == id).cloned()
    }

    pub fn add_local(
        &self,
        plans: Vec<crate::studio::Plan>,
        root: PathBuf,
        delivery: Option<crate::mobile::Delivery>,
        at: Option<i64>,
    ) -> Result<Vec<Uuid>, String> {
        use crate::classify::{MediaMode, SourceKind};
        let _reservation = RESERVE.lock();
        let group_id = (plans.len() > 1).then(Uuid::new_v4);
        let mut batch = Vec::new();
        for (idx, mut plan) in plans.into_iter().enumerate() {
            let id = Uuid::new_v4();
            let mut spec = DownloadSpec::default();
            spec.output_root = plan.destination.take().unwrap_or_else(|| root.clone());
            spec.mode = if plan.audio() {
                MediaMode::Audio
            } else {
                MediaMode::Video
            };
            if let Some(d) = &delivery {
                d.prepare(id, &mut spec);
            }
            batch.push(Job {
                sequence: 0,
                private_work: true,
                id,
                remote_origin: delivery.as_ref().filter(|d| d.remote).map(|d| d.device),
                delivery: delivery.clone(),
                url: String::new(),
                dedup_key: format!("local:{id}"),
                source: SourceMeta {
                    platform_id: "local".into(),
                    platform_name: "Local".into(),
                    extractor_key: "local".into(),
                    kind: SourceKind::Video,
                    brand_color: "#ff0048".into(),
                    icon_slug: "files".into(),
                },
                group_id,
                collection_url: None,
                group_title: group_id.map(|_| tr!("Oficina", "Workshop", "Taller")),
                playlist_index: None,
                title: plan.name.clone(),
                channel_or_artist: plan.artist.clone(),
                thumb_url: None,
                duration_s: Some(plan.duration()),
                estimated_bytes: plan.limit,
                spec,
                state: JobState::Queued,
                progress: Progress::default(),
                outputs: vec![],
                error: None,
                attempts: 0,
                priority: self.min_priority() - 1 - idx as i32,
                created_at: Utc::now(),
                started_at: None,
                finished_at: None,
                log_tail: VecDeque::new(),
                equivalent_cmd: String::new(),
                local: Some(plan),
                not_before: at,
                outside_once: false,
                retained: Vec::new(),
            });
        }
        {
            let mut conn = self.db.lock();
            let tx = conn.transaction().map_err(|e| e.to_string())?;
            for job in &batch {
                persist_job_row(&tx, job)?
            }
            tx.commit().map_err(|e| e.to_string())?;
        }
        let ids = batch.iter().map(|j| j.id).collect();
        if let Some(gid) = group_id {
            self.group_sizes.write().insert(gid, batch.len());
        }
        self.jobs.write().extend(batch);
        self.emit_queue_changed();
        self.wake_scheduler();
        Ok(ids)
    }

    pub fn start_once(&self, id: Uuid) {
        self.mutate_job(id, |j| {
            if j.state == JobState::Queued {
                j.not_before = None;
                j.outside_once = true
            }
        });
        self.wake_scheduler();
        self.emit_queue_changed();
    }
    pub fn schedule(&self, id: Uuid, at: Option<i64>) {
        self.mutate_job(id, |j| {
            if matches!(j.state, JobState::Queued | JobState::Paused) {
                j.outside_once = false;
                j.not_before = at
            }
        });
        self.emit_queue_changed();
        self.wake_scheduler();
    }

    pub fn enqueue_single(&self, req: EnqueueRequest) -> Result<EnqueueOutcome, String> {
        self.enqueue_resolved(req, Uuid::new_v4(), None)
    }

    pub(crate) fn enqueue_resolved(
        &self,
        req: EnqueueRequest,
        id: Uuid,
        follow: Option<(&str, &serde_json::Value, &str)>,
    ) -> Result<EnqueueOutcome, String> {
        let _reservation = RESERVE.lock();
        let priority = if req.high_priority {
            self.max_priority() + 10
        } else {
            self.min_priority() - 1
        };
        let outcome = self.prepare_enqueue(req, id, None, priority)?;
        let jobs = match &outcome {
            EnqueueOutcome::Enqueued { jobs } => jobs.as_slice(),
            _ => &[],
        };
        self.install_batch(
            jobs,
            follow.map(|(source, row, key)| (source, row, key, &outcome)),
            None,
        )?;
        Ok(outcome)
    }

    pub(crate) fn received(&self, key: Uuid) -> Result<bool, String> {
        receipts::exists(&self.db.lock(), key)
    }

    // Only used by the local approval UI. A prior download must never grant
    // access to a file owned by the PC or another paired device.
    pub(crate) fn duplicates(
        &self,
        requests: &[(Uuid, EnqueueRequest)],
    ) -> Result<Vec<usize>, String> {
        let mut seen = BTreeSet::new();
        let mut duplicate = Vec::new();
        let capabilities = self.probed_capabilities();
        for (index, (_, r)) in requests.iter().enumerate() {
            let url = normalize_url_for_dedup(&r.url).unwrap_or_else(|| r.url.clone());
            let temp = r.delivery.as_ref().is_some_and(|d| d.temporary);
            let delivery = r.delivery.as_ref().filter(|_| temp);
            // Compared as it will run (M19); a spec the gate refuses fails later on its own.
            let remote = r.delivery.as_ref().is_some_and(|d| d.remote);
            let spec = admit(r.spec.clone(), remote, capabilities.as_ref())
                .unwrap_or_else(|_| r.spec.clone());
            let key = intent(&spec, delivery)?;
            if !seen.insert((url.clone(), key.clone()))
                || self.jobs.read().iter().any(|j| {
                    !j.state.is_terminal()
                        && j.dedup_key == url
                        && intent(&j.spec, j.delivery.as_ref().filter(|d| d.temporary))
                            .is_ok_and(|v| v == key)
                })
                || (!temp
                    && self
                        .library
                        .find_download(&url, |e| intent(&e.spec, None).is_ok_and(|v| v == key))
                        .is_some())
            {
                duplicate.push(index)
            }
        }
        Ok(duplicate)
    }

    pub(crate) fn enqueue_selection(
        &self,
        mut requests: Vec<(Uuid, EnqueueRequest)>,
        reviewed: Option<Vec<usize>>,
        skip_existing: bool,
    ) -> Result<(Vec<usize>, Vec<Job>), String> {
        let _reservation = RESERVE.lock();
        let duplicates = self.duplicates(&requests)?;
        if !skip_existing && !duplicates.is_empty() && reviewed.as_ref() != Some(&duplicates) {
            return Ok((duplicates, vec![]));
        }
        let mut index = 0;
        requests.retain_mut(|(_, r)| {
            let keep = !duplicates.contains(&index) || (!skip_existing && r.force_duplicate);
            index += 1;
            r.force_duplicate = true;
            keep
        });
        if requests.is_empty() {
            return Ok((vec![], vec![]));
        }
        self.prepare_batch(requests, None)
            .map(|jobs| (vec![], jobs))
    }
    pub(crate) fn enqueue_batch(
        &self,
        requests: Vec<(Uuid, EnqueueRequest)>,
        receipt: Option<(Uuid, Uuid)>,
    ) -> Result<Vec<Job>, String> {
        let _reservation = RESERVE.lock();
        self.prepare_batch(requests, receipt)
    }
    fn prepare_batch(
        &self,
        requests: Vec<(Uuid, EnqueueRequest)>,
        receipt: Option<(Uuid, Uuid)>,
    ) -> Result<Vec<Job>, String> {
        if let Some((_, key)) = receipt {
            if self.received(key)? {
                return Err("received".into());
            }
        }
        let origin = receipt.map(|v| v.0);
        let mut jobs = Vec::with_capacity(requests.len());
        let mut front = self.max_priority() + 10 + requests.len() as i32;
        let mut back = self.min_priority();
        for (id, req) in requests {
            let priority = if req.high_priority {
                front -= 1;
                front
            } else {
                back -= 1;
                back
            };
            match self.prepare_enqueue(req, id, origin, priority)? {
                EnqueueOutcome::Enqueued { jobs: mut new } => jobs.append(&mut new),
                _ => return Err("duplicate".into()),
            }
        }
        self.install_batch(&jobs, None, receipt.map(|v| v.1))?;
        Ok(jobs)
    }

    fn install_batch(
        &self,
        jobs: &[Job],
        decision: Option<(&str, &serde_json::Value, &str, &EnqueueOutcome)>,
        receipt: Option<Uuid>,
    ) -> Result<(), String> {
        // Saved before the list is locked: the window's readers of the queue never wait for the
        // batch's transaction. `RESERVE` keeps other enqueues out until the jobs are listed.
        {
            let mut db = self.db.lock();
            let tx = db.transaction().map_err(|e| e.to_string())?;
            for job in jobs {
                persist_job_row(&tx, job)?;
            }
            if let Some(key) = receipt {
                receipts::record(&tx, key, jobs.iter().map(|job| job.id))?;
            }
            if let Some((id, row, key, outcome)) = decision {
                let (job, state) = match outcome {
                    EnqueueOutcome::AlreadyQueued { existing_id } => (*existing_id, "queued"),
                    EnqueueOutcome::AlreadyInLibrary { entry } => (entry.id, "done"),
                    EnqueueOutcome::Enqueued { .. } => (jobs[0].id, "queued"),
                };
                follow_store::resolve(&tx, id, row, key, job, state)?;
            }
            tx.commit().map_err(|e| e.to_string())?;
        }
        {
            let mut list = self.jobs.write();
            let mut groups = self.group_sizes.write();
            for job in jobs {
                if let Some(id) = job.group_id {
                    *groups.entry(id).or_default() += 1;
                }
            }
            list.extend_from_slice(jobs);
            list.sort_by_key(|j| std::cmp::Reverse(j.priority));
        }
        self.emit_queue_changed();
        self.wake_scheduler();
        Ok(())
    }

    fn prepare_enqueue(
        &self,
        req: EnqueueRequest,
        id: Uuid,
        remote_origin: Option<Uuid>,
        priority: i32,
    ) -> Result<EnqueueOutcome, String> {
        if self.get_job(id).is_some() {
            return Ok(EnqueueOutcome::AlreadyQueued { existing_id: id });
        }
        let cls = classify_url(&req.url)?;
        if cls.is_drm {
            return Err(cls.drm_message.unwrap_or_else(|| {
                tr!(
                    "Esse serviço usa DRM. O yt-dlp não baixa daqui.",
                    "This service uses DRM. yt-dlp can't download from it.",
                    "Este servicio usa DRM. yt-dlp no puede descargar de aquí."
                )
            }));
        }

        let dedup_key =
            normalize_url_for_dedup(&req.url).unwrap_or_else(|| cls.normalized_url.clone());

        // The duplicate key is taken from the spec as it will run (M19).
        let mut req = req;
        req.spec = admit(
            req.spec,
            remote_origin.is_some(),
            self.probed_capabilities().as_ref(),
        )?;

        // 1. Check if identical URL + mode is already active or queued
        if !req.force_duplicate {
            let key = intent(&req.spec, req.delivery.as_ref())?;
            if let Some(existing) = self.jobs.read().iter().find(|j| {
                j.dedup_key == dedup_key
                    && intent(&j.spec, j.delivery.as_ref()).is_ok_and(|v| v == key)
                    && !j.state.is_terminal()
            }) {
                return Ok(EnqueueOutcome::AlreadyQueued {
                    existing_id: existing.id,
                });
            }

            if req.delivery.is_none() {
                if let Some(entry) = self.library.find_download(&dedup_key, |e| {
                    intent(&e.spec, None).is_ok_and(|v| v == key)
                }) {
                    return Ok(EnqueueOutcome::AlreadyInLibrary { entry });
                }
            }
        }

        if let Some(d) = &req.delivery {
            d.prepare(id, &mut req.spec)
        }
        let job = Job {
            sequence: 0,
            private_work: true,
            local: None,
            not_before: req.at,
            outside_once: false,
            id,
            remote_origin,
            delivery: req.delivery,
            url: cls.normalized_url.clone(),
            dedup_key,
            source: SourceMeta {
                platform_id: cls.platform_id.clone(),
                platform_name: cls.platform_name.clone(),
                extractor_key: req
                    .extractor_key
                    .unwrap_or_else(|| cls.platform_name.clone()),
                kind: cls.kind,
                brand_color: cls.brand_color,
                icon_slug: cls.icon_slug,
            },
            group_id: req.group_id,
            collection_url: req.collection_url.and_then(|raw| collection_origin(&raw)),
            group_title: req.group_title,
            playlist_index: req.playlist_index,
            title: req.title.unwrap_or_else(|| cls.normalized_url.clone()),
            channel_or_artist: req
                .channel_or_artist
                .unwrap_or_else(|| cls.platform_name.clone()),
            thumb_url: req.thumb_url,
            duration_s: req.duration_s,
            estimated_bytes: req.estimated_bytes,
            spec: req.spec,
            state: JobState::Queued,
            progress: Progress::default(),
            outputs: Vec::new(),
            error: None,
            attempts: 0,
            priority,
            created_at: Utc::now(),
            started_at: None,
            finished_at: None,
            log_tail: VecDeque::new(),
            equivalent_cmd: String::new(),
            retained: Vec::new(),
        };

        Ok(EnqueueOutcome::Enqueued { jobs: vec![job] })
    }

    /// Enqueues selected playlist/channel items as a grouped batch (`group_id` shared across all N items).
    pub fn enqueue_playlist_items(
        &self,
        playlist_title: String,
        platform_url: String,
        items: Vec<PlaylistEntryPreview>,
        mut base_spec: DownloadSpec,
        at: Option<i64>,
        names: Option<Vec<String>>,
        delivery: Option<crate::mobile::Delivery>,
        high_priority: bool,
    ) -> Result<Vec<Job>, String> {
        if items.is_empty() {
            return Err(tr!(
                "Nenhum item selecionado na playlist.",
                "No playlist items selected.",
                "No hay elementos seleccionados en la playlist."
            ));
        }
        let base_cls = classify_url(&platform_url)?;
        let gid = Uuid::new_v4();
        let _reservation = RESERVE.lock();
        let remote = delivery.as_ref().is_some_and(|d| d.remote);
        base_spec = admit(base_spec, remote, self.probed_capabilities().as_ref())?;
        // A URL-only archive can suppress a different format or a missing file.
        base_spec.use_download_archive = false;
        if names.as_ref().is_some_and(|v| v.len() != items.len()) {
            return Err("names".into());
        }
        let mut seen: BTreeSet<_> = self
            .jobs
            .read()
            .iter()
            .filter(|j| !j.state.is_terminal())
            .filter_map(|j| {
                Some((
                    j.dedup_key.clone(),
                    intent(&j.spec, j.delivery.as_ref()).ok()?,
                ))
            })
            .collect();
        let mut accepted = Vec::new();
        for (index, item) in items.into_iter().enumerate() {
            let mut spec = base_spec.clone();
            if let Some(name) = names.as_ref().and_then(|v| v.get(index)) {
                spec.edits.get_or_insert_with(Default::default).name =
                    crate::paths::sanitize_windows_component(name)
                        .chars()
                        .take(120)
                        .collect();
            }
            let key = intent(&spec, delivery.as_ref())?;
            let url = normalize_url_for_dedup(&item.url).unwrap_or_else(|| item.url.clone());
            if seen.insert((url.clone(), key.clone()))
                && (delivery.is_some()
                    || self
                        .library
                        .find_download(&url, |e| intent(&e.spec, None).is_ok_and(|v| v == key))
                        .is_none())
            {
                accepted.push((item, spec));
            }
        }
        let items = accepted;
        if items.is_empty() {
            return Err(tr!(
                "Todos os itens já estão na Fila ou na Biblioteca.",
                "All items are already in the Queue or the Library.",
                "Todos los elementos ya están en la Cola o la Biblioteca."
            ));
        }
        let mut created = Vec::with_capacity(items.len());
        let base_prio = if high_priority {
            self.max_priority() + (items.len() as i32) + 10
        } else {
            self.min_priority() - 1
        };

        let mut list = self.jobs.write();
        let mut conn = self.db.lock();
        let tx = conn.transaction().map_err(|e| e.to_string())?;

        for (offset, (item, mut spec)) in items.into_iter().enumerate() {
            let item_cls = classify_url(&item.url).unwrap_or_else(|_| base_cls.clone());
            let dedup = normalize_url_for_dedup(&item.url).unwrap_or_else(|| item.url.clone());
            let prio = base_prio - (offset as i32);

            let id = Uuid::new_v4();

            if let Some(d) = &delivery {
                d.prepare(id, &mut spec)
            }
            let job = Job {
                sequence: 0,
                private_work: true,
                local: None,
                not_before: at,
                outside_once: false,
                id,
                remote_origin: delivery.as_ref().filter(|d| d.remote).map(|d| d.device),
                delivery: delivery.clone(),
                url: item.url,
                dedup_key: dedup,
                source: SourceMeta {
                    platform_id: item_cls.platform_id.clone(),
                    platform_name: item_cls.platform_name.clone(),
                    extractor_key: item_cls.platform_name.clone(),
                    kind: SourceKind::PlaylistItem,
                    brand_color: item_cls.brand_color,
                    icon_slug: item_cls.icon_slug,
                },
                group_id: Some(gid),
                collection_url: collection_origin(&platform_url),
                group_title: Some(playlist_title.clone()),
                playlist_index: Some(item.index),
                title: item.title,
                channel_or_artist: item
                    .uploader
                    .unwrap_or_else(|| item_cls.platform_name.clone()),
                thumb_url: item.thumb_url,
                duration_s: item.duration_s,
                estimated_bytes: None,
                spec,
                state: JobState::Queued,
                progress: Progress::default(),
                outputs: Vec::new(),
                error: None,
                attempts: 0,
                priority: prio,
                created_at: Utc::now(),
                started_at: None,
                finished_at: None,
                log_tail: VecDeque::new(),
                equivalent_cmd: String::new(),
                retained: Vec::new(),
            };
            persist_job_row(&tx, &job)?;
            created.push(job);
        }
        tx.commit().map_err(|e| e.to_string())?;
        self.group_sizes.write().insert(gid, created.len());
        list.extend(created.iter().cloned());
        drop(list);
        drop(conn);

        self.emit_queue_changed();
        self.wake_scheduler();
        Ok(created)
    }

    pub fn pause_job(&self, id: Uuid) {
        let _ = self.try_pause_job(id);
    }

    /// Pauses a running or queued job; fails when the change could not be saved.
    pub fn try_pause_job(&self, id: Uuid) -> Result<(), String> {
        // Checked and changed under the same lock as the dispatch: a job that starts right now
        // is told to stop, never left running with its pause lost.
        let changed = {
            let mut list = self.jobs.write();
            let Some(slot) = list.iter_mut().find(|j| j.id == id) else {
                return Ok(());
            };
            let running = self.active_handles.lock().get(&id).cloned();
            if let Some(h) = running {
                h.paused_flag.store(true, Ordering::SeqCst);
                h.paused_by_rule.store(false, Ordering::SeqCst);
                h.job_group.terminate();
                false
            } else if slot.state == JobState::Queued {
                let mut next = slot.clone();
                next.state = JobState::Paused;
                next.progress.stage = tr!("Pausado", "Paused", "En pausa");
                if let Err(e) = persist_job_row(&self.db.lock(), &next) {
                    self.storage_error(&e);
                    return Err(e);
                }
                *slot = next;
                true
            } else {
                false
            }
        };
        if changed {
            self.emit_queue_changed();
            self.update_taskbar_progress();
        }
        Ok(())
    }

    pub fn resume_job(&self, id: Uuid) {
        let _ = self.try_resume_job(id);
    }

    pub fn try_resume_job(&self, id: Uuid) -> Result<(), String> {
        self.refuse_while_handled(id)?;
        let result = self.mutate_job_checked(id, |j| {
            if matches!(j.state, JobState::Paused | JobState::Failed) {
                j.state = JobState::Queued;
                j.error = None;
                j.progress.stage = tr!("Na fila", "Queued", "En cola");
            }
        });
        self.reclaim_folder(id);
        self.wake_scheduler();
        result
    }

    /// The app is closing: running jobs stop and go back to the queue, so they resume their
    /// partial files on the next start, and nothing new starts.
    pub fn stop_workers(&self) {
        self.stopping.store(true, Ordering::SeqCst);
        for handle in self.active_handles.lock().values() {
            stop_for_exit(handle);
        }
    }

    pub fn cancel_job(&self, id: Uuid) {
        let _ = self.try_cancel_job(id);
    }

    /// Cancels a job and deletes its folder in `.boladao-tmp` (partial files, staging and
    /// manifest). A running job deletes it on its way out.
    pub fn try_cancel_job(&self, id: Uuid) -> Result<(), String> {
        self.refuse_while_handled(id)?;
        // Checked and changed under the same lock as the dispatch (F10-9): a job that starts
        // right now is told to stop, never canceled behind its worker's back.
        let (root, stopped) = {
            let mut list = self.jobs.write();
            let Some(slot) = list.iter_mut().find(|j| j.id == id) else {
                return Ok(());
            };
            if matches!(slot.state, JobState::Done | JobState::Canceled) {
                return Ok(());
            }
            let root = slot.spec.output_root.clone();
            if let Some(h) = self.active_handles.lock().get(&id) {
                h.canceled_flag.store(true, Ordering::SeqCst);
                h.job_group.terminate();
                (root, None)
            } else {
                let before = slot.clone();
                let mut next = slot.clone();
                next.state = JobState::Canceled;
                next.progress.stage = tr!("Cancelado", "Canceled", "Cancelado");
                next.progress.speed_bps = 0;
                next.finished_at = Some(Utc::now());
                if let Err(e) = persist_job_row(&self.db.lock(), &next) {
                    self.storage_error(&e);
                    return Err(e);
                }
                *slot = next;
                (root, Some(before))
            }
        };
        if let Some(job) = stopped {
            self.emit_queue_changed();
            self.update_taskbar_progress();
            self.discard_job_files(&job);
        }
        self.clean_temp_if_idle(&root, Some(id));
        Ok(())
    }

    /// Removes empty `<root>\.boladao-tmp` when no remaining job (besides `ignore`) can still resume from it.
    fn clean_temp_if_idle(&self, root: &Path, ignore: Option<Uuid>) {
        let busy = self.jobs.read().iter().any(|j| {
            Some(j.id) != ignore && j.state.keeps_partial_files() && j.spec.output_root == root
        });
        if !busy {
            cleanup_stale_temp_dirs(&[root.to_path_buf()]);
        }
    }

    pub fn retry_job(&self, id: Uuid) -> Result<(), String> {
        self.refuse_while_handled(id)?;
        let result = self.mutate_job_checked(id, |j| {
            if !matches!(j.state, JobState::Failed | JobState::Canceled) {
                return;
            }
            j.state = JobState::Queued;
            j.attempts = 0;
            j.error = None;
            j.progress.stage = tr!("Na fila", "Queued", "En cola");
            j.progress.speed_bps = 0;
            j.progress.eta_s = None;
        });
        self.reclaim_folder(id);
        self.wake_scheduler();
        result
    }

    /// "Try on the CPU": a job whose GPU video encoder failed runs again with the GPU off for
    /// this job only, under the same rules as `retry_job`.
    pub fn retry_job_on_cpu(&self, id: Uuid) -> Result<(), String> {
        self.refuse_while_handled(id)?;
        let refused = || {
            tr!(
                "Só um item que falhou no encoder de vídeo da GPU pode tentar na CPU.",
                "Only an item whose GPU video encoder failed can try on the CPU.",
                "Solo un elemento que falló en el codificador de video de la GPU puede intentarlo en la CPU."
            )
        };
        let gpu_failed = |j: &Job| {
            j.state == JobState::Failed
                && j.error
                    .as_ref()
                    .is_some_and(|e| e.code == "gpu_encoder_failed")
        };
        let job = self.get_job(id).filter(gpu_failed).ok_or_else(refused)?;
        let mut local = job.local.clone();
        let mut spec = job.spec.clone();
        match local.as_mut() {
            Some(plan) => plan.prefer_gpu = false,
            None => {
                // Only the CPU switch (W3-I5): a recipe would add a re-encode nobody asked for.
                spec.workshop.gpu_off = true;
                // The changed spec passes the single gate again.
                spec = admit(
                    spec,
                    job.remote_origin.is_some(),
                    self.probed_capabilities().as_ref(),
                )?;
            }
        }
        let mut changed = false;
        let result = self.mutate_job_checked(id, |j| {
            if !gpu_failed(j) {
                return;
            }
            j.local = local;
            j.spec = spec;
            j.state = JobState::Queued;
            j.attempts = 0;
            j.error = None;
            j.progress.stage = tr!("Na fila", "Queued", "En cola");
            j.progress.speed_bps = 0;
            j.progress.eta_s = None;
            changed = true;
        });
        result?;
        if !changed {
            return Err(refused());
        }
        self.reclaim_folder(id);
        self.wake_scheduler();
        Ok(())
    }

    fn ids_where(&self, keep: impl Fn(&Job) -> bool) -> Vec<Uuid> {
        self.jobs
            .read()
            .iter()
            .filter(|j| keep(j))
            .map(|j| j.id)
            .collect()
    }

    /// Runs `step` on every id and reports the first failure, after trying them all.
    fn each(ids: Vec<Uuid>, step: impl Fn(Uuid) -> Result<(), String>) -> Result<(), String> {
        ids.into_iter()
            .map(step)
            .fold(Ok(()), |first, next| first.and(next))
    }

    pub fn pause_group(&self, group_id: Uuid) -> Result<(), String> {
        let ids = self.ids_where(|j| j.group_id == Some(group_id));
        Self::each(ids, |id| self.try_pause_job(id))
    }

    pub fn resume_group(&self, group_id: Uuid) -> Result<(), String> {
        let ids = self.ids_where(|j| j.group_id == Some(group_id));
        Self::each(ids, |id| self.try_resume_job(id))
    }

    pub fn pause_all(&self) -> Result<(), String> {
        let ids = self.ids_where(|j| j.state.is_active() || j.state == JobState::Queued);
        Self::each(ids, |id| self.try_pause_job(id))
    }

    pub fn resume_all(&self) -> Result<(), String> {
        let ids = self.ids_where(|j| j.state == JobState::Paused);
        Self::each(ids, |id| self.try_resume_job(id))
    }

    /// Removes jobs from the queue and deletes their folders in `.boladao-tmp`. Running ones are
    /// stopped and delete theirs on the way out.
    pub fn remove_jobs(&self, ids: &[Uuid]) -> Result<(), String> {
        self.remove_where(ids, |_| true)
    }

    /// Removes the jobs of `ids` that still pass `still` when the queue is locked (F10-10), and
    /// stops the running ones under the same lock as the dispatch (F10-9).
    fn remove_where(&self, ids: &[Uuid], still: impl Fn(&Job) -> bool) -> Result<(), String> {
        for &id in ids {
            self.refuse_while_handled(id)?;
        }
        let mut running = BTreeSet::new();
        let removed: Vec<Job> = {
            let mut list = self.jobs.write();
            let targets: BTreeSet<Uuid> = list
                .iter()
                .filter(|j| ids.contains(&j.id) && still(j))
                .map(|j| j.id)
                .collect();
            // Rows this session could not read are removed from the database too.
            let rows: Vec<Uuid> = ids
                .iter()
                .copied()
                .filter(|id| targets.contains(id) || !list.iter().any(|j| j.id == *id))
                .collect();
            {
                let handles = self.active_handles.lock();
                for id in &targets {
                    if let Some(h) = handles.get(id) {
                        h.canceled_flag.store(true, Ordering::SeqCst);
                        h.job_group.terminate();
                        running.insert(*id);
                    }
                }
            }
            let mut conn = self.db.lock();
            let persist = (|| -> rusqlite::Result<()> {
                let tx = conn.transaction()?;
                for id in &rows {
                    tx.execute(
                        "DELETE FROM queue_jobs WHERE id=?1",
                        params![id.to_string()],
                    )?;
                }
                tx.commit()
            })();
            if let Err(e) = persist {
                self.storage_error(&e.to_string());
                return Err(tr!(
                    "Não foi possível remover da Fila: {e}",
                    "Couldn't remove from the Queue: {e}",
                    "No se pudo quitar de la Cola: {e}"
                ));
            }
            let (gone, kept) = std::mem::take(&mut *list)
                .into_iter()
                .partition(|j| targets.contains(&j.id));
            *list = kept;
            gone
        };
        for job in removed.iter().filter(|j| !running.contains(&j.id)) {
            self.discard_job_files(job);
        }
        let touched_roots: BTreeSet<&Path> = removed
            .iter()
            .map(|j| j.spec.output_root.as_path())
            .collect();
        for root in touched_roots {
            self.clean_temp_if_idle(root, None);
        }
        self.emit_queue_changed();
        self.update_taskbar_progress();
        Ok(())
    }

    pub fn clear_completed(&self) -> Result<(), String> {
        let finished = |j: &Job| matches!(j.state, JobState::Done | JobState::Canceled);
        let done_ids = self.ids_where(finished);
        self.remove_where(&done_ids, finished)
    }

    pub fn reorder_jobs(&self, ordered_ids: &[Uuid]) -> Result<(), String> {
        let mut list = self.jobs.write();
        let mut conn = self.db.lock();
        let top_base = ordered_ids.len() as i32 + 100;
        let priorities: HashMap<Uuid, i32> = ordered_ids
            .iter()
            .enumerate()
            .map(|(i, id)| (*id, top_base - i as i32))
            .collect();
        let persist = (|| -> Result<(), String> {
            let tx = conn.transaction().map_err(|e| e.to_string())?;
            for job in list.iter() {
                if let Some(&priority) = priorities.get(&job.id) {
                    let mut changed = job.clone();
                    changed.priority = priority;
                    persist_job_row(&tx, &changed)?;
                }
            }
            tx.commit().map_err(|e| e.to_string())
        })();
        if let Err(e) = persist {
            self.storage_error(&e);
            return Err(e);
        }
        for job in list.iter_mut() {
            if let Some(&priority) = priorities.get(&job.id) {
                job.priority = priority;
            }
        }
        list.sort_by(|a, b| {
            b.priority
                .cmp(&a.priority)
                .then_with(|| a.created_at.cmp(&b.created_at))
        });
        drop(list);
        drop(conn);
        self.emit_queue_changed();
        self.wake_scheduler();
        Ok(())
    }

    async fn scheduler_loop(self: Arc<Self>) {
        loop {
            // Wait until binaries are ready
            if !self.bins.status().ready {
                tokio::time::sleep(Duration::from_millis(250)).await;
                continue;
            }

            let spawned_any = self.try_dispatch_next();
            if !spawned_any {
                tokio::select! {
                    _ = self.scheduler_notify.notified() => {}
                    _ = tokio::time::sleep(Duration::from_millis(600)) => {}
                }
            }
        }
    }

    fn try_dispatch_next(self: &Arc<Self>) -> bool {
        if self.stopping.load(Ordering::SeqCst) {
            return false;
        }
        let cfg = self.settings.read().clone();
        let gm_active = self.gamemode.status().active;

        let (outside, battery, rate) = cfg.agenda.conditions();
        self.limiter.set_agenda(rate);
        if (outside || battery) && cfg.agenda.pause_resumable {
            let jobs = self.jobs.read();
            let handles = self.active_handles.lock();
            for job in jobs.iter().filter(|j| {
                j.local.is_none()
                    && j.state == JobState::Downloading
                    && j.private_work
                    && !matches!(j.source.kind, crate::classify::SourceKind::Live)
                    && j.progress.downloaded_bytes > 0
                    && (battery || !j.outside_once)
            }) {
                if let Some(h) = handles.get(&job.id) {
                    if !h.paused_flag.swap(true, Ordering::SeqCst) {
                        h.paused_by_rule.store(true, Ordering::SeqCst);
                        h.job_group.terminate();
                    }
                }
            }
        }
        if battery {
            return false;
        }
        let max_global = if gm_active {
            cfg.game_concurrency.clamp(1, 6)
        } else {
            cfg.global_concurrency.clamp(1, 6)
        };

        let mut list = self.jobs.write();
        let active_count = list.iter().filter(|j| j.state.is_active()).count();
        if active_count >= max_global {
            return false;
        }

        let mut active_by_host: HashMap<String, usize> = HashMap::new();
        for j in list.iter().filter(|j| j.state.is_active()) {
            let host_bucket = normalize_host_bucket(&j.source.platform_id);
            *active_by_host.entry(host_bucket).or_insert(0) += 1;
        }

        let now = Utc::now().timestamp();
        let chosen_idx = list
            .iter()
            .enumerate()
            .filter(|(_, j)| {
                if (outside && !j.outside_once)
                    || j.state != JobState::Queued
                    || j.not_before.is_some_and(|t| t > now)
                {
                    return false;
                }
                let bucket = normalize_host_bucket(&j.source.platform_id);
                let cap = if j.local.is_some() {
                    if cfg.game_pause_workshop && gm_active {
                        return false;
                    }
                    1
                } else {
                    cfg.host_concurrency.get(&bucket).copied().unwrap_or(2)
                };
                active_by_host.get(&bucket).copied().unwrap_or(0) < cap
            })
            .max_by(|(_, a), (_, b)| {
                a.priority
                    .cmp(&b.priority)
                    .then_with(|| b.created_at.cmp(&a.created_at))
            })
            .map(|(idx, _)| idx);

        let Some(idx) = chosen_idx else {
            return false;
        };

        let Ok(job_group) = JobGroup::new() else {
            return false;
        };
        list[idx].state = JobState::Downloading;
        list[idx].attempts = list[idx].attempts.saturating_add(1);
        list[idx].progress.stage = tr!("Iniciando…", "Starting…", "Iniciando…");
        let job_to_run = list[idx].clone();
        {
            let conn = self.db.lock();
            if persist_job_row(&conn, &job_to_run).is_err() {
                list[idx].state = JobState::Queued;
                list[idx].attempts = list[idx].attempts.saturating_sub(1);
                return false;
            }
        }
        let handle = Arc::new(ActiveJobHandle {
            job_group: Arc::new(job_group),
            paused_flag: Arc::new(AtomicBool::new(false)),
            paused_by_rule: Arc::new(AtomicBool::new(false)),
            canceled_flag: Arc::new(AtomicBool::new(false)),
        });
        self.active_handles
            .lock()
            .insert(job_to_run.id, handle.clone());
        drop(list);
        // Its folder is in use again: a pending deletion must not reach it (F10-2). Done with
        // the queue unlocked (W3-m4): a deletion running right now finishes first, then the
        // worker starts, and the queue never waits on that disk work.
        self.pending_dirs.forget(&job_dir(&job_to_run));
        self.emit_queue_changed();

        let mgr = self.clone();
        tokio::spawn(async move {
            mgr.run_single_job_task(job_to_run, handle).await;
        });

        true
    }

    async fn run_single_job_task(self: Arc<Self>, job: Job, handle: Arc<ActiveJobHandle>) {
        let job_id = job.id;
        let mut cfg = self.settings.read().clone();
        let remote = job.remote_origin.is_some();
        let public_proxy = remote.then(|| self.limiter.public_proxy()).flatten();
        if remote && job.local.is_none() {
            cfg.accounts.clear();
            cfg.global_extra_ytdlp_args.clear();
        }
        if let Some(error) = remote_blocked(&job, public_proxy.as_deref()) {
            self.active_handles.lock().remove(&job_id);
            self.mutate_job(job_id, |j| {
                j.state = JobState::Failed;
                j.finished_at = Some(Utc::now());
                j.progress.speed_bps = 0;
                j.progress.stage = tr!("Falhou", "Failed", "Falló");
                j.error = Some(error);
            });
            if let Some(failed) = self.get_job(job_id) {
                crate::maintenance::record_result(&failed);
            }
            self.wake_scheduler();
            return;
        }
        if remote || job.delivery.is_some() || job.spec.edits.is_some() {
            cfg.collision_policy = crate::paths::CollisionPolicy::KeepBoth;
        }
        let gm_active = self.gamemode.status().active;

        let large_playlist = job
            .group_id
            .and_then(|gid| self.group_sizes.read().get(&gid).copied())
            .unwrap_or(1)
            > 30;

        let fallback_bps = if self.limiter.is_fallback_mode() {
            let total = self.limiter.current_limit_bps();
            if total > 0 {
                Some(total / (cfg.global_concurrency.max(1) as u64))
            } else {
                None
            }
        } else {
            None
        };

        if job.local.is_some() {
            cfg.accounts.clear();
            cfg.global_extra_ytdlp_args.clear();
        }
        let archive_path = Some(job.spec.output_root.join(".boladao-archive.txt"));
        let mut spec_with_globals = job.spec.clone();
        for g_arg in &cfg.global_extra_ytdlp_args {
            if !spec_with_globals.extra_ytdlp_args.contains(g_arg) {
                spec_with_globals.extra_ytdlp_args.push(g_arg.clone());
            }
        }
        let original_args = job.spec.extra_ytdlp_args.clone();
        let mut job_with_globals = job;
        job_with_globals.spec = spec_with_globals;

        // The lease holds the decrypted cookie copy for yt-dlp; it is dropped right after the pipeline.
        let (cookie_source, cookie_lease) =
            prepare_cookie_source(&job_with_globals.source.platform_id, &cfg.accounts);
        let ctx = ExecContext {
            ffmpeg_dir: self.bins.ffmpeg_dir(),
            deno_exe: self.bins.deno_exe(),
            proxy_url: if remote {
                public_proxy
            } else {
                self.limiter.proxy_url()
            },
            fallback_limit_bps: fallback_bps,
            cookies: cookie_source,
            archive_file: archive_path,
            apply_anti_429_sleep: large_playlist,
            impersonate_target: None,
            playlist_index_override: job_with_globals.playlist_index,
            staging_dir: None,
            partial_dir: None,
        };

        let ws_prio = if gm_active {
            ProcessPriority::Idle
        } else {
            ProcessPriority::BelowNormal
        };

        let mgr_progress = self.clone();
        let canceled = handle.canceled_flag.clone();
        let held = handle.paused_by_rule.clone();
        // This profile's mark on the job's folder (F10-3); 1.3.0's public jobs keep the old rule.
        if job_with_globals.private_work || job_with_globals.local.is_some() {
            let _ = crate::paths::mark_owner(&job_dir(&job_with_globals), &self.profile_tag);
        }
        // Usually kept already; a job that starts right away needs its own for the Library.
        let cover = job_with_globals.thumb_url.clone().filter(|_| !remote);
        let cover_proxy = self.limiter.proxy_url();
        let cover =
            tokio::spawn(
                async move { cache_thumbnail_to_disk(&cover?, cover_proxy.as_deref()).await },
            );
        let mut finished_job = execute_job_pipeline(
            job_with_globals,
            self.bins.clone(),
            ctx,
            cfg.collision_policy,
            ws_prio,
            handle,
            |live_job| {
                mgr_progress.sync_live_progress(live_job);
            },
        )
        .await;
        finished_job.spec.extra_ytdlp_args = original_args;
        drop(cookie_lease);
        // Still an active job while it waits for a slow cover: a cancel now only leaves its flag,
        // and what was already delivered stays (`settle_after_run`).
        let cover = if finished_job.state == JobState::Done {
            let waited = tokio::time::timeout(Duration::from_secs(3), cover).await;
            waited.ok().and_then(Result::ok).flatten()
        } else {
            None
        };
        self.active_handles.lock().remove(&job_id);
        if let Some(snapshot) = self.get_job(job_id) {
            finished_job.sequence = snapshot.sequence + 1;
            finished_job.priority = snapshot.priority;
            finished_job.thumb_url = cover.or(snapshot.thumb_url);
        }
        settle_after_run(
            &mut finished_job,
            held.load(Ordering::SeqCst),
            canceled.load(Ordering::SeqCst),
            self.stopping.load(Ordering::SeqCst),
        );

        // Automatic exponential backoff retry (2s, 8s, 30s; max 3 retries) for transient errors
        if finished_job.state == JobState::Failed {
            let is_transient = finished_job
                .error
                .as_ref()
                .map(|e| e.transient)
                .unwrap_or(false);
            if is_transient && finished_job.attempts <= 3 {
                let delay_s = match finished_job.attempts {
                    1 => 2,
                    2 => 8,
                    _ => 30,
                };
                let mut retry_job = finished_job.clone();
                retry_job.progress.stage = tr!(
                    "Tentando de novo em {delay_s} s…",
                    "Retrying in {delay_s} s…",
                    "Reintentando en {delay_s} s…"
                );
                self.replace_and_persist(&retry_job);
                self.emit_queue_changed();

                tokio::time::sleep(Duration::from_secs(delay_s)).await;
                // Re-queue if user hasn't canceled/paused meanwhile
                let mut should_wake = false;
                self.mutate_job(job_id, |j| {
                    if j.state == JobState::Failed {
                        j.state = JobState::Queued;
                        j.error = None;
                        j.progress.stage = tr!("Retomando…", "Resuming…", "Reanudando…");
                        should_wake = true;
                    }
                });
                if should_wake {
                    self.wake_scheduler();
                }
                return;
            }
        }

        // Persist the file reference and final state before freeing any recovery marker.
        let temporary = finished_job.delivery.as_ref().is_some_and(|d| d.temporary);
        let entry = if finished_job.state == JobState::Done && !temporary {
            let root = finished_job.spec.output_root.clone();
            let manifest = finished_job.local.is_none() && finished_job.private_work;
            let paths = finished_job.outputs.clone();
            let (file_size_bytes, fingerprints) = tokio::task::spawn_blocking(move || {
                let size = paths
                    .first()
                    .and_then(|p| fs::metadata(p).ok())
                    .map_or(0, |m| m.len());
                if manifest {
                    let dir = staging_dir(job_id, &root, true);
                    if let Some(hashes) =
                        crate::paths::publication::fingerprints(&dir, &root, &paths)
                    {
                        return (size, hashes.into_iter().map(Some).collect::<Vec<_>>());
                    }
                }
                (
                    size,
                    paths
                        .iter()
                        .map(|p| crate::library::sample_hash(p))
                        .collect(),
                )
            })
            .await
            .unwrap_or_default();
            library_entry(&finished_job, file_size_bytes, &fingerprints)
        } else {
            None
        };
        if let Err(error) = self.commit_result(&finished_job, entry.as_ref()) {
            if self
                .get_job(job_id)
                .is_none_or(|j| j.state == JobState::Canceled)
            {
                // Removed or canceled while it ran: nothing will use its folder again.
                self.discard_job_files(&finished_job);
                self.wake_scheduler();
                return;
            }
            // The transaction rolled back. Keep the original and staged file available for retry.
            let mut failed = finished_job;
            failed.state = JobState::Failed;
            failed.error = Some(crate::errors::JobError {
                code: "queue_store".into(),
                message_pt: tr!(
                    "Não foi possível registrar o resultado. Confira o espaço em disco. {error}",
                    "Couldn't save the result. Check free disk space. {error}",
                    "No se pudo registrar el resultado. Revisa el espacio libre. {error}"
                ),
                hint_pt: None,
                action: crate::errors::ErrorAction::Retry,
                transient: false,
                suggest_impersonate: false,
            });
            self.replace_and_persist(&failed);
            crate::maintenance::record_result(&failed);
            self.emit_queue_changed();
            self.update_taskbar_progress();
            self.wake_scheduler();
            return;
        }
        crate::maintenance::record_result(&finished_job);
        if finished_job.state == JobState::Done {
            if finished_job.local.is_some() {
                crate::studio::release_stage(&finished_job);
            } else {
                // Queue and Library committed: the staged copies, the manifest and any partial
                // file are no longer needed. A file still open is retried later.
                self.pending_dirs.discard(job_temp_dir(
                    job_id,
                    &finished_job.spec.output_root,
                    finished_job.private_work,
                ));
            }
            if let Some(app) = self.app_handle.read().clone() {
                self.emit_mobile_completion(&app, &finished_job);
            }
            if temporary {
                crate::mobile::mark_completed(&finished_job);
            }

            if let Some(app) = self.app_handle.read().clone() {
                let _ = app.emit("job:completed", &finished_job.id);
                self.notify_completion(&app, &finished_job.title);
            }

            // Leftovers of earlier canceled jobs go away once nothing in this folder can resume
            self.clean_temp_if_idle(&finished_job.spec.output_root, None);
        } else if finished_job.state == JobState::Canceled {
            self.discard_job_files(&finished_job);
            self.clean_temp_if_idle(&finished_job.spec.output_root, None);
        } else if finished_job.state == JobState::Failed {
            if let (Some(app), Some(err)) =
                (self.app_handle.read().clone(), finished_job.error.as_ref())
            {
                if !self.gamemode.status().active {
                    let _ = app
                        .notification()
                        .builder()
                        .title(tr!(
                            "Falha no download",
                            "Download failed",
                            "Error en la descarga"
                        ))
                        .body(format!("{}: {}", finished_job.title, err.message_pt))
                        .show();
                }
            }
        }

        self.emit_queue_changed();
        self.update_taskbar_progress();
        self.wake_scheduler();
        if let Some(entry) = entry {
            self.measure(entry).await;
        }
    }

    /// Loudness, format and waveform of a finished file, for its Library page. It runs at idle
    /// priority, which on a busy processor can take minutes: only call it once everyone was told
    /// that the job is done.
    async fn measure(&self, entry: LibraryEntry) {
        let (details, waveform_url) = analyze_completed_file(
            entry.id,
            &entry.primary_path,
            entry.mode,
            &self.bins,
            entry.details.sample_hash.clone(),
        )
        .await;
        if self
            .library
            .finish_analysis(entry, details, waveform_url)
            .is_err()
        {
            eprintln!("Library analysis could not be saved");
        }
        if let Some(app) = self.app_handle.read().clone() {
            let _ = app.emit("library:measured", ());
        }
    }

    fn emit_mobile_completion(&self, app: &AppHandle, job: &Job) {
        if job.delivery.is_some()
            && self
                .jobs
                .read()
                .iter()
                .any(|j| j.id == job.id && j.state == JobState::Done)
        {
            app.state::<crate::ipc::AppState>().mobile.complete(job);
        }
    }

    fn sync_live_progress(&self, live: &Job) {
        // Done becomes visible only once commit_result has succeeded.
        if live.state.is_terminal() {
            return;
        }
        let (sequence, command_changed) = {
            let mut list = self.jobs.write();
            let Some(slot) = list.iter_mut().find(|j| j.id == live.id) else {
                return;
            };
            if slot.state.is_terminal() || slot.attempts != live.attempts {
                return;
            }
            slot.sequence += 1;
            slot.state = live.state;
            slot.progress = live.progress.clone();
            if slot.log_tail != live.log_tail {
                slot.log_tail.clone_from(&live.log_tail);
            }
            let changed = slot.equivalent_cmd != live.equivalent_cmd;
            if changed {
                slot.equivalent_cmd.clone_from(&live.equivalent_cmd)
            }
            (slot.sequence, changed)
        };
        if let Some(app) = self.app_handle.read().as_ref() {
            #[derive(Serialize, Clone)]
            struct JobProgressEvent<'a> {
                id: Uuid,
                state: JobState,
                progress: &'a Progress,
                equivalent_cmd: &'a str,
                sequence: u64,
                attempts: u32,
            }
            let event = JobProgressEvent {
                id: live.id,
                state: live.state,
                progress: &live.progress,
                equivalent_cmd: if command_changed {
                    &live.equivalent_cmd
                } else {
                    ""
                },
                sequence,
                attempts: live.attempts.into(),
            };
            if let Ok(payload) = serde_json::to_string(&event) {
                let bytes = payload.len() as u64;
                EVENTS.fetch_add(1, Ordering::Relaxed);
                PAYLOAD.fetch_add(bytes, Ordering::Relaxed);
                PEAK.fetch_max(bytes, Ordering::Relaxed);
                let _ = app.emit_str("job:progress", payload);
            }
        }
        self.update_taskbar_progress();
    }

    fn update_taskbar_progress(&self) {
        let Some(app) = self.app_handle.read().clone() else {
            return;
        };
        let Some(win) = app.get_webview_window("main") else {
            return;
        };

        let list = self.jobs.read();
        let active: Vec<&Job> = list.iter().filter(|j| j.state.is_active()).collect();
        if !active.is_empty() {
            let avg_pct =
                active.iter().map(|j| j.progress.pct).sum::<f64>() / (active.len() as f64);
            let _ = win.set_progress_bar(ProgressBarState {
                status: Some(ProgressBarStatus::Normal),
                progress: Some((avg_pct * 100.0).round() as u64),
            });
        } else if list.iter().any(|j| j.state == JobState::Paused) {
            let _ = win.set_progress_bar(ProgressBarState {
                status: Some(ProgressBarStatus::Paused),
                progress: Some(50),
            });
        } else {
            let _ = win.set_progress_bar(ProgressBarState {
                status: Some(ProgressBarStatus::None),
                progress: None,
            });
        }
    }

    fn notify_completion(&self, app: &AppHandle, title: &str) {
        if self.gamemode.status().active {
            return;
        }
        let mut g = self.completed_since_notify.lock();
        if g.1.elapsed() < Duration::from_secs(6) {
            g.0 += 1;
            if g.0 >= 3 && !self.has_active_jobs() {
                let count = g.0;
                g.0 = 0;
                g.1 = Instant::now();
                let _ = app
                    .notification()
                    .builder()
                    .title(tr!(
                        "Downloads concluídos",
                        "Downloads finished",
                        "Descargas completadas"
                    ))
                    .body(tr!(
                        "{count} downloads concluídos.",
                        "{count} downloads finished.",
                        "{count} descargas completadas."
                    ))
                    .show();
            }
        } else {
            g.0 = 1;
            g.1 = Instant::now();
            if !self.has_active_jobs() {
                let _ = app
                    .notification()
                    .builder()
                    .title(tr!(
                        "Download concluído",
                        "Download finished",
                        "Descarga completada"
                    ))
                    .body(title)
                    .show();
            }
        }
    }

    fn mutate_job<F: FnOnce(&mut Job)>(&self, id: Uuid, f: F) {
        let _ = self.mutate_job_checked(id, f);
    }

    /// Changes a job and saves it; memory only follows a saved change. A job no longer in the
    /// queue is not an error.
    fn mutate_job_checked<F: FnOnce(&mut Job)>(&self, id: Uuid, f: F) -> Result<(), String> {
        if self.save_change(id, f)? {
            self.emit_queue_changed();
            self.update_taskbar_progress();
        }
        Ok(())
    }

    /// `mutate_job_checked` without telling anyone. False when the job is no longer there.
    fn save_change<F: FnOnce(&mut Job)>(&self, id: Uuid, f: F) -> Result<bool, String> {
        let mut list = self.jobs.write();
        let Some(j) = list.iter_mut().find(|j| j.id == id) else {
            return Ok(false);
        };
        let mut next = j.clone();
        f(&mut next);
        if let Err(e) = persist_job_row(&self.db.lock(), &next) {
            self.storage_error(&e);
            return Err(e);
        }
        *j = next;
        Ok(true)
    }

    fn storage_error(&self, e: &str) {
        eprintln!("queue storage: {e}");
        if let Some(app) = self.app_handle.read().as_ref() {
            let _ = app.emit_to("main", "queue:storage-error", ());
        }
    }

    fn commit_result(&self, job: &Job, entry: Option<&LibraryEntry>) -> Result<(), String> {
        let mut list = self.jobs.write();
        let slot = list.iter_mut().find(|j| j.id == job.id).ok_or("removed")?;
        if slot.state == JobState::Canceled && job.state != JobState::Canceled {
            return Err("cancelled".into());
        }
        let job = keep_cover(job, slot);
        let mut conn = self.db.lock();
        if self.health != crate::ipc::startup::StoreHealth::Ok {
            // A degraded queue keeps nothing anyway (F10-12): the entry goes to the Library's own
            // store, which may be the real file, so the Library shows it.
            persist_job_row(&conn, &job)?;
            if let Some(entry) = entry {
                self.library.insert_or_update(entry)?;
            }
            *slot = job;
            return Ok(());
        }
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        persist_job_row(&tx, &job)?;
        if let Some(entry) = entry {
            LibraryStore::write_entry(&tx, entry)?;
        }
        tx.commit().map_err(|e| e.to_string())?;
        *slot = job;
        Ok(())
    }

    fn replace_and_persist(&self, updated: &Job) {
        {
            let mut list = self.jobs.write();
            if let Some(slot) = list.iter_mut().find(|x| x.id == updated.id) {
                if slot.state == JobState::Canceled {
                    return;
                }
                let updated = keep_cover(updated, slot);
                if let Err(e) = persist_job_row(&self.db.lock(), &updated) {
                    self.storage_error(&e);
                    return;
                }
                *slot = updated;
            }
        }
    }

    fn emit_queue_changed(&self) {
        if let Some(app) = self.app_handle.read().as_ref() {
            app.state::<crate::ipc::AppState>().mobile.notify();
            let snap = self.public_snapshot();
            let _ = app.emit("queue:changed", snap);
        }
    }

    fn max_priority(&self) -> i32 {
        self.jobs
            .read()
            .iter()
            .map(|j| j.priority)
            .max()
            .unwrap_or(0)
    }

    fn min_priority(&self) -> i32 {
        self.jobs
            .read()
            .iter()
            .map(|j| j.priority)
            .min()
            .unwrap_or(0)
    }
}

fn normalize_host_bucket(platform_id: &str) -> String {
    if platform_id == "youtube_music" {
        "youtube".to_string()
    } else {
        platform_id.to_string()
    }
}

fn collection_origin(raw: &str) -> Option<String> {
    let mut url = reqwest::Url::parse(raw).ok()?;
    if !matches!(url.scheme(), "http" | "https")
        || url.password().is_some()
        || !url.username().is_empty()
    {
        return None;
    }
    if url
        .query_pairs()
        .any(|(k, _)| !matches!(k.as_ref(), "list" | "v" | "index" | "si"))
    {
        return None;
    }
    url.set_fragment(None);
    Some(url.into())
}

/// Creates or migrates the queue's tables and loads the saved jobs.
fn init_queue_db(conn: &mut Connection) -> Result<(Vec<Job>, usize), String> {
    conn.execute_batch(
        "PRAGMA busy_timeout = 5000;
         PRAGMA journal_mode = WAL;
         PRAGMA synchronous = NORMAL;
         CREATE TABLE IF NOT EXISTS queue_jobs (
            id TEXT PRIMARY KEY,
            priority INTEGER NOT NULL,
            created_at_ts INTEGER NOT NULL,
            state TEXT NOT NULL,
            payload_json TEXT NOT NULL
         );
         CREATE INDEX IF NOT EXISTS idx_queue_order ON queue_jobs(priority DESC, created_at_ts ASC);",
    )
    .map_err(|e| format!("Erro inicializando tabela queue_jobs: {e}"))?;
    follow_store::init(conn)?;
    receipts::init(conn)?;
    load_jobs_from_db(conn)
}

/// A run ends with the job as it was when it started; its cover may have come in the meantime.
fn keep_cover(ended: &Job, now: &Job) -> Job {
    let mut job = ended.clone();
    if now.thumb_url.as_deref().is_some_and(is_kept_cover) {
        job.thumb_url.clone_from(&now.thumb_url);
    }
    job
}

fn persist_job_row(conn: &Connection, job: &Job) -> Result<(), String> {
    let json = serde_json::to_string(job).map_err(|e| e.to_string())?;
    let state_str = serde_json::to_string(&job.state).unwrap_or_else(|_| "\"queued\"".to_string());
    conn.prepare_cached(
        "INSERT OR REPLACE INTO queue_jobs (id, priority, created_at_ts, state, payload_json)
         VALUES (?1, ?2, ?3, ?4, ?5)",
    )
    .and_then(|mut insert| {
        insert.execute(params![
            job.id.to_string(),
            job.priority,
            job.created_at.timestamp_millis(),
            state_str.trim_matches('"'),
            json
        ])
    })
    .map_err(|e| {
        tr!(
            "Erro ao salvar a fila: {e}",
            "Error saving the queue: {e}",
            "Error al guardar la cola: {e}"
        )
    })?;
    Ok(())
}

fn load_jobs_from_db(conn: &Connection) -> Result<(Vec<Job>, usize), String> {
    let mut stmt = conn
        .prepare("SELECT id,payload_json FROM queue_jobs ORDER BY priority DESC, created_at_ts ASC")
        .map_err(|e| e.to_string())?;
    let mut rows = stmt.query([]).map_err(|e| e.to_string())?;
    let mut jobs = Vec::new();
    let mut unreadable = 0;
    while let Some(row) = rows.next().map_err(|e| e.to_string())? {
        let job = row
            .get::<_, String>(1)
            .ok()
            .and_then(|s| serde_json::from_str::<Job>(&s).ok());
        if let Some(j) = job.filter(|j| {
            row.get::<_, String>(0)
                .is_ok_and(|id| id == j.id.to_string())
        }) {
            jobs.push(j)
        } else {
            // Keep the original row intact for repair, never schedule untrusted fields.
            unreadable += 1;
        }
    }
    Ok((jobs, unreadable))
}

/// Every request passes `spec::normalize_for_enqueue`, the phone's included (`remote`).
/// Before the engines are probed nothing is known about FFmpeg, so its filters are not held
/// against the request; a filter that is really missing still fails the job with its message.
pub(crate) fn admit(
    spec: DownloadSpec,
    remote: bool,
    probed: Option<&crate::bins::FfmpegCapabilities>,
) -> Result<DownloadSpec, String> {
    use crate::bins::FfmpegCapabilities;
    use crate::spec::{EnqueueContext, Origin};
    let unknown = FfmpegCapabilities {
        has_whisper: true,
        has_rubberband: true,
        has_soxr: true,
        has_libass: true,
        has_loudnorm: true,
        has_silenceremove: true,
        has_showwavespic: true,
        has_showspectrumpic: true,
        has_palettegen: true,
        ..FfmpegCapabilities::default()
    };
    let ctx = EnqueueContext {
        origin: if remote {
            Origin::Phone
        } else {
            Origin::Desktop
        },
        capabilities: probed.unwrap_or(&unknown),
    };
    crate::spec::normalize_for_enqueue(spec, ctx).map_err(String::from)
}

/// Stops a worker because the app is closing. Like a schedule rule, the stop holds the job
/// instead of pausing it, so it returns to the queue and resumes on the next start; a job the
/// owner paused just before stays paused.
fn stop_for_exit(handle: &ActiveJobHandle) {
    if !handle.paused_flag.swap(true, Ordering::SeqCst) {
        handle.paused_by_rule.store(true, Ordering::SeqCst);
    }
    handle.job_group.terminate();
}

/// State a job keeps once its worker stops: held by a rule or by the app closing it waits in the
/// queue, canceled it stays canceled whatever the pipeline returned.
fn settle_after_run(finished_job: &mut Job, held: bool, canceled: bool, stopping: bool) {
    if finished_job.state == JobState::Paused && held {
        finished_job.state = JobState::Queued;
        finished_job.progress.speed_bps = 0;
        finished_job.progress.stage = if stopping {
            tr!(
                "Na fila (retomando)",
                "Queued (resuming)",
                "En cola (reanudando)"
            )
        } else {
            tr!(
                "Aguardando agenda",
                "Waiting for schedule",
                "Esperando horario"
            )
        };
        finished_job.finished_at = None;
    }
    // A cancel that arrives after the delivery leaves the job done, Library included (F10-8).
    if canceled && finished_job.state != JobState::Done {
        finished_job.state = JobState::Canceled;
        finished_job.finished_at = Some(Utc::now());
        finished_job.progress.speed_bps = 0;
        finished_job.progress.stage = tr!("Cancelado", "Canceled", "Cancelado");
        finished_job.error = None;
    }
}

static CLEANUP_FAILURES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Failed attempts to delete a job folder since the app opened, for the diagnostic report.
pub fn cleanup_failures() -> u64 {
    CLEANUP_FAILURES.load(Ordering::Relaxed)
}

/// Job folders that could not be deleted yet (a player or an antivirus holding a file).
#[derive(Default)]
pub(crate) struct PendingDirs {
    dirs: Mutex<BTreeSet<PathBuf>>,
    wake: Notify,
}

impl PendingDirs {
    /// Deletes `dir` with everything in it; on failure it waits for the next retry.
    pub(crate) fn discard(&self, dir: PathBuf) -> bool {
        self.discard_if(dir, || true)
    }

    /// Deletes `dir` when `unused` still says no job owns it, all under this lock: a retry or a
    /// dispatch that takes the folder back (`forget`) waits for a deletion in progress, so the
    /// files its new run writes are never lost. Nobody holds the queue's lock while calling here
    /// or `forget`, so the order is always these folders, then the queue.
    pub(crate) fn discard_if(&self, dir: PathBuf, unused: impl FnOnce() -> bool) -> bool {
        let mut dirs = self.dirs.lock();
        if !unused() {
            dirs.remove(&dir);
            return false;
        }
        let removed = Self::remove(&dir);
        if removed {
            dirs.remove(&dir);
        } else if dirs.insert(dir) {
            self.wake.notify_one();
        }
        removed
    }

    /// The folder belongs to a job again: stop trying to delete it (F10-2).
    pub(crate) fn forget(&self, dir: &Path) {
        self.dirs.lock().remove(dir);
    }

    /// Tries every waiting folder again.
    pub(crate) fn retry(&self) {
        let waiting: Vec<PathBuf> = self.dirs.lock().iter().cloned().collect();
        for dir in waiting {
            // Under the lock: a `forget` in between wins.
            let mut dirs = self.dirs.lock();
            if dirs.contains(&dir) && Self::remove(&dir) {
                dirs.remove(&dir);
            }
        }
    }

    pub(crate) fn len(&self) -> usize {
        self.dirs.lock().len()
    }

    fn remove(dir: &Path) -> bool {
        let gone =
            || fs::symlink_metadata(dir).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound);
        let mut last = None;
        for attempt in 0..3 {
            match fs::remove_dir_all(dir) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => last = Some(e.kind()),
                _ => return true,
            }
            // Two commands deleting the same folder: Windows refuses the second while the
            // first deletion is pending, then the folder is gone.
            if gone() {
                return true;
            }
            if attempt < 2 {
                std::thread::sleep(Duration::from_millis(40));
            }
        }
        CLEANUP_FAILURES.fetch_add(1, Ordering::Relaxed);
        eprintln!(
            "[boladao] Pasta temporária de um item ainda em uso ({:?}); nova tentativa em 30 s.",
            last
        );
        false
    }
}

/// The Library's record of a finished job: its first output and the digests of every output.
fn library_entry(
    job: &Job,
    file_size_bytes: u64,
    fingerprints: &[Option<String>],
) -> Option<LibraryEntry> {
    let primary = job.outputs.first()?.clone();
    Some(LibraryEntry {
        id: job.id,
        url: job.url.clone(),
        dedup_key: job.dedup_key.clone(),
        platform_id: job.source.platform_id.clone(),
        platform_name: job.source.platform_name.clone(),
        title: job.title.clone(),
        channel_or_artist: job.channel_or_artist.clone(),
        thumb_url: job.thumb_url.clone(),
        is_playlist_origin: job.local.is_none() && job.group_id.is_some(),
        playlist_url: job.collection_url.clone(),
        mode: job.spec.mode,
        format_badge: job.format_badge(),
        primary_path: primary,
        extra_hashes: fingerprints.iter().skip(1).cloned().collect(),
        extra_paths: job.outputs.iter().skip(1).cloned().collect(),
        file_exists: true,
        file_issue: None,
        waveform_url: None,
        spectrogram_url: None,
        details: crate::library::MediaProbeDetails {
            file_size_bytes,
            sample_hash: fingerprints.first().cloned().flatten(),
            ..Default::default()
        },
        equivalent_cmd: job.equivalent_cmd.clone(),
        spec: job.spec.clone(),
        created_at: Utc::now(),
    })
}

/// The site's id of the media a job downloads: 1.3.0 keys were `platform:id:…`, later ones the
/// address itself.
fn media_id(job: &Job) -> Option<String> {
    let key = job.dedup_key.as_str();
    if !key.contains("://") {
        return key
            .split(':')
            .nth(1)
            .filter(|id| !id.is_empty())
            .map(str::to_owned);
    }
    [key, job.url.as_str()].iter().find_map(|raw| {
        let url = reqwest::Url::parse(raw).ok()?;
        url.query_pairs()
            .find(|(k, _)| k == "v")
            .map(|(_, v)| v.into_owned())
            .filter(|v| !v.is_empty())
    })
}

/// Partial files a public job (1.3.0, `private_work = false`) left loose in `tmp`, found by the
/// `[id]` its file names carry. Job folders and anything without a partial suffix stay.
fn loose_partials(tmp: &Path, id: &str) -> Vec<PathBuf> {
    if id.is_empty() {
        return Vec::new();
    }
    let tag = format!("[{id}]");
    let partial = |name: &str| {
        name.ends_with(".part")
            || name.ends_with(".ytdl")
            || name.ends_with(".temp")
            || name.contains(".part-Frag")
    };
    let mut found = Vec::new();
    let mut pending = vec![tmp.to_path_buf()];
    while let Some(dir) = pending.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            match entry.file_type() {
                // Job folders are cleaned as a whole by their own job.
                Ok(t) if t.is_dir() && !(dir == tmp && is_job_dir_name(&name)) => {
                    pending.push(entry.path())
                }
                Ok(t) if t.is_file() && name.contains(&tag) && partial(&name) => {
                    found.push(entry.path())
                }
                _ => {}
            }
        }
    }
    found
}

/// A folder name the app gives a job in `.boladao-tmp`: 8 or 32 lowercase hex digits, or the
/// Studio's hyphenated UUID.
fn is_job_dir_name(name: &str) -> bool {
    (matches!(name.len(), 8 | 32) && name.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')))
        || (name.len() == 36 && Uuid::parse_str(name).is_ok_and(|u| u.to_string() == name))
}

/// Whether a job still uses the folder `name` (M1: checked again right before deleting it).
fn job_dir_in_use(name: &str, jobs: &[(Uuid, JobState)]) -> bool {
    if name.len() == 36 {
        // A finished Studio job releases its own stage (`studio::release_stage`).
        return jobs
            .iter()
            .any(|(id, state)| id.to_string() == name && *state != JobState::Canceled);
    }
    jobs.iter()
        .any(|(id, state)| id.simple().to_string().starts_with(name) && state.keeps_partial_files())
}

/// The folder in `.boladao-tmp` that belongs to `job`: the Studio's stage for a local job.
fn job_dir(job: &Job) -> PathBuf {
    if job.local.is_some() {
        crate::job::stage_dir(job.id, &job.spec.output_root)
    } else {
        job_temp_dir(job.id, &job.spec.output_root, job.private_work)
    }
}

/// Job folders in each root's `.boladao-tmp` that no job can use any more: the job was removed,
/// finished or canceled. Only names the app creates count (8 or 32 lowercase hex digits, the
/// first ones from 1.3.0, and the Studio's hyphenated UUID); any other folder or file stays.
/// A folder of the 2.0.0 format is this profile's only with its mark (`tag`, F10-3); an
/// unmarked one goes only when it is named after one of this profile's jobs.
fn stale_job_dirs<'a>(
    roots: impl IntoIterator<Item = &'a Path>,
    jobs: &[(Uuid, JobState)],
    tag: &str,
) -> Vec<PathBuf> {
    let roots: BTreeSet<&Path> = roots.into_iter().collect();
    let mut stale = Vec::new();
    for root in roots {
        let Ok(entries) = fs::read_dir(root.join(crate::paths::TEMP_SUBDIR_NAME)) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            // Never follows a link out of the folder.
            if !is_job_dir_name(&name) || !entry.file_type().is_ok_and(|t| t.is_dir()) {
                continue;
            }
            let ours = name.len() == 8
                || match crate::paths::owner_of(&entry.path()) {
                    Some(owner) => owner == tag,
                    None => jobs
                        .iter()
                        .any(|(id, _)| id.simple().to_string() == name || id.to_string() == name),
                };
            if ours && !job_dir_in_use(&name, jobs) {
                stale.push(entry.path());
            }
        }
    }
    stale
}

/// A download asked by the phone only runs through the protected proxy, which keeps it off the
/// local network. Without it the job fails and says so.
fn remote_blocked(job: &Job, public_proxy: Option<&str>) -> Option<crate::errors::JobError> {
    if job.remote_origin.is_none() || job.local.is_some() || public_proxy.is_some() {
        return None;
    }
    Some(crate::errors::JobError {
        code: "proxy_unavailable".into(),
        message_pt: tr!(
            "A conexão protegida para pedidos do celular não abriu.",
            "The protected connection for phone requests didn't open.",
            "La conexión protegida para pedidos del teléfono no se abrió."
        ),
        hint_pt: Some(tr!(
            "Feche e abra o Boladão, depois tente de novo.",
            "Close and reopen Boladão, then try again.",
            "Cierra y abre Boladão, luego inténtalo de nuevo."
        )),
        action: crate::errors::ErrorAction::None,
        transient: false,
        suggest_impersonate: false,
    })
}

fn idle_temp_roots<'a>(
    jobs: impl IntoIterator<Item = (&'a Path, JobState)>,
    extra_roots: impl IntoIterator<Item = &'a Path>,
) -> Vec<PathBuf> {
    let mut all: BTreeSet<&Path> = BTreeSet::new();
    let mut busy: BTreeSet<&Path> = BTreeSet::new();
    for (root, state) in jobs {
        all.insert(root);
        if state.keeps_partial_files() {
            busy.insert(root);
        }
    }
    all.extend(extra_roots);
    all.into_iter()
        .filter(|root| !busy.contains(root))
        .map(Path::to_path_buf)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_temp_files_of_jobs_that_can_still_resume() {
        let music = Path::new(r"C:\Musicas");
        let video = Path::new(r"C:\Videos");
        let custom = Path::new(r"D:\Custom");
        let jobs = [
            (video, JobState::Paused),
            (video, JobState::Done),
            (custom, JobState::Done),
            (custom, JobState::Canceled),
        ];
        let idle = idle_temp_roots(jobs, [music, video]);
        assert_eq!(idle, vec![music.to_path_buf(), custom.to_path_buf()]);

        for pending in [
            JobState::Queued,
            JobState::Downloading,
            JobState::Failed,
            JobState::Workshop,
        ] {
            assert!(
                idle_temp_roots([(music, pending)], [music]).is_empty(),
                "{pending:?} must keep its .part files"
            );
        }
    }

    #[test]
    fn malformed_queue_rows_are_preserved_and_reported() {
        let db = Connection::open_in_memory().unwrap();
        assert!(load_jobs_from_db(&db).is_err());
        db.execute_batch("CREATE TABLE queue_jobs(id,payload_json,priority,created_at_ts);INSERT INTO queue_jobs VALUES('a','invalid',0,0);").unwrap();
        let (jobs, errors) = load_jobs_from_db(&db).unwrap();
        assert!(jobs.is_empty());
        assert_eq!(errors, 1);
        assert_eq!(
            db.query_row("SELECT payload_json FROM queue_jobs", [], |r| r
                .get::<_, String>(0))
                .unwrap(),
            "invalid"
        );
    }

    #[test]
    fn reservation_distinguishes_edits_and_destination() {
        let a = DownloadSpec::default();
        let mut b = a.clone();
        b.section_start_s = Some(5.0);
        assert_ne!(intent(&a, None), intent(&b, None));
        b = a.clone();
        b.output_root.push("other");
        assert_ne!(intent(&a, None), intent(&b, None));
        let d = crate::mobile::Delivery {
            device: Uuid::new_v4(),
            temporary: true,
            remote: false,
        };
        assert_eq!(intent(&a, Some(&d)), intent(&b, Some(&d)));
    }

    use crate::ipc::startup::{open_store, StoreHealth};
    use crate::job::test_job;
    use crate::paths::TEMP_SUBDIR_NAME;

    fn set_read_only(path: &Path, on: bool) {
        let mut perm = fs::metadata(path).unwrap().permissions();
        #[allow(clippy::permissions_set_readonly_false)]
        perm.set_readonly(on);
        fs::set_permissions(path, perm).unwrap();
    }

    fn with_partials(job: &Job) -> PathBuf {
        let folder = job_temp_dir(job.id, &job.spec.output_root, job.private_work);
        fs::create_dir_all(folder.join("parts")).unwrap();
        fs::create_dir_all(folder.join("out")).unwrap();
        fs::write(folder.join("parts").join("v.f137.mp4.part"), b"partial").unwrap();
        fs::write(folder.join("publication.json"), b"[]").unwrap();
        folder
    }

    fn worker() -> ActiveJobHandle {
        ActiveJobHandle {
            job_group: Arc::new(JobGroup::new().unwrap()),
            paused_flag: Default::default(),
            paused_by_rule: Default::default(),
            canceled_flag: Default::default(),
        }
    }

    #[test]
    fn the_queue_opens_over_a_read_only_profile_with_its_jobs() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("boladao.db");
        let job = test_job(&dir.path().join("Videos"), JobState::Queued);
        {
            let mut conn = Connection::open(&db).unwrap();
            init_queue_db(&mut conn).unwrap();
            persist_job_row(&conn, &job).unwrap();
        }
        let before = fs::read(&db).unwrap();
        set_read_only(&db, true);

        let (library, library_health) = LibraryStore::open_degradable(&db).unwrap();
        let (conn, (jobs, unreadable), health) = open_store(&db, init_queue_db).unwrap();
        assert_eq!(
            (library_health, health),
            (StoreHealth::ReadOnly, StoreHealth::ReadOnly)
        );
        assert_eq!(jobs.iter().map(|j| j.id).collect::<Vec<_>>(), [job.id]);
        assert_eq!(unreadable, 0);
        // The session keeps working on its copy.
        let mut paused = job.clone();
        paused.state = JobState::Paused;
        persist_job_row(&conn, &paused).unwrap();
        assert!(library.get_by_id(job.id).is_none());
        drop((conn, library));

        set_read_only(&db, false);
        assert_eq!(fs::read(&db).unwrap(), before);
    }

    #[test]
    fn the_queue_opens_over_a_corrupt_profile_empty() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("boladao.db");
        let garbage = b"half of a database copied by a sync tool".repeat(40);
        fs::write(&db, &garbage).unwrap();

        let (_, library_health) = LibraryStore::open_degradable(&db).unwrap();
        let (conn, (jobs, _), health) = open_store(&db, init_queue_db).unwrap();
        assert_eq!(
            (library_health, health),
            (StoreHealth::Unavailable, StoreHealth::Unavailable)
        );
        assert!(jobs.is_empty());
        persist_job_row(&conn, &test_job(dir.path(), JobState::Queued)).unwrap();
        drop(conn);
        assert_eq!(fs::read(&db).unwrap(), garbage);
    }

    #[test]
    fn a_job_folder_holds_everything_the_job_left() {
        let root = Path::new("videos");
        let id = Uuid::new_v4();
        let hex = id.simple().to_string();
        let private = job_temp_dir(id, root, true);
        assert_eq!(private, root.join(TEMP_SUBDIR_NAME).join(&hex));
        // Staging (`out`) and the publication manifest next to it live inside it.
        assert_eq!(
            staging_dir(id, root, true).parent(),
            Some(private.as_path())
        );
        // The Studio's stage of a local job.
        assert_eq!(
            crate::job::stage_dir(id, root),
            root.join(TEMP_SUBDIR_NAME).join(id.to_string())
        );
        // Jobs saved by 1.3.0 used the first 8 digits.
        assert_eq!(
            job_temp_dir(id, root, false),
            root.join(TEMP_SUBDIR_NAME).join(&hex[..8])
        );
    }

    #[test]
    fn startup_removes_only_folders_no_job_can_use() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let t = root.join(TEMP_SUBDIR_NAME);
        let s = |id: Uuid| id.simple().to_string();
        let [queued, paused_old, failed, done, canceled, gone, gone_old] =
            [(); 7].map(|_| Uuid::new_v4());
        // The Studio names its folders by the job's hyphenated UUID.
        let [studio_running, studio_done, studio_gone] = [(); 3].map(|_| Uuid::new_v4());
        let keep = [
            t.join(s(queued)),
            t.join(&s(paused_old)[..8]),
            t.join(s(failed)),
            t.join("notas"),
            t.join("ABCDEF12"),
            t.join(studio_running.to_string()),
            t.join(studio_done.to_string()),
        ];
        let mut stale = vec![
            t.join(s(done)),
            t.join(s(canceled)),
            t.join(s(gone)),
            t.join(&s(gone_old)[..8]),
            t.join(studio_gone.to_string()),
        ];
        for d in keep.iter().chain(&stale) {
            fs::create_dir_all(d.join("parts")).unwrap();
            crate::paths::mark_owner(d, "perfil-a").unwrap();
        }
        // Another profile's folder in the same destination, and one nobody marked (F10-3).
        let foreign = t.join(s(Uuid::new_v4()));
        crate::paths::mark_owner(&foreign, "perfil-b").unwrap();
        let unmarked_unknown = t.join(s(Uuid::new_v4()));
        fs::create_dir_all(&unmarked_unknown).unwrap();
        let unmarked_done = Uuid::new_v4();
        fs::create_dir_all(t.join(s(unmarked_done))).unwrap();
        stale.push(t.join(s(unmarked_done)));
        fs::write(t.join("media [x].part"), b"x").unwrap();
        let jobs = [
            (queued, JobState::Queued),
            (paused_old, JobState::Paused),
            (failed, JobState::Failed),
            (done, JobState::Done),
            (canceled, JobState::Canceled),
            (studio_running, JobState::Workshop),
            // A finished Studio job releases its own stage (`studio::release_stage`).
            (studio_done, JobState::Done),
            (unmarked_done, JobState::Done),
        ];
        let mut found = stale_job_dirs([root, root], &jobs, "perfil-a");
        found.sort();
        stale.sort();
        assert_eq!(found, stale);
        assert!(!found.contains(&foreign) && !found.contains(&unmarked_unknown));
    }

    #[test]
    fn a_cancel_that_arrives_after_publication_keeps_the_job_done() {
        let mut job = test_job(Path::new("x"), JobState::Done);
        job.outputs = vec![PathBuf::from("x/a.mp4")];
        settle_after_run(&mut job, false, true, false);
        assert_eq!(job.state, JobState::Done);
        let mut running = test_job(Path::new("x"), JobState::Downloading);
        settle_after_run(&mut running, false, true, false);
        assert_eq!(running.state, JobState::Canceled);
    }

    #[cfg(windows)]
    #[test]
    fn a_folder_back_in_use_is_never_deleted_by_the_pending_cleanup() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = tempfile::tempdir().unwrap();
        let folder = with_partials(&test_job(dir.path(), JobState::Canceled));
        let file = folder.join("parts").join("v.f137.mp4.part");
        let lock = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&file)
            .unwrap();
        let pending = PendingDirs::default();
        assert!(!pending.discard(folder.clone()));
        // "Try again": the job owns its folder again.
        pending.forget(&folder);
        drop(lock);
        pending.retry();
        assert!(file.is_file(), "the new run's files stay");
        assert_eq!(pending.len(), 0);
    }

    #[test]
    fn discarding_a_job_folder_takes_everything_and_tolerates_a_missing_one() {
        let dir = tempfile::tempdir().unwrap();
        let pending = PendingDirs::default();
        for private in [true, false] {
            let mut job = test_job(dir.path(), JobState::Canceled);
            job.private_work = private;
            let folder = with_partials(&job);
            assert!(pending.discard(folder.clone()));
            assert!(!folder.exists());
            assert!(pending.discard(folder), "already gone");
        }
        assert_eq!(pending.len(), 0);
    }

    #[cfg(windows)]
    #[test]
    fn a_locked_job_folder_is_removed_once_released() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = tempfile::tempdir().unwrap();
        let folder = with_partials(&test_job(dir.path(), JobState::Done));
        let file = folder.join("out").join("a.mp4");
        fs::write(&file, b"published copy").unwrap();
        // A player holding the file open blocks the deletion.
        let lock = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&file)
            .unwrap();
        let pending = PendingDirs::default();
        assert!(!pending.discard(folder.clone()));
        assert_eq!(pending.len(), 1);
        pending.retry();
        assert_eq!(pending.len(), 1, "still locked");
        drop(lock);
        pending.retry();
        assert!(!folder.exists());
        assert_eq!(pending.len(), 0);
    }

    #[test]
    fn quitting_keeps_running_downloads_in_the_queue() {
        let running = worker();
        let paused_by_owner = worker();
        paused_by_owner.paused_flag.store(true, Ordering::SeqCst);
        for handle in [&running, &paused_by_owner] {
            stop_for_exit(handle);
        }

        // Both workers stop and report Paused, as the pipeline does.
        let settled = [&running, &paused_by_owner].map(|handle| {
            let mut finished = test_job(Path::new("videos"), JobState::Paused);
            settle_after_run(
                &mut finished,
                handle.paused_by_rule.load(Ordering::SeqCst),
                handle.canceled_flag.load(Ordering::SeqCst),
                true,
            );
            finished
        });
        assert_eq!(settled[0].state, JobState::Queued);
        assert_eq!(
            settled[0].progress.stage,
            tr!(
                "Na fila (retomando)",
                "Queued (resuming)",
                "En cola (reanudando)"
            )
        );
        assert_eq!(settled[1].state, JobState::Paused);
    }

    #[test]
    fn every_request_passes_the_single_gate() {
        let mut spec = DownloadSpec::default();
        spec.use_download_archive = true;
        spec.workshop.loudnorm_lufs = Some(-14.0);
        // Engines still extracting: FFmpeg's filters are unknown, so they are not held against it.
        let desktop = admit(spec.clone(), false, None).expect("valid desktop request");
        assert!(desktop.use_download_archive);
        // The phone's requests get the phone's rules.
        assert!(
            !admit(spec.clone(), true, None)
                .unwrap()
                .use_download_archive
        );
        // Once probed, a missing filter is refused up front.
        let without = crate::bins::FfmpegCapabilities::default();
        assert!(admit(spec.clone(), false, Some(&without)).is_err());
        spec.workshop.loudnorm_lufs = Some(-10.0);
        assert!(admit(spec, false, None).is_err(), "out of range");
    }

    async fn queue_at(dir: &Path) -> Arc<QueueManager> {
        let mut cfg = AppSettings::default();
        cfg.music_root = dir.join("Music");
        cfg.video_root = dir.join("Videos");
        let db = dir.join("boladao.db");
        let (library, _) = LibraryStore::open_degradable(&db).unwrap();
        let limiter = crate::limiter::BandwidthLimiter::start(
            crate::limiter::BandwidthProfile::Unlimited,
            0,
            0,
            0,
        )
        .await;
        QueueManager::open_at(
            &db,
            BinManager::with_root(dir.join("bin")),
            limiter,
            GameModeMonitor::new(),
            Arc::new(library),
            Arc::new(RwLock::new(cfg)),
        )
        .unwrap()
        .0
    }

    /// A download whose Workshop step failed, its files still in the job's folder.
    fn retained_job(root: &Path) -> (Job, PathBuf) {
        let mut job = test_job(root, JobState::Failed);
        let out = staging_dir(job.id, root, true);
        fs::create_dir_all(&out).unwrap();
        fs::write(out.join("Vídeo.mp4"), b"original video").unwrap();
        fs::write(
            out.join("Vídeo.pt.srt"),
            b"1\n00:00:01,000 --> 00:00:02,000\nOi\n",
        )
        .unwrap();
        // What the failed conversion left behind is never published.
        fs::write(out.join("Vídeo.ws_tmp.mkv"), b"half").unwrap();
        job.retained = vec![out.join("Vídeo.mp4"), out.join("Vídeo.pt.srt")];
        job.error = Some(crate::errors::map_stderr_to_job_error(
            "Conversion failed!",
            "youtube",
            "C:",
        ));
        let folder = job_temp_dir(job.id, root, true);
        (job, folder)
    }

    /// F9's load: 200 links with names and a time, as `enqueue_batch` sends them.
    fn load_batch(root: &Path, round: usize) -> Vec<(Uuid, EnqueueRequest)> {
        let at = Some(Utc::now().timestamp() + 3600);
        (0..200)
            .map(|n| {
                let mut spec = DownloadSpec {
                    output_root: root.to_owned(),
                    ..Default::default()
                };
                spec.edits.get_or_insert_with(Default::default).name = format!("Carga {n}");
                let req = EnqueueRequest {
                    at,
                    delivery: None,
                    url: format!("https://example.com/qa-carga-{round}-{n}"),
                    title: None,
                    channel_or_artist: None,
                    thumb_url: None,
                    duration_s: None,
                    estimated_bytes: None,
                    extractor_key: None,
                    spec,
                    high_priority: false,
                    force_duplicate: true,
                    group_id: None,
                    collection_url: None,
                    group_title: None,
                    playlist_index: None,
                };
                (Uuid::new_v4(), req)
            })
            .collect()
    }

    /// The queue's side of a 200-link batch (F9's load): queuing (duplicates, rules, one
    /// transaction), the answer and the snapshot the window gets, printed so a change can be
    /// measured; and a reader of the queue, as the window's commands are, never waits for it.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_batch_of_200_links_is_queued_quickly() {
        let dir = tempfile::tempdir().unwrap();
        let queue = queue_at(dir.path()).await;
        let root = dir.path().join("Videos");
        for round in 0..3 {
            let batch = load_batch(&root, round);
            let started = Instant::now();
            queue.duplicates(&batch).unwrap();
            let duplicates = started.elapsed();
            let started = Instant::now();
            let (_, jobs) = queue.enqueue_selection(batch, None, true).unwrap();
            let queued = started.elapsed();
            let started = Instant::now();
            let answer = serde_json::to_vec(&jobs).unwrap();
            let answered = started.elapsed();
            let started = Instant::now();
            let payload = serde_json::to_vec(&queue.public_snapshot()).unwrap();
            let snapshot = started.elapsed();
            eprintln!(
                "lote {round}: duplicados {duplicates:?}; fila {queued:?}; resposta {answered:?} ({} kB); snapshot {snapshot:?} ({} kB, {} jobs)",
                answer.len() / 1024,
                payload.len() / 1024,
                queue.public_snapshot().len()
            );
            assert_eq!(jobs.len(), 200);
        }

        // The list is not locked through the transaction (it was: 25 ms of 52 in debug). Another
        // connection holds the file, so the batch's transaction waits for as long as it takes to
        // read the queue many times; with the list locked, no read would get in.
        queue
            .db
            .lock()
            .busy_timeout(Duration::from_secs(60))
            .unwrap();
        let holder = Connection::open(dir.path().join("boladao.db")).unwrap();
        holder.execute_batch("BEGIN IMMEDIATE").unwrap();
        let batch = load_batch(&root, 3);
        let enqueuing = {
            let queue = queue.clone();
            std::thread::spawn(move || queue.enqueue_selection(batch, None, true).unwrap().1.len())
        };
        let mut waiting = 0;
        for _ in 0..100 {
            let list = queue.jobs.try_read_for(Duration::from_secs(5));
            assert_eq!(
                list.expect("a reader never waits for a batch").len(),
                600,
                "the batch is listed only once saved"
            );
            // Held by the batch: its transaction is the one waiting.
            waiting += usize::from(queue.db.try_lock().is_none());
            std::thread::sleep(Duration::from_millis(5));
        }
        holder.execute_batch("COMMIT").unwrap();
        assert_eq!(enqueuing.join().unwrap(), 200);
        assert_eq!(queue.jobs.read().len(), 800);
        eprintln!("leituras com o lote esperando: {waiting} de 100");
    }

    /// Saves `job` in the profile before the queue opens, as a previous session would have.
    fn saved(dir: &Path, job: &Job) {
        let mut conn = Connection::open(dir.join("boladao.db")).unwrap();
        init_queue_db(&mut conn).unwrap();
        persist_job_row(&conn, job).unwrap();
    }

    #[tokio::test]
    async fn keeping_the_original_publishes_it_and_finishes_the_job() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("Videos");
        let (job, folder) = retained_job(&root);
        saved(dir.path(), &job);
        let queue = queue_at(dir.path()).await;

        queue.keep_original(job.id).await.unwrap();
        let done = queue.get_job(job.id).unwrap();
        assert_eq!(done.state, JobState::Done);
        assert!(done.error.is_none() && done.retained.is_empty());
        assert_eq!(done.outputs.first(), Some(&root.join("Vídeo.mp4")));
        assert_eq!(fs::read(root.join("Vídeo.mp4")).unwrap(), b"original video");
        assert!(root.join("Vídeo.pt.srt").is_file());
        assert!(!root.join("Vídeo.ws_tmp.mkv").exists());
        assert!(
            queue.library.get_by_id(job.id).is_some(),
            "it enters the Library"
        );
        assert!(!folder.exists());
        // Only a failed job with retained files offers it.
        assert!(queue.keep_original(job.id).await.is_err());
    }

    #[tokio::test]
    async fn keeping_the_original_never_publishes_workshop_leftovers() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("Videos");
        let (mut job, _) = retained_job(&root);
        // An interrupted run left an intermediate among the files it listed.
        let out = staging_dir(job.id, &root, true);
        let leftover = out.join("Vídeo.ws_tmp.mp4");
        fs::write(&leftover, b"half converted").unwrap();
        job.retained.push(leftover);
        saved(dir.path(), &job);
        let queue = queue_at(dir.path()).await;

        queue.keep_original(job.id).await.unwrap();
        assert!(!root.join("Vídeo.ws_tmp.mp4").exists());
        let done = queue.get_job(job.id).unwrap();
        assert!(done
            .outputs
            .iter()
            .all(|p| !crate::workshop::is_intermediate(p)));
        assert_eq!(done.outputs.first(), Some(&root.join("Vídeo.mp4")));
    }

    #[tokio::test]
    async fn keeping_after_a_partial_failure_publishes_the_converted_file() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("Music");
        let mut job = test_job(&root, JobState::Failed);
        let out = staging_dir(job.id, &root, true);
        fs::create_dir_all(&out).unwrap();
        // m4a → mp3 worked, then Whisper failed; an older version listed only the m4a.
        fs::write(out.join("Faixa.mp3"), b"converted").unwrap();
        fs::write(out.join("Faixa.ws_tmp.wav"), b"scratch").unwrap();
        job.retained = vec![out.join("Faixa.m4a")];
        saved(dir.path(), &job);
        let queue = queue_at(dir.path()).await;

        queue.keep_original(job.id).await.unwrap();
        assert_eq!(fs::read(root.join("Faixa.mp3")).unwrap(), b"converted");
        assert!(!root.join("Faixa.ws_tmp.wav").exists());
        let done = queue.get_job(job.id).unwrap();
        assert_eq!(done.outputs.first(), Some(&root.join("Faixa.mp3")));
    }

    #[tokio::test]
    async fn keeping_with_nothing_left_changes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("Music");
        let mut job = test_job(&root, JobState::Failed);
        let out = staging_dir(job.id, &root, true);
        fs::create_dir_all(&out).unwrap();
        let scratch = out.join("Faixa.ws_tmp.wav");
        fs::write(&scratch, b"scratch").unwrap();
        job.retained = vec![out.join("Faixa.m4a")];
        saved(dir.path(), &job);
        let queue = queue_at(dir.path()).await;

        assert!(queue.keep_original(job.id).await.is_err());
        assert!(
            scratch.exists(),
            "nothing is deleted when nothing can be kept"
        );
        assert_eq!(queue.get_job(job.id).unwrap().state, JobState::Failed);
    }

    #[tokio::test]
    async fn discarding_the_original_deletes_it_and_keeps_the_failure() {
        let dir = tempfile::tempdir().unwrap();
        let (job, folder) = retained_job(&dir.path().join("Videos"));
        saved(dir.path(), &job);
        let queue = queue_at(dir.path()).await;

        queue.discard_original(job.id).unwrap();
        let failed = queue.get_job(job.id).unwrap();
        assert_eq!(failed.state, JobState::Failed);
        assert!(failed.retained.is_empty());
        assert!(!folder.exists());
        assert!(
            queue.discard_original(job.id).is_err(),
            "nothing left to discard"
        );
    }

    #[test]
    fn loose_partials_of_a_public_job_are_found_by_its_id() {
        let dir = tempfile::tempdir().unwrap();
        let tmp = dir.path().join(TEMP_SUBDIR_NAME);
        let mine = [
            tmp.join("YouTube")
                .join("Canal")
                .join("Filme [qa1].f137.mp4.part"),
            tmp.join("Filme [qa1].f137.mp4.ytdl"),
            tmp.join("Filme [qa1].f251.webm.part-Frag12"),
        ];
        let others = [
            tmp.join("Outro [qa2].part"),
            tmp.join("Filme [qa10].part"),
            tmp.join("a1b2c3d4").join("Filme [qa1].f137.mp4.part"),
            tmp.join("notas [qa1].txt"),
        ];
        for f in mine.iter().chain(&others) {
            fs::create_dir_all(f.parent().unwrap()).unwrap();
            fs::write(f, b"x").unwrap();
        }
        let mut found = loose_partials(&tmp, "qa1");
        found.sort();
        let mut expected = mine.to_vec();
        expected.sort();
        assert_eq!(found, expected);
        assert!(loose_partials(&tmp, "").is_empty());
    }

    #[test]
    fn the_media_id_comes_from_old_and_new_keys() {
        let mut job = test_job(Path::new("videos"), JobState::Paused);
        job.dedup_key = "youtube:qa130000002:video:compatible:1080".into();
        assert_eq!(media_id(&job).as_deref(), Some("qa130000002"));
        job.dedup_key = "https://youtube.com/watch?v=dQw4w9WgXcQ".into();
        assert_eq!(media_id(&job).as_deref(), Some("dQw4w9WgXcQ"));
        job.dedup_key = "https://example.org/".into();
        job.url = "https://example.org/".into();
        assert_eq!(media_id(&job), None);
    }

    #[tokio::test]
    async fn requests_that_normalize_alike_are_one_duplicate() {
        let dir = tempfile::tempdir().unwrap();
        let queue = queue_at(dir.path()).await;
        let request = |depth| {
            let mut spec = DownloadSpec::default();
            spec.output_root = dir.path().join("Music");
            spec.mode = crate::classify::MediaMode::Audio;
            spec.audio_format = crate::spec::AudioFormat::Aiff;
            spec.wav_bit_depth = depth;
            serde_json::from_value::<EnqueueRequest>(serde_json::json!({
                "url": "https://www.youtube.com/watch?v=dQw4w9WgXcQ", "title": null,
                "channel_or_artist": null, "thumb_url": null, "duration_s": null,
                "estimated_bytes": null, "extractor_key": null, "spec": spec,
                "high_priority": false, "force_duplicate": false, "group_id": null,
                "group_title": null, "playlist_index": null
            }))
            .unwrap()
        };
        // AIFF has no float: the gate turns 32-bit float into 24-bit, so both mean the same.
        let first = queue
            .enqueue_single(request(crate::spec::WavBitDepth::S24))
            .unwrap();
        assert!(matches!(first, EnqueueOutcome::Enqueued { .. }));
        let second = queue
            .enqueue_single(request(crate::spec::WavBitDepth::F32))
            .unwrap();
        assert!(matches!(second, EnqueueOutcome::AlreadyQueued { .. }));
    }

    #[tokio::test]
    async fn a_pause_reaches_a_job_whether_it_waits_or_runs() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("Videos");
        let waiting = test_job(&root, JobState::Queued);
        let running = test_job(&root, JobState::Downloading);
        saved(dir.path(), &waiting);
        saved(dir.path(), &running);
        let queue = queue_at(dir.path()).await;
        // The start-up turned the running job back into a queued one; dispatch it again by hand.
        let handle = Arc::new(worker());
        {
            let mut list = queue.jobs.write();
            let slot = list.iter_mut().find(|j| j.id == running.id).unwrap();
            slot.state = JobState::Downloading;
            queue
                .active_handles
                .lock()
                .insert(running.id, handle.clone());
        }
        queue.try_pause_job(waiting.id).unwrap();
        queue.try_pause_job(running.id).unwrap();
        assert_eq!(queue.get_job(waiting.id).unwrap().state, JobState::Paused);
        assert!(
            handle.paused_flag.load(Ordering::SeqCst),
            "the worker is told to stop"
        );
        assert!(!handle.paused_by_rule.load(Ordering::SeqCst));
    }

    fn gpu_failed(root: &Path, local: bool) -> Job {
        let mut job = test_job(root, JobState::Failed);
        if local {
            job.local = Some(crate::studio::Plan {
                prefer_gpu: true,
                ..Default::default()
            });
        }
        job.error = Some(crate::errors::JobError {
            code: "gpu_encoder_failed".into(),
            message_pt: "O encoder de vídeo da GPU falhou neste arquivo.".into(),
            hint_pt: None,
            action: crate::errors::ErrorAction::Retry,
            transient: false,
            suggest_impersonate: false,
        });
        job
    }

    #[tokio::test]
    async fn a_gpu_failure_can_be_retried_on_the_cpu() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("Videos");
        let studio = gpu_failed(&root, true);
        let mut download = gpu_failed(&root, false);
        // A montage (edits) with no recipe of its own.
        download.spec.edits = Some(crate::studio::Edits {
            join_cuts: vec![[0.0, 5.0], [10.0, 15.0]],
            name: "Montagem".into(),
            ..Default::default()
        });
        saved(dir.path(), &studio);
        saved(dir.path(), &download);
        let queue = queue_at(dir.path()).await;

        queue.retry_job_on_cpu(studio.id).unwrap();
        let again = queue.get_job(studio.id).unwrap();
        assert_eq!(again.state, JobState::Queued);
        assert!(again.error.is_none());
        assert!(
            !again.local.unwrap().prefer_gpu,
            "the Studio plan goes to the CPU"
        );

        queue.retry_job_on_cpu(download.id).unwrap();
        let again = queue.get_job(download.id).unwrap();
        assert_eq!(again.state, JobState::Queued);
        // Only the CPU switch: no recipe, so nothing is re-encoded that was not before (W3-I5).
        assert!(again.spec.workshop.gpu_off);
        assert!(again.spec.workshop.video_reencode.is_none());
        assert!(again.spec.edits.is_some());
    }

    #[tokio::test]
    async fn only_a_gpu_failure_offers_the_cpu() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("Videos");
        let mut other = gpu_failed(&root, true);
        other.error.as_mut().unwrap().code = "studio".into();
        let queued = test_job(&root, JobState::Queued);
        saved(dir.path(), &other);
        saved(dir.path(), &queued);
        let queue = queue_at(dir.path()).await;
        assert!(queue.retry_job_on_cpu(other.id).is_err());
        assert!(queue.retry_job_on_cpu(queued.id).is_err());
        assert!(queue.retry_job_on_cpu(Uuid::new_v4()).is_err());
        assert_eq!(queue.get_job(other.id).unwrap().state, JobState::Failed);
    }

    #[tokio::test]
    async fn keep_or_discard_in_progress_holds_the_other_commands() {
        let dir = tempfile::tempdir().unwrap();
        let (job, _) = retained_job(&dir.path().join("Videos"));
        saved(dir.path(), &job);
        let queue = queue_at(dir.path()).await;
        let claim = queue.claim_original(job.id).unwrap();
        assert!(queue.retry_job(job.id).is_err());
        assert!(queue.try_resume_job(job.id).is_err());
        assert!(queue.try_cancel_job(job.id).is_err());
        assert!(queue.remove_jobs(&[job.id]).is_err());
        drop(claim);
        assert!(queue.retry_job(job.id).is_ok());
    }

    #[tokio::test]
    async fn clearing_finished_jobs_spares_one_that_came_back() {
        let dir = tempfile::tempdir().unwrap();
        let job = test_job(&dir.path().join("Videos"), JobState::Canceled);
        saved(dir.path(), &job);
        let queue = queue_at(dir.path()).await;
        // Chosen as finished, then "Try again" before the removal.
        let chosen = queue.ids_where(|j| j.state == JobState::Canceled);
        queue.retry_job(job.id).unwrap();
        queue
            .remove_where(&chosen, |j| {
                matches!(j.state, JobState::Done | JobState::Canceled)
            })
            .unwrap();
        assert_eq!(queue.get_job(job.id).unwrap().state, JobState::Queued);
    }

    /// 2.1.0 measured the file first: a finished download stayed on screen as running for as long
    /// as the measure took. Without a window there is nothing to observe, so this reads the source.
    #[test]
    fn the_end_of_a_download_is_told_before_its_file_is_measured() {
        // Git may check this file out with Windows line endings.
        let source = include_str!("mod.rs").replace('\r', "");
        let start = source.find("async fn run_single_job_task").unwrap();
        let end = start + source[start..].find("\n    }\n").unwrap();
        let run = &source[start..end];
        let measured = run.find("self.measure(").unwrap();
        assert!(run.rfind("self.emit_queue_changed()").unwrap() < measured);
        assert!(run.rfind("\"job:completed\"").unwrap() < measured);
        assert!(!run.contains("analyze_completed_file"));
    }

    #[tokio::test]
    async fn a_degraded_queue_records_finished_downloads_in_the_library() {
        let dir = tempfile::tempdir().unwrap();
        // The Library opened normally on its file; the queue's database is read-only.
        let library_db = dir.path().join("biblioteca.db");
        let library = Arc::new(LibraryStore::open_at(&library_db).unwrap());
        let queue_db = dir.path().join("fila.db");
        let mut job = test_job(&dir.path().join("Videos"), JobState::Downloading);
        {
            let mut conn = Connection::open(&queue_db).unwrap();
            init_queue_db(&mut conn).unwrap();
            persist_job_row(&conn, &job).unwrap();
        }
        let mut perm = fs::metadata(&queue_db).unwrap().permissions();
        perm.set_readonly(true);
        fs::set_permissions(&queue_db, perm.clone()).unwrap();
        let mut cfg = AppSettings::default();
        cfg.music_root = dir.path().join("Music");
        cfg.video_root = dir.path().join("Videos");
        let limiter = crate::limiter::BandwidthLimiter::start(
            crate::limiter::BandwidthProfile::Unlimited,
            0,
            0,
            0,
        )
        .await;
        let (queue, health) = QueueManager::open_at(
            &queue_db,
            BinManager::with_root(dir.path().join("bin")),
            limiter,
            GameModeMonitor::new(),
            library.clone(),
            Arc::new(RwLock::new(cfg)),
        )
        .unwrap();
        assert_eq!(health, StoreHealth::ReadOnly);

        job.state = JobState::Done;
        job.outputs = vec![dir.path().join("Videos").join("a.mp4")];
        let entry = library_entry(&job, 10, &[Some("sha256:00".into())]).unwrap();
        queue.commit_result(&job, Some(&entry)).unwrap();
        assert!(
            library.get_by_id(job.id).is_some(),
            "the Library on disk shows it"
        );
        #[allow(clippy::permissions_set_readonly_false)]
        perm.set_readonly(false);
        fs::set_permissions(&queue_db, perm).unwrap();
    }

    #[test]
    fn a_phone_download_without_the_protected_proxy_says_why() {
        let mut job = test_job(Path::new("videos"), JobState::Downloading);
        assert!(remote_blocked(&job, None).is_none(), "desktop downloads");
        job.remote_origin = Some(Uuid::new_v4());
        assert!(remote_blocked(&job, Some("http://mobile:x@127.0.0.1:9")).is_none());
        let error = remote_blocked(&job, None).expect("a failed job always says why");
        assert_eq!(error.code, "proxy_unavailable");
        assert!(!error.message_pt.is_empty());
        assert!(!error.transient);
    }

    #[test]
    fn preserves_unowned_partial_files() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join(crate::paths::TEMP_SUBDIR_NAME);
        fs::create_dir_all(&dir).unwrap();
        let orphan = dir.join("media [1234567].part");
        fs::write(&orphan, b"saved").unwrap();
        cleanup_stale_temp_dirs(&[tmp.path().to_owned()]);
        assert!(orphan.is_file());
    }
}
