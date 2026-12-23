use crate::args::{build_ytdlp_args, format_equivalent_command, ExecContext};
use crate::bins::BinManager;
use crate::classify::{MediaMode, SourceKind};
use crate::errors::{map_stderr_to_job_error, ErrorAction, JobError};
use crate::paths::{
    created_before, deliver_keeping_both, extract_drive_label, free_disk_bytes, CollisionPolicy,
    TEMP_SUBDIR_NAME,
};
use crate::spec::{AudioFormat, DownloadSpec};
use crate::winproc::{spawn_in_job, JobGroup, ProcessPriority};
use crate::workshop::run_workshop_pipeline_kept;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Instant;
use tokio::io::{AsyncBufReadExt, BufReader};
use uuid::Uuid;

pub const LOG_RING_CAPACITY: usize = 300;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SourceMeta {
    pub platform_id: String,
    pub platform_name: String,
    pub extractor_key: String,
    pub kind: SourceKind,
    pub brand_color: String,
    pub icon_slug: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobState {
    Queued,
    Probing,
    WaitingPremiere,
    Downloading,
    Postprocessing,
    Workshop,
    Done,
    Failed,
    Paused,
    Canceled,
}

impl JobState {
    pub fn is_terminal(self) -> bool {
        matches!(self, Self::Done | Self::Failed | Self::Canceled)
    }

    pub fn is_active(self) -> bool {
        matches!(
            self,
            Self::Probing
                | Self::WaitingPremiere
                | Self::Downloading
                | Self::Postprocessing
                | Self::Workshop
        )
    }

    /// Whether the job may still resume from the `.part`/`.ytdl` files in `.boladao-tmp`
    /// (queued, active, paused, failed or interrupted). Only finished and canceled jobs let go of them.
    pub fn keeps_partial_files(self) -> bool {
        !matches!(self, Self::Done | Self::Canceled)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Progress {
    pub stage: String,
    pub pct: f64, // 0.0 ..= 1.0 monotonic across entire job
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub approximate: bool,
    pub speed_bps: u64,
    pub eta_s: Option<u64>,
}

impl Default for Progress {
    fn default() -> Self {
        Self {
            stage: tr!("Na fila", "Queued", "En cola"),
            pct: 0.0,
            downloaded_bytes: 0,
            total_bytes: None,
            approximate: false,
            speed_bps: 0,
            eta_s: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Job {
    #[serde(default)]
    pub private_work: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local: Option<crate::studio::Plan>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub not_before: Option<i64>,
    #[serde(skip)]
    pub outside_once: bool,
    #[serde(default)]
    pub delivery: Option<crate::mobile::Delivery>,
    // Immutable authorization context, independent of where the output goes.
    #[serde(default)]
    pub remote_origin: Option<Uuid>,
    #[serde(default)]
    pub sequence: u64,
    pub id: Uuid,
    pub url: String,
    pub dedup_key: String,
    pub source: SourceMeta,
    pub group_id: Option<Uuid>,
    #[serde(default)]
    pub collection_url: Option<String>,
    pub group_title: Option<String>,
    pub playlist_index: Option<u32>,
    pub title: String,
    pub channel_or_artist: String,
    pub thumb_url: Option<String>,
    pub duration_s: Option<f64>,
    pub estimated_bytes: Option<u64>,
    pub spec: DownloadSpec,
    pub state: JobState,
    pub progress: Progress,
    pub outputs: Vec<PathBuf>,
    pub error: Option<JobError>,
    pub attempts: u8,
    pub priority: i32,
    pub created_at: DateTime<Utc>,
    pub started_at: Option<DateTime<Utc>>,
    pub finished_at: Option<DateTime<Utc>>,
    pub log_tail: VecDeque<String>,
    pub equivalent_cmd: String,
    /// Downloaded files kept in the job's folder after the Workshop failed: the owner
    /// chooses to keep them as they are or to discard them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub retained: Vec<PathBuf>,
}

impl Job {
    /// The job for the interface: everything but the log tail, which `job_log` serves on its
    /// own. Cloning up to 300 lines per job only to clear them made each `queue:changed` of a
    /// 10 000-job queue cost 120–480 ms more.
    pub fn without_log(&self) -> Job {
        Job {
            private_work: self.private_work,
            local: self.local.clone(),
            not_before: self.not_before,
            outside_once: self.outside_once,
            delivery: self.delivery.clone(),
            remote_origin: self.remote_origin,
            sequence: self.sequence,
            id: self.id,
            url: self.url.clone(),
            dedup_key: self.dedup_key.clone(),
            source: self.source.clone(),
            group_id: self.group_id,
            collection_url: self.collection_url.clone(),
            group_title: self.group_title.clone(),
            playlist_index: self.playlist_index,
            title: self.title.clone(),
            channel_or_artist: self.channel_or_artist.clone(),
            thumb_url: self.thumb_url.clone(),
            duration_s: self.duration_s,
            estimated_bytes: self.estimated_bytes,
            spec: self.spec.clone(),
            state: self.state,
            progress: self.progress.clone(),
            outputs: self.outputs.clone(),
            error: self.error.clone(),
            attempts: self.attempts,
            priority: self.priority,
            created_at: self.created_at,
            started_at: self.started_at,
            finished_at: self.finished_at,
            log_tail: VecDeque::new(),
            equivalent_cmd: self.equivalent_cmd.clone(),
            retained: self.retained.clone(),
        }
    }

    pub fn push_log(&mut self, line: impl Into<String>) {
        let s = sanitize_log_line(&line.into());
        if s.trim().is_empty() {
            return;
        }
        if self.log_tail.len() >= LOG_RING_CAPACITY {
            self.log_tail.pop_front();
        }
        self.log_tail.push_back(s);
    }

    pub fn format_badge(&self) -> String {
        if let Some(plan) = &self.local {
            return plan.format.to_uppercase();
        }
        self.spec.format_badge()
    }
}

#[derive(Debug, Clone)]
struct StreamSlice {
    downloaded: u64,
    total: Option<u64>,
    frag_idx: Option<u64>,
    frag_cnt: Option<u64>,
    finished: bool,
}

/// Monotonic multi-stream weighted progress state machine.
/// Guarantees `pct` NEVER jumps backward when `yt-dlp` switches from video stream to audio stream,
/// or from download to postprocessing to FFmpeg Workshop!
pub struct ProgressTracker {
    dl_weight: f64,
    pp_weight: f64,
    ws_weight: f64,
    mode: MediaMode,
    streams: HashMap<String, StreamSlice>,
    stream_order: Vec<String>,
    active_stream_key: String,
    highest_pct: f64,
    ema_speed_bps: f64,
    smoothed_eta_s: Option<f64>,
    last_speed_update: Instant,
}

impl ProgressTracker {
    pub fn new(spec: &DownloadSpec) -> Self {
        let has_ws = spec.workshop.has_any_step(spec.mode, spec.audio_format);
        let heavy_ws = spec.workshop.is_heavy();
        let (dl_w, pp_w, ws_w) = if !has_ws {
            (0.93, 0.07, 0.0)
        } else if heavy_ws {
            (0.65, 0.05, 0.30)
        } else {
            (0.85, 0.05, 0.10)
        };

        Self {
            dl_weight: dl_w,
            pp_weight: pp_w,
            ws_weight: ws_w,
            mode: spec.mode,
            streams: HashMap::new(),
            stream_order: Vec::new(),
            active_stream_key: "stream_0".to_string(),
            highest_pct: 0.0,
            ema_speed_bps: 0.0,
            smoothed_eta_s: None,
            last_speed_update: Instant::now(),
        }
    }

    /// Parses one `stdout` line from `yt-dlp` (`BOLADAO_DL {...}`, `BOLADAO_PP {...}`, `BOLADAO_FILE "..."`).
    pub fn ingest_ytdlp_line(
        &mut self,
        line: &str,
        current_progress: &mut Progress,
        discovered_files: &mut Vec<PathBuf>,
    ) -> Option<JobState> {
        if let Some(json_str) = line.strip_prefix("BOLADAO_DL ") {
            let Ok(v) = serde_json::from_str::<serde_json::Value>(json_str) else {
                return None;
            };
            self.apply_dl_json(&v, current_progress);
            return Some(JobState::Downloading);
        }

        if let Some(json_str) = line.strip_prefix("BOLADAO_PP ") {
            let Ok(v) = serde_json::from_str::<serde_json::Value>(json_str) else {
                return None;
            };
            self.apply_pp_json(&v, current_progress);
            return Some(JobState::Postprocessing);
        }

        if let Some(json_str) = line.strip_prefix("BOLADAO_FILE ") {
            if let Ok(path_str) = serde_json::from_str::<String>(json_str) {
                let p = PathBuf::from(path_str);
                if !discovered_files.contains(&p) {
                    discovered_files.push(p);
                }
            }
            return None;
        }

        if line.contains("Waiting for video") || line.contains("[wait]") {
            current_progress.stage = tr!(
                "Aguardando estreia…",
                "Waiting for the premiere…",
                "Esperando el estreno…"
            );
            return Some(JobState::WaitingPremiere);
        }

        None
    }

    fn apply_dl_json(&mut self, v: &serde_json::Value, out: &mut Progress) {
        let status = v
            .get("status")
            .and_then(|s| s.as_str())
            .unwrap_or("downloading");
        let downloaded = v
            .get("downloaded_bytes")
            .and_then(|n| n.as_u64())
            .unwrap_or(0);
        let total = v
            .get("total_bytes")
            .or_else(|| v.get("total_bytes_estimate"))
            .and_then(|n| n.as_u64())
            .filter(|&n| n > 0);
        let is_estimate =
            v.get("total_bytes").and_then(|n| n.as_u64()).is_none() && total.is_some();
        let frag_idx = v.get("fragment_index").and_then(|n| n.as_u64());
        let frag_cnt = v
            .get("fragment_count")
            .and_then(|n| n.as_u64())
            .filter(|&n| n > 0);

        let fname = v
            .get("filename")
            .or_else(|| v.get("tmpfilename"))
            .and_then(|s| s.as_str())
            .map(ToOwned::to_owned);

        // Detect transition to a second stream even if filename wasn't emitted:
        // if previous stream was `finished` (or downloaded dropped drastically), advance stream key!
        let key = if let Some(f) = fname {
            f
        } else {
            let need_next = self
                .streams
                .get(&self.active_stream_key)
                .map(|prev| {
                    prev.finished
                        || (prev.downloaded > 256 * 1024 && downloaded * 3 < prev.downloaded)
                })
                .unwrap_or(false);
            if need_next {
                format!("stream_{}", self.stream_order.len())
            } else {
                self.active_stream_key.clone()
            }
        };
        self.active_stream_key = key.clone();
        if !self.stream_order.contains(&key) {
            self.stream_order.push(key.clone());
        }

        let slice = self.streams.entry(key).or_insert(StreamSlice {
            downloaded: 0,
            total: None,
            frag_idx: None,
            frag_cnt: None,
            finished: false,
        });
        slice.downloaded = slice.downloaded.max(downloaded);
        if let Some(t) = total {
            slice.total = Some(t.max(slice.downloaded));
        }
        slice.frag_idx = frag_idx;
        slice.frag_cnt = frag_cnt;
        if status == "finished" {
            slice.finished = true;
            if slice.total.is_none() && slice.downloaded > 0 {
                slice.total = Some(slice.downloaded);
            }
        }

        // Compute weighted download fraction across streams without ever dropping backward!
        let expected_streams = if self.mode == MediaMode::Video {
            self.stream_order.len().max(2)
        } else {
            self.stream_order.len().max(1)
        };

        let mut sum_dl = 0u64;
        let mut sum_tot = 0u64;
        let mut all_have_totals = self.stream_order.len() >= expected_streams;

        for k in &self.stream_order {
            if let Some(s) = self.streams.get(k) {
                sum_dl += s.downloaded;
                if let Some(t) = s.total {
                    sum_tot += t;
                } else {
                    all_have_totals = false;
                }
            }
        }

        let raw_dl_fraction = if all_have_totals && sum_tot > 0 {
            out.approximate = is_estimate;
            (sum_dl as f64 / sum_tot as f64).clamp(0.0, 1.0)
        } else {
            out.approximate = true;
            // In Video DASH mode, stream 0 (video) accounts for ~84% of download bytes and stream 1 (audio) ~16%
            let weights: &[f64] = if expected_streams >= 2 {
                &[0.84, 0.16]
            } else {
                &[1.0]
            };
            let mut acc = 0.0;
            for (idx, k) in self.stream_order.iter().enumerate() {
                let w = weights.get(idx).copied().unwrap_or(0.05);
                if let Some(s) = self.streams.get(k) {
                    let sf = if s.finished {
                        1.0
                    } else if let Some(t) = s.total.filter(|&t| t > 0) {
                        (s.downloaded as f64 / t as f64).clamp(0.0, 0.99)
                    } else if let (Some(fi), Some(fc)) = (s.frag_idx, s.frag_cnt) {
                        (fi as f64 / fc as f64).clamp(0.0, 0.99)
                    } else {
                        0.15
                    };
                    acc += w * sf;
                }
            }
            acc.clamp(0.0, 1.0)
        };

        let target_pct = (raw_dl_fraction * self.dl_weight).clamp(0.0, self.dl_weight);
        if target_pct > self.highest_pct {
            self.highest_pct = target_pct;
        }
        out.pct = self.highest_pct;
        out.downloaded_bytes = sum_dl;
        out.total_bytes = if sum_tot > 0 { Some(sum_tot) } else { None };

        // Stage label in natural Brazilian Portuguese
        let cur_idx = self
            .stream_order
            .iter()
            .position(|k| k == &self.active_stream_key)
            .unwrap_or(0);
        out.stage = match self.mode {
            MediaMode::Audio => tr!("Baixando áudio", "Downloading audio", "Descargando audio"),
            MediaMode::Video => {
                if cur_idx == 0 {
                    tr!("Baixando vídeo", "Downloading video", "Descargando video")
                } else {
                    tr!("Baixando áudio", "Downloading audio", "Descargando audio")
                }
            }
        };

        // Smoothed speed (EMA ~1s) & ETA with hysteresis
        if let Some(raw_spd) = v.get("speed").and_then(|n| n.as_f64()).filter(|&s| s > 0.0) {
            let dt = self.last_speed_update.elapsed().as_secs_f64().min(2.0);
            self.last_speed_update = Instant::now();
            let alpha = (dt / 1.0).clamp(0.15, 0.65);
            if self.ema_speed_bps < 1.0 {
                self.ema_speed_bps = raw_spd;
            } else {
                self.ema_speed_bps = self.ema_speed_bps * (1.0 - alpha) + raw_spd * alpha;
            }
            out.speed_bps = self.ema_speed_bps as u64;
        }

        if let Some(raw_eta) = v.get("eta").and_then(|n| n.as_f64()).filter(|&e| e >= 0.0) {
            let smoothed = match self.smoothed_eta_s {
                None => raw_eta,
                Some(prev) => {
                    // Hysteresis: damp sudden spikes (>2x jump damped strongly)
                    let clamped_target = if raw_eta > prev * 2.2 + 5.0 {
                        prev * 1.25 + 2.0
                    } else {
                        raw_eta
                    };
                    prev * 0.75 + clamped_target * 0.25
                }
            };
            self.smoothed_eta_s = Some(smoothed);
            out.eta_s = Some(smoothed.round() as u64);
        }
    }

    fn apply_pp_json(&mut self, v: &serde_json::Value, out: &mut Progress) {
        let pp_name = v
            .get("postprocessor")
            .and_then(|s| s.as_str())
            .unwrap_or("");
        let status = v
            .get("status")
            .and_then(|s| s.as_str())
            .unwrap_or("started");

        out.stage = humanize_postprocessor_pt(pp_name);
        out.speed_bps = 0;
        out.eta_s = None;

        let frac = if status == "finished" { 0.9 } else { 0.45 };
        let target = self.dl_weight + self.pp_weight * frac;
        if target > self.highest_pct {
            self.highest_pct = target;
        }
        out.pct = self.highest_pct;
    }

    pub fn apply_workshop_progress(&mut self, stage_pt: &str, ws_frac: f64, out: &mut Progress) {
        out.stage = stage_pt.to_string();
        out.speed_bps = 0;
        out.eta_s = None;
        let target = self.dl_weight + self.pp_weight + self.ws_weight * ws_frac.clamp(0.0, 1.0);
        if target > self.highest_pct {
            self.highest_pct = target;
        }
        out.pct = self.highest_pct.min(0.995);
    }
}

pub fn humanize_postprocessor_pt(pp: &str) -> String {
    let lower = pp.to_ascii_lowercase();
    if lower.contains("merger") || lower.contains("remux") || lower.contains("concat") {
        tr!("Juntando", "Merging", "Uniendo")
    } else if lower.contains("extractaudio") {
        tr!("Extraindo áudio", "Extracting audio", "Extrayendo audio")
    } else if lower.contains("thumbnail") {
        tr!(
            "Colocando a capa",
            "Adding the cover",
            "Añadiendo la portada"
        )
    } else if lower.contains("sponsorblock") {
        tr!(
            "Removendo patrocínio",
            "Removing sponsor segments",
            "Quitando patrocinios"
        )
    } else if lower.contains("splitchapters") {
        tr!(
            "Dividindo capítulos",
            "Splitting chapters",
            "Dividiendo capítulos"
        )
    } else if lower.contains("metadata") || lower.contains("chapters") {
        tr!(
            "Gravando metadados",
            "Writing metadata",
            "Guardando metadatos"
        )
    } else if lower.contains("subtitles") {
        tr!(
            "Processando legendas",
            "Processing subtitles",
            "Procesando subtítulos"
        )
    } else {
        tr!(
            "Finalizando arquivo",
            "Finishing file",
            "Finalizando archivo"
        )
    }
}

pub struct ActiveJobHandle {
    pub job_group: Arc<JobGroup>,
    pub paused_flag: Arc<AtomicBool>,
    pub paused_by_rule: Arc<AtomicBool>,
    pub canceled_flag: Arc<AtomicBool>,
}

/// A "Keep both" job's own folder inside the destination's `.boladao-tmp`, where yt-dlp and the
/// Workshop leave the finished files before they move into place. Short, to spare `MAX_PATH`.
pub fn staging_dir(job_id: Uuid, output_root: &Path, private: bool) -> PathBuf {
    if private {
        return output_root
            .join(TEMP_SUBDIR_NAME)
            .join(job_id.simple().to_string())
            .join("out");
    }
    let id = job_id.simple().to_string();
    output_root.join(TEMP_SUBDIR_NAME).join(&id[..8])
}

/// The Studio's working folder for a local job, named by the job's hyphenated UUID.
pub fn stage_dir(job_id: Uuid, output_root: &Path) -> PathBuf {
    output_root
        .join(TEMP_SUBDIR_NAME)
        .join(job_id.hyphenated().to_string())
}

/// A job's own folder in the destination's `.boladao-tmp`, with its staging, partial files and
/// publication manifest.
pub fn job_temp_dir(job_id: Uuid, output_root: &Path, private: bool) -> PathBuf {
    let dir = staging_dir(job_id, output_root, private);
    match (private, dir.parent()) {
        (true, Some(parent)) => parent.to_owned(),
        _ => dir,
    }
}

async fn acquire_workshop<F: FnMut(&Job)>(
    job: &mut Job,
    handle: &ActiveJobHandle,
    on_update: &mut F,
) -> Option<tokio::sync::SemaphorePermit<'static>> {
    static HEAVY: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);
    if let Ok(permit) = HEAVY.try_acquire() {
        return Some(permit);
    }
    job.progress.stage = tr!(
        "Aguardando a Oficina",
        "Waiting for the Workshop",
        "Esperando al Taller"
    );
    on_update(job);
    let acquire = HEAVY.acquire();
    tokio::pin!(acquire);
    loop {
        if handle.canceled_flag.load(Ordering::SeqCst) || handle.paused_flag.load(Ordering::SeqCst)
        {
            job.state = if handle.canceled_flag.load(Ordering::SeqCst) {
                JobState::Canceled
            } else {
                JobState::Paused
            };
            return None;
        }
        tokio::select! {
            permit=&mut acquire=>return permit.ok(),
            _=tokio::time::sleep(std::time::Duration::from_millis(200))=>{}
        }
    }
}

/// yt-dlp takes its turn like any program: below normal, a busy processor leaves a download at 0%
/// for minutes. Game Mode, which sends the Workshop to idle, still keeps it out of the game's way.
fn download_priority(workshop: ProcessPriority) -> ProcessPriority {
    if workshop == ProcessPriority::Idle {
        ProcessPriority::BelowNormal
    } else {
        ProcessPriority::Normal
    }
}

/// Executes a download or a local edit through final delivery.
#[allow(clippy::too_many_arguments)]
pub async fn execute_job_pipeline<F>(
    mut job: Job,
    bins: Arc<BinManager>,
    mut ctx: ExecContext,
    collision_policy: CollisionPolicy,
    workshop_priority: ProcessPriority,
    handle: Arc<ActiveJobHandle>,
    mut on_update: F,
) -> Job
where
    F: FnMut(&Job),
{
    job.started_at = Some(Utc::now());
    job.error = None;
    job.retained.clear();
    if let Some(plan) = job.local.clone() {
        // The Workshop writes about as much as it reads.
        let estimate = job
            .estimated_bytes
            .or_else(|| Some(plan.parts.iter().map(|p| p.asset.size).sum()));
        let _ = fs::create_dir_all(&job.spec.output_root);
        if let Some(error) = no_room(&job.spec.output_root, estimate) {
            job.state = JobState::Failed;
            job.finished_at = Some(Utc::now());
            job.error = Some(error);
            on_update(&job);
            return job;
        }
        job.state = JobState::Workshop;
        let Some(_permit) = acquire_workshop(&mut job, &handle, &mut on_update).await else {
            return job;
        };
        job.progress.stage = tr!("Oficina", "Workshop", "Taller");
        let caps = bins.capabilities().await;
        if let Some(note) = plan.encoder_choice(&caps).and_then(|choice| choice.note()) {
            job.push_log(note);
        }
        on_update(&job);
        let result = crate::studio::render_job(
            &plan,
            &bins,
            &handle,
            workshop_priority,
            job.id,
            &job.spec.output_root.clone(),
            |pct| {
                job.progress.pct = pct;
                on_update(&job);
            },
        )
        .await;
        match result {
            Ok(output) => {
                if let Ok(m) = fs::metadata(&output) {
                    job.progress.total_bytes = Some(m.len());
                    job.progress.downloaded_bytes = m.len();
                }
                job.outputs = vec![output];
                job.state = JobState::Done;
                job.progress.pct = 1.;
                job.progress.stage = tr!("Concluído", "Done", "Completado");
            }
            Err(_) if handle.canceled_flag.load(Ordering::SeqCst) => job.state = JobState::Canceled,
            Err(_) if handle.paused_flag.load(Ordering::SeqCst) => job.state = JobState::Paused,
            Err(failure) => {
                job.state = JobState::Failed;
                record_failure(&mut job, failure);
            }
        }
        job.finished_at = Some(Utc::now());
        return job;
    }

    // Pre-flight disk space check (`GetDiskFreeSpaceExW`)
    let _ = fs::create_dir_all(&job.spec.output_root);
    let _ = fs::create_dir_all(job.spec.output_root.join(crate::paths::TEMP_SUBDIR_NAME));
    if let Some(error) = no_room(&job.spec.output_root, job.estimated_bytes) {
        job.state = JobState::Failed;
        job.finished_at = Some(Utc::now());
        job.error = Some(error);
        on_update(&job);
        return job;
    }

    let mut tried_impersonate = ctx.impersonate_target.is_some();

    // "Keep both" downloads into a folder of the job's own: an existing file in the destination
    // can't make yt-dlp skip the download, and the Workshop only touches the new one.
    let staging = (collision_policy == CollisionPolicy::KeepBoth)
        .then(|| staging_dir(job.id, &job.spec.output_root, job.private_work));
    if job.private_work {
        let dir = staging_dir(job.id, &job.spec.output_root, true);
        let root = job.spec.output_root.clone();
        let result =
            tokio::task::spawn_blocking(move || crate::paths::publication::resume(&dir, &root))
                .await;
        match result {
            Ok(Ok(None)) => {}
            Ok(Ok(Some(moved))) => {
                job.outputs = moved.into_iter().map(|(_, dest)| dest).collect();
                job.state = JobState::Done;
                job.progress.pct = 1.;
                job.progress.stage = tr!("Concluído", "Done", "Completado");
                job.finished_at = Some(Utc::now());
                return job;
            }
            _ => {
                job.state = JobState::Failed;
                job.finished_at = Some(Utc::now());
                job.error = Some(JobError {
                    code: "publication".into(),
                    message_pt: tr!(
                        "Confira os arquivos no destino antes de tentar de novo.",
                        "Check the destination files before retrying.",
                        "Revisa los archivos de destino antes de reintentar."
                    ),
                    hint_pt: None,
                    action: ErrorAction::Retry,
                    transient: false,
                    suggest_impersonate: false,
                });
                return job;
            }
        }
    }
    ctx.staging_dir = staging.clone();
    if job.private_work {
        ctx.partial_dir = Some(
            job.spec
                .output_root
                .join(TEMP_SUBDIR_NAME)
                .join(job.id.simple().to_string())
                .join("parts"),
        );
    }

    let montage = job
        .spec
        .edits
        .as_ref()
        .is_some_and(|e| !e.join_cuts.is_empty());
    if montage {
        if !job.private_work || staging.is_none() || ctx.partial_dir.is_none() {
            // Only jobs saved by versions without a private job folder get here.
            job.state = JobState::Failed;
            job.finished_at = Some(Utc::now());
            job.error = Some(JobError {
                code: "montage_setup".into(),
                message_pt: tr!(
                    "Esta montagem não pode continuar daqui.",
                    "This montage cannot continue from here.",
                    "Este montaje no puede continuar desde aquí."
                ),
                hint_pt: Some(tr!(
                    "Remova o item da Fila e adicione a montagem de novo.",
                    "Remove the item from the Queue and add the montage again.",
                    "Quita el elemento de la Cola y agrega el montaje de nuevo."
                )),
                action: ErrorAction::None,
                transient: false,
                suggest_impersonate: false,
            });
            on_update(&job);
            return job;
        }
        ctx.staging_dir = ctx.partial_dir.as_ref().map(|dir| dir.join("source"));
    }
    // The same encoder choice the download, the montage and the Workshop make; a video that goes
    // to the CPU says why in the log (W3-m16). Audio encodes no picture, so it does not wait for
    // the GPU test of a first start.
    let caps = if job.spec.mode == MediaMode::Video {
        bins.capabilities().await
    } else {
        crate::bins::FfmpegCapabilities::default()
    };
    if let Some(note) =
        crate::output::download_encoder(&job.spec, &caps).and_then(|choice| choice.note())
    {
        job.push_log(note);
    }
    let discovered_files = loop {
        let mut input_spec = job.spec.clone();
        if montage {
            input_spec.section_start_s = None;
            input_spec.section_end_s = None;
            input_spec.extra_ytdlp_args.clear();
            input_spec.use_download_archive = false;
            if input_spec.mode == MediaMode::Audio {
                input_spec.audio_format = AudioFormat::Original
            }
        }
        let mut args = match build_ytdlp_args(&job.url, &input_spec, &ctx) {
            Ok(a) => a,
            Err(msg) => {
                job.state = JobState::Failed;
                job.finished_at = Some(Utc::now());
                job.error = Some(JobError {
                    code: "invalid_args".to_string(),
                    message_pt: msg,
                    hint_pt: None,
                    action: ErrorAction::None,
                    transient: false,
                    suggest_impersonate: false,
                });
                on_update(&job);
                return job;
            }
        };
        // A precise cut is encoded by the encoder policy, the GPU first, never by yt-dlp's own
        // libx264 (W3-I3). Empty without a cut.
        args.splice(0..0, crate::args::precise_cut_args(&input_spec, &caps));

        match collision_policy {
            CollisionPolicy::Overwrite => args.insert(0, "--force-overwrites".into()),
            CollisionPolicy::Skip => args.insert(0, "--no-overwrites".into()),
            // Its folder starts empty; the final name is settled when the files move out of it.
            CollisionPolicy::KeepBoth => {}
        }

        job.equivalent_cmd = format_equivalent_command(&bins.ytdlp_exe(), &args, true);
        job.state = JobState::Downloading;
        job.progress.stage = if job.spec.mode == MediaMode::Audio {
            tr!("Baixando áudio", "Downloading audio", "Descargando audio")
        } else {
            tr!("Baixando vídeo", "Downloading video", "Descargando video")
        };
        on_update(&job);

        let mut child = match spawn_in_job(
            &handle.job_group,
            &bins.ytdlp_exe(),
            &args,
            download_priority(workshop_priority),
            None,
        ) {
            Ok(c) => c,
            Err(e) => {
                job.state = JobState::Failed;
                job.finished_at = Some(Utc::now());
                job.error = Some(JobError {
                    code: "spawn_failed".to_string(),
                    message_pt: tr!(
                        "Falha ao iniciar o yt-dlp: {e}",
                        "Couldn't start yt-dlp: {e}",
                        "No se pudo iniciar yt-dlp: {e}"
                    ),
                    hint_pt: None,
                    action: ErrorAction::Retry,
                    transient: true,
                    suggest_impersonate: false,
                });
                on_update(&job);
                return job;
            }
        };

        let stdout = child.stdout.take().unwrap();
        let stderr = child.stderr.take().unwrap();

        let mut out_reader = BufReader::new(stdout).lines();
        let mut err_reader = BufReader::new(stderr).lines();

        let mut tracker = ProgressTracker::new(&job.spec);
        let mut files: Vec<PathBuf> = Vec::new();
        let mut stderr_buf = String::new();
        let mut last_emit = Instant::now();

        let mut out_done = false;
        let mut err_done = false;

        while !out_done || !err_done {
            tokio::select! {
                res = out_reader.next_line(), if !out_done => {
                    match res {
                        Ok(Some(line)) => {
                            if let Some(new_state) = tracker.ingest_ytdlp_line(&line, &mut job.progress, &mut files) {
                                job.state = new_state;
                                if last_emit.elapsed().as_millis() >= 100 || new_state == JobState::Postprocessing {
                                    last_emit = Instant::now();
                                    on_update(&job);
                                }
                            } else {
                                job.push_log(line);
                            }
                        }
                        _ => { out_done = true; }
                    }
                }
                res = err_reader.next_line(), if !err_done => {
                    match res {
                        Ok(Some(line)) => {
                            stderr_buf.push_str(&line);
                            stderr_buf.push('\n');
                            job.push_log(line);
                        }
                        _ => { err_done = true; }
                    }
                }
            }
        }

        let exit = child.wait().await;

        if handle.canceled_flag.load(Ordering::SeqCst) {
            discard_staging(Some(&job_temp_dir(
                job.id,
                &job.spec.output_root,
                job.private_work,
            )));
            job.state = JobState::Canceled;
            job.progress.stage = tr!("Cancelado", "Canceled", "Cancelado");
            job.progress.speed_bps = 0;
            job.finished_at = Some(Utc::now());
            on_update(&job);
            return job;
        }

        if handle.paused_flag.load(Ordering::SeqCst) {
            job.state = JobState::Paused;
            job.progress.stage = tr!("Pausado", "Paused", "En pausa");
            job.progress.speed_bps = 0;
            job.progress.eta_s = None;
            on_update(&job);
            return job;
        }

        let ok = exit.map(|s| s.success()).unwrap_or(false);
        if ok {
            break files;
        }

        let mapped = download_error(&mut job, &stderr_buf, &input_spec, &caps);

        // Automatic 1-shot `--impersonate chrome` retry on 403 / Cloudflare anti-bot
        if mapped.suggest_impersonate && !tried_impersonate {
            tried_impersonate = true;
            ctx.impersonate_target = Some("chrome".to_string());
            job.push_log("[boladão] Bloqueio anti-bot detectado (403); tentando novamente com impersonate=chrome...");
            continue;
        }

        job.state = JobState::Failed;
        job.progress.speed_bps = 0;
        job.progress.eta_s = None;
        job.finished_at = Some(Utc::now());
        job.error = Some(mapped);
        on_update(&job);
        return job;
    };

    let mut outputs = discovered_files;
    if montage {
        job.state = JobState::Workshop;
        let Some(_permit) = acquire_workshop(&mut job, &handle, &mut on_update).await else {
            return job;
        };
        job.progress.stage = tr!("Juntando trechos", "Joining clips", "Uniendo fragmentos");
        on_update(&job);
        let result = if let ([source], Some(root), Some(raw)) = (
            outputs.as_slice(),
            staging.as_ref(),
            ctx.staging_dir.as_ref(),
        ) {
            if source.starts_with(raw) {
                let spec = job.spec.clone();
                crate::studio::assemble_job(
                    source,
                    root,
                    &spec,
                    &bins,
                    &handle,
                    workshop_priority,
                    |p| {
                        job.progress.pct = job.progress.pct.max((0.85 + 0.1 * p).min(0.95));
                        on_update(&job)
                    },
                )
                .await
            } else {
                Err(montage_failure(tr!(
                    "Origem inválida",
                    "Invalid source",
                    "Origen no válido"
                )))
            }
        } else {
            Err(montage_failure(tr!(
                "Escolha uma única origem",
                "Select a single source",
                "Selecciona un origen"
            )))
        };
        match result {
            Ok(path) => {
                outputs = vec![path];
                discard_staging(ctx.staging_dir.as_deref());
            }
            Err(failure) => {
                job.state = if handle.canceled_flag.load(Ordering::SeqCst) {
                    JobState::Canceled
                } else if handle.paused_flag.load(Ordering::SeqCst) {
                    JobState::Paused
                } else {
                    JobState::Failed
                };
                job.finished_at = Some(Utc::now());
                if job.state == JobState::Failed {
                    record_failure(&mut job, failure);
                }
                return job;
            }
        }
    }

    // With "Skip", yt-dlp hands back the file that was already there: the Workshop leaves it as is.
    let kept_existing = collision_policy == CollisionPolicy::Skip
        && outputs
            .first()
            .is_some_and(|p| created_before(p, job.created_at.into()));
    if kept_existing {
        job.push_log(tr!(
            "[boladão] O arquivo já existia; a Oficina não mexeu nele.",
            "[boladão] The file already existed; the Workshop left it untouched.",
            "[boladão] El archivo ya existía; el Taller no lo tocó."
        ));
    }

    if let Some(primary) = outputs.first().filter(|_| !montage && !kept_existing) {
        let ffprobe = bins.ffprobe_exe();
        if let Some(failure) =
            reject_broken_clip(&ffprobe, &job.spec, primary, collision_policy).await
        {
            job.state = JobState::Failed;
            job.progress.speed_bps = 0;
            job.progress.eta_s = None;
            job.finished_at = Some(Utc::now());
            record_failure(&mut job, failure);
            on_update(&job);
            return job;
        }
    }

    // Run optional FFmpeg Workshop pipeline if any step is configured
    if !outputs.is_empty()
        && !kept_existing
        && job
            .spec
            .workshop
            .has_any_step(job.spec.mode, job.spec.audio_format)
    {
        job.state = JobState::Workshop;
        let Some(_permit) = acquire_workshop(&mut job, &handle, &mut on_update).await else {
            return job;
        };
        let primary = outputs[0].clone();
        let mut tracker = ProgressTracker::new(&job.spec);
        let stage = tr!(
            "Processando na Oficina…",
            "Processing in the Workshop…",
            "Procesando en el Taller…"
        );
        tracker.apply_workshop_progress(&stage, 0.02, &mut job.progress);
        on_update(&job);

        let mut last_ws_emit = Instant::now();
        let spec_clone = job.spec.clone();
        // The GIF, the frame and the converted file follow the same collision rule as the download.
        let ws_res = run_workshop_pipeline_kept(
            &handle.job_group,
            &bins,
            primary,
            &spec_clone,
            workshop_priority,
            collision_policy,
            |stage_pt, frac| {
                tracker.apply_workshop_progress(stage_pt, frac, &mut job.progress);
                if last_ws_emit.elapsed().as_millis() >= 100 {
                    last_ws_emit = Instant::now();
                    on_update(&job);
                }
            },
        )
        .await;

        if handle.canceled_flag.load(Ordering::SeqCst) {
            discard_staging(Some(&job_temp_dir(
                job.id,
                &job.spec.output_root,
                job.private_work,
            )));
            job.state = JobState::Canceled;
            job.progress.stage = tr!("Cancelado", "Canceled", "Cancelado");
            job.finished_at = Some(Utc::now());
            on_update(&job);
            return job;
        }
        if handle.paused_flag.load(Ordering::SeqCst) {
            job.state = JobState::Paused;
            job.progress.stage = tr!("Pausado", "Paused", "En pausa");
            on_update(&job);
            return job;
        }

        match ws_res {
            Ok(ws_outputs) => {
                // Keep split-chapter extra outputs if any, plus workshop outputs
                let mut merged = ws_outputs;
                for prev in outputs.into_iter().skip(1) {
                    if prev.exists() && !merged.contains(&prev) {
                        merged.push(prev);
                    }
                }
                outputs = merged;
            }
            Err(failure) => {
                let crate::workshop::WorkshopFailure {
                    message: err_msg,
                    current,
                    failure: classified,
                } = failure;
                job.push_log(&err_msg);
                let error = workshop_error(&mut job, &err_msg, classified);
                // A failed conversion must not publish unverified originals or scratch files.
                // Keep the job directory available for retry, and the downloaded files for
                // the owner to keep as they are or discard.
                if let Some(dir) = staging
                    .as_deref()
                    .filter(|_| job.private_work && job.delivery.is_none())
                {
                    job.retained = kept_after_failure(dir, &current);
                }
                job.state = JobState::Failed;
                job.finished_at = Some(Utc::now());
                job.error = Some(error);
                on_update(&job);
                return job;
            }
        }
    }

    if !kept_existing {
        if let (Some(edits), Some(primary)) = (
            job.spec.edits.as_ref().filter(|v| v.active()),
            outputs.first(),
        ) {
            if let Err(message_pt) =
                crate::studio::apply_tags(edits, primary, &bins, &handle, workshop_priority).await
            {
                job.state = if handle.canceled_flag.load(Ordering::SeqCst) {
                    JobState::Canceled
                } else if handle.paused_flag.load(Ordering::SeqCst) {
                    JobState::Paused
                } else {
                    JobState::Failed
                };
                job.finished_at = Some(Utc::now());
                job.error = Some(JobError {
                    code: "metadata".into(),
                    message_pt,
                    hint_pt: None,
                    action: ErrorAction::ChangeFormat,
                    transient: false,
                    suggest_impersonate: false,
                });
                return job;
            }
        }
    }
    let ws = &job.spec.workshop;
    let limit = ws
        .target_bytes
        .or_else(|| ws.target_size_mb.map(|n| (f64::from(n) * 1048576.) as u64));
    if outputs.first().is_none_or(|p| {
        !fs::symlink_metadata(p)
            .is_ok_and(|m| m.is_file() && m.len() > 0 && limit.is_none_or(|n| m.len() <= n))
    }) {
        job.state = JobState::Failed;
        job.finished_at = Some(Utc::now());
        job.error = Some(JobError {
            code: "invalid_output".into(),
            message_pt: tr!(
                "Saída ausente, vazia ou acima do limite final.",
                "Missing, empty or oversized output.",
                "Salida ausente, vacía o por encima del límite."
            ),
            hint_pt: None,
            action: ErrorAction::ChangeFormat,
            transient: false,
            suggest_impersonate: false,
        });
        return job;
    }
    if handle.canceled_flag.load(Ordering::SeqCst) {
        job.state = JobState::Canceled;
        job.finished_at = Some(Utc::now());
        return job;
    }
    // "Keep both": the finished files leave the job's folder, numbered if a name is taken.
    if let Some(dir) = &staging {
        let stage = dir.clone();
        let root = job.spec.output_root.clone();
        let stem = file_stem_of(outputs.first());
        let primary = outputs.first().cloned().unwrap_or_default();
        let private = job.private_work;
        let result = tokio::task::spawn_blocking(move || {
            if private {
                crate::paths::publication::publish(&stage, &root, &primary)
            } else {
                deliver_keeping_both(&stage, &root, &stem)
            }
        })
        .await
        .unwrap_or_else(|_| Err(std::io::ErrorKind::Interrupted.into()));
        match result {
            Ok(moved) => {
                outputs = outputs
                    .iter()
                    .filter_map(|out| {
                        moved
                            .iter()
                            .find(|(from, _)| crate::paths::same_path(from, out))
                            .map(|(_, to)| to.clone())
                    })
                    .collect();
                // yt-dlp prints the main file only. Include sidecars produced inside
                // this job's private staging area without scanning a user's folder.
                for (_, path) in moved {
                    if !outputs.contains(&path) {
                        outputs.push(path);
                    }
                }
            }
            Err(e) => {
                let root = job.spec.output_root.display().to_string();
                job.state = JobState::Failed;
                job.progress.speed_bps = 0;
                job.finished_at = Some(Utc::now());
                job.error = Some(JobError {
                    code: "move_failed".to_string(),
                    message_pt: tr!(
                        "Não foi possível mover o download para {root}: {e}",
                        "Couldn't move the download to {root}: {e}",
                        "No se pudo mover la descarga a {root}: {e}"
                    ),
                    hint_pt: Some(tr!(
                        "Confira se a pasta de destino aceita gravação e tente de novo.",
                        "Check that the destination folder can be written to and try again.",
                        "Comprueba que se pueda escribir en la carpeta de destino e inténtalo de nuevo."
                    )),
                    action: ErrorAction::Retry,
                    transient: false,
                    suggest_impersonate: false,
                });
                on_update(&job);
                return job;
            }
        }
    }

    if let Some(dir) = ctx.partial_dir.as_deref() {
        let _ = fs::remove_dir(dir);
        if let Some(parent) = dir.parent() {
            let _ = fs::remove_dir(parent);
        }
    }
    job.outputs = outputs;
    job.state = JobState::Done;
    job.progress.stage = tr!("Concluído", "Done", "Completado");
    job.progress.pct = 1.0;
    job.progress.speed_bps = 0;
    job.progress.eta_s = Some(0);
    job.finished_at = Some(Utc::now());
    on_update(&job);
    job
}

/// The error for a destination without room for `estimate` bytes plus 5% for the temporary
/// files of muxing and conversion.
fn no_room(root: &Path, estimate: Option<u64>) -> Option<JobError> {
    let (est, free) = (estimate?, free_disk_bytes(root)?);
    let needed = (est as f64 * 1.05) as u64;
    if needed <= free {
        return None;
    }
    let drive = extract_drive_label(root);
    let need = format_bytes_pt(needed);
    let have = format_bytes_pt(free);
    Some(JobError {
        code: "disk_full_preflight".to_string(),
        message_pt: tr!(
            "Não cabe: precisa de ~{need} e tem {have} livres em {drive}.",
            "Not enough space: needs ~{need} and {drive} has {have} free.",
            "No cabe: necesita ~{need} y hay {have} libres en {drive}."
        ),
        hint_pt: Some(tr!(
            "Troque a pasta de destino ou libere espaço no disco.",
            "Change the destination folder or free up disk space.",
            "Cambia la carpeta de destino o libera espacio en el disco."
        )),
        action: ErrorAction::ChangeDestination,
        transient: false,
        suggest_impersonate: false,
    })
}

/// Masks only the private part of a log line (folders, links, credentials); a line that would
/// still carry one after that is hidden whole.
pub(crate) fn sanitize_log_line(line: &str) -> String {
    use regex::Regex;
    use std::sync::LazyLock;
    fn rule(pattern: &str) -> Regex {
        Regex::new(pattern).unwrap_or_else(|_| Regex::new("$^").unwrap_or_else(|_| unreachable!()))
    }
    static FLAGS: LazyLock<Regex> = LazyLock::new(|| {
        rule(
            r#"(?i)(--(?:proxy|cookies|username|password|video-password|add-headers?|ap-username|ap-password))(\s+|=)("[^"]*"|\S+)"#,
        )
    });
    static LINKS: LazyLock<Regex> =
        LazyLock::new(|| rule(r#"(?i)\b[a-z][a-z0-9+.\-]*://[^\s"'<>]+"#));
    static BEARER: LazyLock<Regex> = LazyLock::new(|| rule(r"(?i)\bbearer\s+\S+"));
    static SECRETS: LazyLock<Regex> = LazyLock::new(|| {
        rule(
            r"(?i)\b(authorization|set-cookie|cookie|passwd|password|access_token|token|signature|sig|api[_-]?key|sessionid|pin)(\s*[:=]\s*)\S+",
        )
    });
    static FOLDERS: LazyLock<[Regex; 5]> = LazyLock::new(|| {
        [
            rule(r#"(?i)\b[a-z]:[\\/][^"'<>|\r\n]*"#),
            rule(r#"\\\\[^"'<>|\r\n]*"#),
            rule(r#"/(?:Users|home|tmp|private|var|mnt|Volumes|media|run/user)/[^"'<>|\r\n]*"#),
            rule(r"\S*\\\S*"),
            // Any other absolute path (a disk mounted at /dados), told from "audio/webm" and
            // "2 MiB/s" by where it starts and by its second slash.
            rule(r#"(?:^|\B)/[^/\s"'<>|]+/[^"'<>|\r\n]*"#),
        ]
    });
    let hidden = tr!("[oculto]", "[hidden]", "[oculto]");
    let folder = tr!("[pasta]", "[folder]", "[carpeta]");
    let mut s = FLAGS.replace_all(line, format!("$1 {hidden}")).into_owned();
    s = LINKS.replace_all(&s, "[link]").into_owned();
    s = BEARER.replace_all(&s, hidden.as_str()).into_owned();
    s = SECRETS
        .replace_all(&s, format!("${{1}}${{2}}{hidden}"))
        .into_owned();
    for re in FOLDERS.iter() {
        s = re.replace_all(&s, folder.as_str()).into_owned();
    }
    let lower = s.to_ascii_lowercase();
    // `-v` prints the arguments of each config ("Command-line config: ['-pX', …]"): a list
    // that can carry a password in any form, so the whole line goes.
    let config_dump =
        lower.starts_with("[debug]") && lower.contains(" config") && lower.contains(": [");
    let leftover = [
        "://",
        "\\",
        ":/",
        "token=",
        "signature=",
        "sessionid=",
        "api_key=",
        "api-key=",
        "pin=",
        "/users/",
        "/home/",
        "/tmp/",
        "/private/",
        "/var/",
        "/mnt/",
    ];
    if config_dump || leftover.iter().any(|m| lower.contains(m)) {
        return tr!(
            "[dados privados omitidos]",
            "[private data omitted]",
            "[datos privados omitidos]"
        );
    }
    s.chars().take(2000).collect()
}

/// What a failed Workshop step leaves for the owner to keep: the files in the job's
/// private folder that exist and are not intermediates.
/// The files the Workshop named (`current`) lead, in its order; the rest follow, media before
/// side files and larger first.
pub(crate) fn kept_after_failure(staging: &Path, current: &[PathBuf]) -> Vec<PathBuf> {
    let mut files: Vec<(Option<usize>, bool, u64, PathBuf)> = crate::paths::walk_files(staging)
        .into_iter()
        .filter(|f| !crate::workshop::is_intermediate(f))
        .map(|f| {
            let named = current.iter().position(|c| crate::paths::same_path(c, &f));
            let size = fs::metadata(&f).map_or(0, |m| m.len());
            (named, crate::mobile::is_media(&f), size, f)
        })
        .collect();
    files.sort_by(|a, b| match (a.0, b.0) {
        (Some(x), Some(y)) => x.cmp(&y),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => b.1.cmp(&a.1).then(b.2.cmp(&a.2)),
    });
    files.into_iter().map(|(_, _, _, f)| f).collect()
}

/// The error of a failed Workshop step: the classified one of a video encode when the Workshop
/// has it (W3-m15: `gpu_encoder_failed`, `disk_full`…), with its log; else read from the text.
fn workshop_error(
    job: &mut Job,
    message: &str,
    classified: Option<crate::studio::StudioFailure>,
) -> JobError {
    if let Some(failure) = classified {
        for line in failure.log {
            job.push_log(line);
        }
        return failure.error;
    }
    let drive = extract_drive_label(&job.spec.output_root);
    map_stderr_to_job_error(message, &job.source.platform_id, &drive)
}

/// A clip yt-dlp finished can still be broken: a site that cannot seek leaves an MP4 without a
/// duration, with exit 0 (yt-dlp 2026.12.12). Such a file fails instead of being published.
async fn broken_clip(
    ffprobe: &Path,
    spec: &DownloadSpec,
    file: &Path,
) -> Option<crate::studio::StudioFailure> {
    let clip = spec.section_start_s.is_some() || spec.section_end_s.is_some();
    if !clip || !file.is_file() {
        return None;
    }
    let mut args: Vec<std::ffi::OsString> = [
        "-v",
        "error",
        "-show_entries",
        "format=duration",
        "-of",
        "default=noprint_wrappers=1:nokey=1",
    ]
    .map(Into::into)
    .into();
    args.push(file.as_os_str().to_owned());
    // An ffprobe that does not run proves nothing about the file.
    let (code, stdout, stderr) =
        crate::winproc::run_hidden_output(ffprobe, &args, ProcessPriority::Normal)
            .await
            .ok()?;
    let broken = if code == 0 {
        !stdout.trim().parse::<f64>().is_ok_and(|s| s > 0.)
    } else {
        // Only data ffprobe reads as invalid; access denied, a file in use or a passing lock
        // proves nothing (W3d-I1).
        let lower = stderr.to_ascii_lowercase();
        INVALID_MEDIA.iter().any(|sign| lower.contains(sign))
    };
    broken.then(|| crate::args::unseekable_cut(""))
}

/// What ffprobe says of a file that is not valid media.
const INVALID_MEDIA: &[&str] = &[
    "moov atom not found",
    "invalid data found when processing input",
];

/// How long the check of a clip may take; past it, nothing is rejected (W3d-m2).
const CLIP_CHECK_LIMIT: std::time::Duration = std::time::Duration::from_secs(30);

/// The failure of a broken clip. Only "Replace" (`--force-overwrites`) makes the file certainly
/// this attempt's, so only then is it deleted; with "Skip" it may be another job's or the
/// owner's, and "Keep both" leaves it in the job's folder, which goes with the job (W3d-I1).
async fn reject_broken_clip(
    ffprobe: &Path,
    spec: &DownloadSpec,
    file: &Path,
    policy: CollisionPolicy,
) -> Option<crate::studio::StudioFailure> {
    let failure = tokio::time::timeout(CLIP_CHECK_LIMIT, broken_clip(ffprobe, spec, file))
        .await
        .ok()
        .flatten()?;
    if policy == CollisionPolicy::Overwrite {
        let _ = fs::remove_file(file);
    }
    Some(failure)
}

/// The error of a failed download: a clip on a site that cannot seek is `format_unavailable`
/// with the way out; `gpu_encoder_failed` when its precise cut ran on the GPU and yt-dlp's
/// FFmpeg names the encoder (so "Try on the CPU" is offered); else read from the log.
fn download_error(
    job: &mut Job,
    stderr: &str,
    spec: &DownloadSpec,
    caps: &crate::bins::FfmpegCapabilities,
) -> JobError {
    let classified = crate::args::download_failure(stderr, spec, caps);
    workshop_error(job, stderr, classified)
}

/// A Workshop failure keeps its classified error and FFmpeg's last lines in the job's log.
fn record_failure(job: &mut Job, failure: crate::studio::StudioFailure) {
    for line in failure.log {
        job.push_log(line);
    }
    job.error = Some(failure.error);
}

/// A montage that cannot start, in the same shape as the Workshop's own failures.
fn montage_failure(message_pt: String) -> crate::studio::StudioFailure {
    let mut failure = crate::studio::StudioFailure::from(message_pt);
    failure.error.code = "montage".into();
    failure
}

/// A canceled job's own folder goes away with everything in it.
fn discard_staging(staging: Option<&Path>) {
    if let Some(dir) = staging {
        let _ = fs::remove_dir_all(dir);
    }
}

fn file_stem_of(path: Option<&PathBuf>) -> String {
    path.and_then(|p| p.file_stem())
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

pub fn format_bytes_pt(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        let gb = format!("{:.1} GB", b / GB);
        // English writes decimals with a point; Portuguese and Spanish with a comma.
        if crate::i18n::current() == crate::i18n::Lang::En {
            gb
        } else {
            gb.replace('.', ",")
        }
    } else if b >= MB {
        format!("{:.0} MB", b / MB)
    } else {
        format!("{:.0} KB", (b / KB).max(1.0))
    }
}

/// A download job saved to `root`, for tests.
#[cfg(test)]
pub(crate) fn test_job(root: &Path, state: JobState) -> Job {
    let mut spec = DownloadSpec::default();
    spec.output_root = root.to_owned();
    let id = Uuid::new_v4();
    Job {
        private_work: true,
        local: None,
        not_before: None,
        outside_once: false,
        delivery: None,
        remote_origin: None,
        sequence: 0,
        id,
        url: format!(
            "https://www.youtube.com/watch?v={}",
            &id.simple().to_string()[..11]
        ),
        dedup_key: format!("youtube:{id}"),
        source: SourceMeta {
            platform_id: "youtube".into(),
            platform_name: "YouTube".into(),
            extractor_key: "Youtube".into(),
            kind: SourceKind::Video,
            brand_color: "#ff0000".into(),
            icon_slug: "youtube".into(),
        },
        group_id: None,
        collection_url: None,
        group_title: None,
        playlist_index: None,
        title: "Teste".into(),
        channel_or_artist: "Canal".into(),
        thumb_url: None,
        duration_s: None,
        estimated_bytes: None,
        spec,
        state,
        progress: Progress::default(),
        outputs: Vec::new(),
        error: None,
        attempts: 0,
        priority: 0,
        created_at: Utc::now(),
        started_at: None,
        finished_at: None,
        log_tail: VecDeque::new(),
        equivalent_cmd: String::new(),
        retained: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_download_only_steps_aside_in_game_mode() {
        assert_eq!(
            download_priority(ProcessPriority::BelowNormal),
            ProcessPriority::Normal
        );
        assert_eq!(
            download_priority(ProcessPriority::Idle),
            ProcessPriority::BelowNormal
        );
    }

    #[test]
    fn the_log_hides_only_the_private_part_of_a_line() {
        let mut job = test_job(Path::new("videos"), JobState::Downloading);
        for line in [
            r"[download] Destination: C:\Users\leo\Músicas\Faixa secreta.mp3",
            "ERROR: unable to download https://cdn.example.com/v.mp4?token=abc123&sig=9",
            "[debug] Authorization: Bearer eyJhbGciOi.secret",
            "[debug] --proxy http://b_123:senha@127.0.0.1:5000 --newline",
            "[youtube] dQw4w9WgXcQ: Downloading webpage",
            "[Merger] Merging formats into /dados/filmes/Ana.mp4",
            "[download] audio/webm at 2 MiB/s",
        ] {
            job.push_log(line);
        }
        let log: Vec<&str> = job.log_tail.iter().map(String::as_str).collect();
        assert!(log[0].starts_with("[download] Destination: "), "{}", log[0]);
        assert!(
            log[1].starts_with("ERROR: unable to download "),
            "{}",
            log[1]
        );
        assert!(log[2].starts_with("[debug] Authorization"), "{}", log[2]);
        assert!(log[3].starts_with("[debug] --proxy ") && log[3].ends_with("--newline"));
        assert_eq!(log[4], "[youtube] dQw4w9WgXcQ: Downloading webpage");
        // Any absolute path, not only the usual folders; a type and a rate are not paths.
        assert!(
            log[5].starts_with("[Merger] Merging formats into "),
            "{}",
            log[5]
        );
        assert_eq!(log[6], "[download] audio/webm at 2 MiB/s");
        let all = log.join("\n").to_lowercase();
        for secret in [
            "leo",
            "secreta",
            "token=abc",
            "eyjhbg",
            "senha",
            "cdn.example",
            "dados",
            "filmes",
        ] {
            assert!(!all.contains(secret), "{secret} leaked: {all}");
        }
    }

    #[tokio::test]
    async fn a_local_job_checks_free_space_before_the_workshop() {
        let dir = tempfile::tempdir().unwrap();
        let mut job = test_job(&dir.path().join("Videos"), JobState::Queued);
        job.local = Some(crate::studio::Plan::default());
        job.estimated_bytes = Some(u64::MAX / 4);
        let handle = Arc::new(ActiveJobHandle {
            job_group: Arc::new(JobGroup::new().unwrap()),
            paused_flag: Default::default(),
            paused_by_rule: Default::default(),
            canceled_flag: Default::default(),
        });
        let ctx = ExecContext {
            ffmpeg_dir: dir.path().join("bin"),
            deno_exe: dir.path().join("bin").join("deno"),
            proxy_url: None,
            fallback_limit_bps: None,
            cookies: crate::args::CookieSource::None,
            archive_file: None,
            apply_anti_429_sleep: false,
            impersonate_target: None,
            playlist_index_override: None,
            staging_dir: None,
            partial_dir: None,
        };
        let done = execute_job_pipeline(
            job,
            BinManager::with_root(dir.path().join("bin")),
            ctx,
            CollisionPolicy::KeepBoth,
            ProcessPriority::Idle,
            handle,
            |_| {},
        )
        .await;
        assert_eq!(done.state, JobState::Failed);
        assert_eq!(
            done.error.map(|e| e.code).as_deref(),
            Some("disk_full_preflight")
        );
    }

    #[test]
    fn a_partial_failure_keeps_what_exists_converted_first() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("out");
        fs::create_dir_all(&out).unwrap();
        // m4a → mp3 worked, then the transcription failed: the original is gone.
        fs::write(out.join("Faixa.mp3"), vec![0u8; 3000]).unwrap();
        fs::write(out.join("Faixa.pt.srt"), vec![0u8; 50]).unwrap();
        fs::write(out.join("Faixa.ws_tmp.wav"), vec![0u8; 9000]).unwrap();
        let originals = [out.join("Faixa.m4a")];
        assert_eq!(
            kept_after_failure(&out, &originals),
            [out.join("Faixa.mp3"), out.join("Faixa.pt.srt")]
        );
        // The Workshop names what the job has now (`WorkshopFailure::current`): it leads.
        fs::write(out.join("Faixa.m4a"), vec![0u8; 4000]).unwrap();
        assert_eq!(
            kept_after_failure(&out, &[out.join("Faixa.mp3")]),
            [
                out.join("Faixa.mp3"),
                out.join("Faixa.m4a"),
                out.join("Faixa.pt.srt")
            ]
        );
    }

    #[test]
    fn yt_dlp_config_dumps_never_reach_the_log() {
        let mut job = test_job(Path::new("videos"), JobState::Downloading);
        job.push_log("[debug] Command-line config: ['-pX', '--twofactor', '123456', '-v']");
        job.push_log("[debug] User config \"C:\\x\\yt-dlp.conf\": ['--username', 'eu']");
        let all = job.log_tail.iter().cloned().collect::<Vec<_>>().join("\n");
        for secret in ["-pX", "123456", "eu'", "twofactor"] {
            assert!(!all.contains(secret), "{secret}: {all}");
        }
    }

    #[test]
    fn the_interface_copy_is_the_job_without_its_log() {
        let dir = tempfile::tempdir().unwrap();
        let mut job = test_job(dir.path(), JobState::Done);
        job.push_log("[download] 100% of 3.00MiB");
        let copy = job.without_log();
        assert!(copy.log_tail.is_empty());
        let mut expected = serde_json::to_value(&job).unwrap();
        expected["log_tail"] = serde_json::json!([]);
        assert_eq!(serde_json::to_value(&copy).unwrap(), expected);
    }

    #[test]
    fn a_classified_encode_failure_wins_over_the_text() {
        let mut job = test_job(Path::new("videos"), JobState::Workshop);
        let gpu = crate::studio::StudioFailure {
            error: JobError {
                code: "gpu_encoder_failed".into(),
                message_pt: "O encoder de vídeo da GPU falhou neste arquivo.".into(),
                hint_pt: None,
                action: ErrorAction::Retry,
                transient: false,
                suggest_impersonate: false,
            },
            log: vec!["[h264_nvenc] InitializeEncoder failed".into()],
        };
        let error = workshop_error(&mut job, "Conversion failed!", Some(gpu));
        assert_eq!(error.code, "gpu_encoder_failed");
        assert!(job.log_tail.iter().any(|l| l.contains("InitializeEncoder")));
        // Without one, the text decides as before.
        let mut other = test_job(Path::new("videos"), JobState::Workshop);
        assert_eq!(
            workshop_error(&mut other, "ERROR: Requested format is not available", None).code,
            map_stderr_to_job_error("ERROR: Requested format is not available", "youtube", "C:")
                .code
        );
    }

    /// A clip without a duration is broken; one with a duration, a download without a clip, or
    /// no ffprobe to ask, goes on. Audio only, so no picture is encoded on the CPU.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_clip_without_a_duration_is_not_published() {
        let dir = tempfile::tempdir().unwrap();
        let good = dir.path().join("clip.m4a");
        let Some(ffprobe) = vendor_tone(&good) else {
            return;
        };
        // Cut in half, the MP4 loses its index at the end, as a broken clip does.
        let broken = dir.path().join("clip.mp4");
        let bytes = fs::read(&good).unwrap();
        fs::write(&broken, &bytes[..bytes.len() / 2]).unwrap();
        let clip = DownloadSpec {
            section_start_s: Some(1.),
            ..Default::default()
        };
        let code = broken_clip(&ffprobe, &clip, &broken)
            .await
            .map(|f| f.error.code);
        assert_eq!(code.as_deref(), Some("format_unavailable"));
        assert!(broken_clip(&ffprobe, &clip, &good).await.is_none());
        let whole = DownloadSpec::default();
        assert!(broken_clip(&ffprobe, &whole, &broken).await.is_none());
        let missing = dir.path().join("sem-ffprobe.exe");
        assert!(broken_clip(&missing, &clip, &broken).await.is_none());
    }

    /// The real ffprobe, and one second of tone written to `file` (audio only).
    fn vendor_tone(file: &Path) -> Option<PathBuf> {
        let bins = crate::studio::vendor_bins()?;
        let made = std::process::Command::new(bins.ffmpeg_exe())
            .args([
                "-v", "error", "-y", "-f", "lavfi", "-i", "sine=d=1", "-c:a", "aac",
            ])
            .arg(file)
            .status()
            .unwrap();
        assert!(made.success());
        Some(bins.ffprobe_exe())
    }

    /// W3d-I1: only "Replace" (`--force-overwrites`) makes the file certainly this attempt's.
    /// With "Skip" it may be another job's or the owner's, so a broken one only fails the job.
    #[tokio::test(flavor = "multi_thread")]
    async fn only_a_replaced_broken_clip_is_deleted() {
        let dir = tempfile::tempdir().unwrap();
        let good = dir.path().join("tone.m4a");
        let Some(ffprobe) = vendor_tone(&good) else {
            return;
        };
        let bytes = fs::read(&good).unwrap();
        let clip = DownloadSpec {
            section_start_s: Some(1.),
            ..Default::default()
        };
        for policy in [CollisionPolicy::Skip, CollisionPolicy::KeepBoth] {
            let broken = dir.path().join(format!("{policy:?}.mp4"));
            fs::write(&broken, &bytes[..bytes.len() / 2]).unwrap();
            let failure = reject_broken_clip(&ffprobe, &clip, &broken, policy).await;
            assert!(failure.is_some(), "{policy:?}");
            assert!(broken.is_file(), "{policy:?} left the file alone");
        }
        // An ffprobe that fails proves nothing: nothing is rejected, nothing is touched.
        let skipped = dir.path().join("Skip.mp4");
        let missing = dir.path().join("sem-ffprobe.exe");
        let none = reject_broken_clip(&missing, &clip, &skipped, CollisionPolicy::Skip).await;
        assert!(none.is_none() && skipped.is_file());
        let replaced = dir.path().join("Overwrite.mp4");
        fs::write(&replaced, &bytes[..bytes.len() / 2]).unwrap();
        let failure =
            reject_broken_clip(&ffprobe, &clip, &replaced, CollisionPolicy::Overwrite).await;
        assert!(failure.is_some() && !replaced.exists());
        // A good file stays where it is, whatever the policy.
        let kept = reject_broken_clip(&ffprobe, &clip, &good, CollisionPolicy::Overwrite).await;
        assert!(kept.is_none() && good.is_file());
    }

    /// A file ffprobe cannot open (in use by another program, no permission) is not proof of a
    /// broken clip: it is neither rejected nor deleted.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_clip_ffprobe_cannot_open_is_not_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let good = dir.path().join("tone.m4a");
        let Some(ffprobe) = vendor_tone(&good) else {
            return;
        };
        let clip = DownloadSpec {
            section_start_s: Some(1.),
            ..Default::default()
        };
        #[cfg(windows)]
        let lock = {
            use std::os::windows::fs::OpenOptionsExt;
            fs::OpenOptions::new()
                .read(true)
                .share_mode(0)
                .open(&good)
                .unwrap()
        };
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&good, fs::Permissions::from_mode(0)).unwrap();
        }
        assert!(broken_clip(&ffprobe, &clip, &good).await.is_none());
        let none = reject_broken_clip(&ffprobe, &clip, &good, CollisionPolicy::Overwrite).await;
        #[cfg(windows)]
        drop(lock);
        assert!(none.is_none() && good.is_file());
    }

    #[test]
    fn a_gpu_cut_failure_in_the_download_offers_the_cpu() {
        let nv = crate::bins::FfmpegCapabilities {
            hw_encoders: vec!["h264_nvenc".into()],
            gpu_checked: true,
            ..Default::default()
        };
        let video = DownloadSpec {
            mode: MediaMode::Video,
            video_profile: crate::spec::VideoProfile::Compatible,
            section_start_s: Some(10.),
            section_end_s: Some(20.),
            force_keyframes_at_cuts: true,
            ..Default::default()
        };
        let nvenc = "[h264_nvenc @ 0] OpenEncodeSessionEx failed: out of memory (10)\nERROR: ffmpeg exited with code 1";
        let mut job = test_job(Path::new("videos"), JobState::Downloading);
        assert_eq!(
            download_error(&mut job, nvenc, &video, &nv).code,
            "gpu_encoder_failed"
        );
        // A blocked site keeps the usual reading, the impersonate retry included.
        let blocked = "ERROR: [generic] Unable to download webpage: HTTP Error 403: Forbidden";
        let mut other = test_job(Path::new("videos"), JobState::Downloading);
        let read = map_stderr_to_job_error(blocked, "generic", "C:");
        let error = download_error(&mut other, blocked, &video, &nv);
        assert_eq!(
            (error.code, error.suggest_impersonate),
            (read.code, read.suggest_impersonate)
        );
        // W3d-m1: an audio clip on a site that cannot seek has its way out too.
        let audio = DownloadSpec {
            mode: MediaMode::Audio,
            section_start_s: Some(10.),
            section_end_s: Some(20.),
            ..Default::default()
        };
        let unseekable = "[in#0 @ 0] Error during demuxing: I/O error\nERROR: ffmpeg exited with code 3199971767";
        let mut clip = test_job(Path::new("videos"), JobState::Downloading);
        assert_eq!(
            download_error(&mut clip, unseekable, &audio, &nv).code,
            "format_unavailable"
        );
    }

    #[test]
    fn a_workshop_failure_keeps_its_reason_and_the_log_tail() {
        let mut job = test_job(Path::new("videos"), JobState::Workshop);
        let failure = crate::studio::StudioFailure {
            error: JobError {
                code: "ffmpeg_encoder".into(),
                message_pt: "O codificador não abriu.".into(),
                hint_pt: None,
                action: ErrorAction::ChangeFormat,
                transient: false,
                suggest_impersonate: false,
            },
            log: vec![
                "Error while opening encoder for output stream #0:0".into(),
                "Conversion failed!".into(),
            ],
        };
        record_failure(&mut job, failure);
        assert_eq!(job.error.map(|e| e.code).as_deref(), Some("ffmpeg_encoder"));
        assert_eq!(
            job.log_tail.iter().map(String::as_str).collect::<Vec<_>>(),
            [
                "Error while opening encoder for output stream #0:0",
                "Conversion failed!"
            ]
        );
    }

    #[tokio::test]
    async fn a_montage_without_its_private_folder_fails_with_a_reason() {
        let dir = tempfile::tempdir().unwrap();
        // Saved by a version without private job folders.
        let mut job = test_job(&dir.path().join("Videos"), JobState::Queued);
        job.private_work = false;
        job.spec.edits = Some(crate::studio::Edits {
            join_cuts: vec![[0.0, 5.0], [10.0, 15.0]],
            ..Default::default()
        });
        let handle = Arc::new(ActiveJobHandle {
            job_group: Arc::new(JobGroup::new().unwrap()),
            paused_flag: Default::default(),
            paused_by_rule: Default::default(),
            canceled_flag: Default::default(),
        });
        let ctx = ExecContext {
            ffmpeg_dir: dir.path().join("bin"),
            deno_exe: dir.path().join("bin").join("deno"),
            proxy_url: None,
            fallback_limit_bps: None,
            cookies: crate::args::CookieSource::None,
            archive_file: None,
            apply_anti_429_sleep: false,
            impersonate_target: None,
            playlist_index_override: None,
            staging_dir: None,
            partial_dir: None,
        };
        let done = execute_job_pipeline(
            job,
            BinManager::with_root(dir.path().join("bin")),
            ctx,
            CollisionPolicy::KeepBoth,
            ProcessPriority::Idle,
            handle,
            |_| {},
        )
        .await;
        assert_eq!(done.state, JobState::Failed);
        assert!(done.finished_at.is_some());
        let error = done.error.expect("a failed job always says why");
        assert_eq!(error.code, "montage_setup");
        assert!(!error.transient);
    }

    #[test]
    fn progress_is_strictly_monotonic_across_separate_video_audio_and_postprocess() {
        let mut spec = DownloadSpec::default();
        spec.mode = MediaMode::Video;
        spec.workshop.loudnorm_lufs = Some(-14.0);

        let mut tracker = ProgressTracker::new(&spec);
        let mut prog = Progress::default();
        let mut files = Vec::new();

        // Real captured sequence from yt-dlp:
        // 1. Video stream f137 (10 MB) 0% -> 50% -> 100% finished
        // 2. Audio stream f251 (2 MB) 0% -> 50% -> 100% finished (raw stream % resets to 0%!)
        // 3. HLS/fragmented edge case + Postprocessor Merger + Workshop loudnorm
        let lines = [
            r#"BOLADAO_DL {"status":"downloading","filename":"vid.f137.mp4","downloaded_bytes":1000000,"total_bytes":10000000,"speed":5000000,"eta":2}"#,
            r#"BOLADAO_DL {"status":"downloading","filename":"vid.f137.mp4","downloaded_bytes":5000000,"total_bytes":10000000,"speed":5200000,"eta":1}"#,
            r#"BOLADAO_DL {"status":"finished","filename":"vid.f137.mp4","downloaded_bytes":10000000,"total_bytes":10000000}"#,
            r#"BOLADAO_DL {"status":"downloading","filename":"vid.f251.webm","downloaded_bytes":0,"total_bytes":2000000,"speed":4000000,"eta":1}"#,
            r#"BOLADAO_DL {"status":"downloading","filename":"vid.f251.webm","downloaded_bytes":1000000,"total_bytes":2000000,"speed":4100000,"eta":0}"#,
            r#"BOLADAO_DL {"status":"finished","filename":"vid.f251.webm","downloaded_bytes":2000000,"total_bytes":2000000}"#,
            r#"BOLADAO_PP {"status":"started","postprocessor":"Merger"}"#,
            r#"BOLADAO_PP {"status":"finished","postprocessor":"Merger"}"#,
            r#"BOLADAO_FILE "C:\\Videos\\Boladão\\vid.mp4""#,
        ];

        let mut prev_pct = 0.0;
        for line in lines {
            tracker.ingest_ytdlp_line(line, &mut prog, &mut files);
            assert!(
                prog.pct >= prev_pct,
                "Progress regressed from {prev_pct:.4} to {:.4} on line: {line}",
                prog.pct
            );
            prev_pct = prog.pct;
        }

        tracker.apply_workshop_progress("Normalizando volume", 0.5, &mut prog);
        assert!(prog.pct > prev_pct);
        prev_pct = prog.pct;

        tracker.apply_workshop_progress("Normalizando volume", 1.0, &mut prog);
        assert!(prog.pct > prev_pct);
        assert_eq!(files, vec![PathBuf::from(r"C:\Videos\Boladão\vid.mp4")]);
    }

    #[test]
    fn hls_fragments_without_total_bytes_advance_monotonically() {
        let spec = DownloadSpec::default();
        let mut tracker = ProgressTracker::new(&spec);
        let mut prog = Progress::default();
        let mut files = Vec::new();

        let hls_lines = [
            r#"BOLADAO_DL {"status":"downloading","filename":"live.mp4","downloaded_bytes":200000,"fragment_index":2,"fragment_count":20,"speed":1000000,"eta":18}"#,
            r#"BOLADAO_DL {"status":"downloading","filename":"live.mp4","downloaded_bytes":1000000,"fragment_index":10,"fragment_count":20,"speed":1000000,"eta":10}"#,
            r#"BOLADAO_DL {"status":"downloading","filename":"live.mp4","downloaded_bytes":1900000,"fragment_index":19,"fragment_count":20,"speed":1000000,"eta":1}"#,
        ];

        let mut prev = 0.0;
        for line in hls_lines {
            tracker.ingest_ytdlp_line(line, &mut prog, &mut files);
            assert!(prog.approximate);
            assert!(prog.pct > prev);
            prev = prog.pct;
        }
    }
}
