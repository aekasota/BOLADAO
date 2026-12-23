use crate::{
    ipc::AppState,
    library::{spectrograms_cache_dir, waveforms_cache_dir},
    probe::thumbs_cache_dir,
};
use serde_json::{json, Value};
use std::{fs, path::PathBuf};
use tauri::{Manager, State};

// Keep a bounded trail of state transitions. Never pass a Job, its command line
// or process output to the serializer. Diagnostics must not block queue recovery.
pub(crate) fn record_result(job: &crate::job::Job) {
    let root = crate::paths::app_local_dir().join("logs");
    let _ = append_result(&root, job.id, job.state, job.attempts, job.local.is_some());
}

const LOG_LIMIT: u64 = 512 * 1024;

fn append_result(
    root: &std::path::Path,
    id: uuid::Uuid,
    state: crate::job::JobState,
    attempts: u8,
    local: bool,
) -> std::io::Result<()> {
    let line = json!({
        "at": chrono::Utc::now().timestamp_millis(), "id": id, "state": state,
        "attempts": attempts, "stage": if local {"workshop"} else {"download"}
    });
    append_line(root, "queue", &line)
}

/// Appends one JSON line to `<root>/<name>.jsonl`, keeping it under `LOG_LIMIT`: the full file
/// becomes `<name>.previous.jsonl`.
fn append_line(root: &std::path::Path, name: &str, value: &Value) -> std::io::Result<()> {
    use std::io::Write;
    static WRITER: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = WRITER.lock().unwrap_or_else(|e| e.into_inner());
    fs::create_dir_all(root)?;
    if !fs::symlink_metadata(root)?.is_dir() {
        return Ok(());
    }
    let file = root.join(format!("{name}.jsonl"));
    let line = value.to_string() + "\n";
    if let Ok(metadata) = fs::symlink_metadata(&file) {
        if !metadata.is_file() {
            return Ok(());
        }
        if metadata.len().saturating_add(line.len() as u64) > LOG_LIMIT {
            fs::rename(&file, root.join(format!("{name}.previous.jsonl")))?;
        }
    }
    fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(file)?
        .write_all(line.as_bytes())
}

/// An interface error caught by a screen's boundary, for the diagnostic report. Each field is
/// cleaned again here (folders, links, tokens) and cut to a fixed length.
#[tauri::command]
pub async fn record_ui_error(scope: String, component: String, message: String) {
    let root = crate::paths::app_local_dir().join("logs");
    write_ui_error(root, scope, component, message).await;
}

/// Writes the line on a blocking worker, never on the thread that runs the command. Returns
/// the worker that wrote it, or `None` when the line could not be written.
async fn write_ui_error(
    root: PathBuf,
    scope: String,
    component: String,
    message: String,
) -> Option<std::thread::ThreadId> {
    tokio::task::spawn_blocking(move || {
        append_ui_error(&root, &scope, &component, &message)
            .ok()
            .map(|_| std::thread::current().id())
    })
    .await
    .ok()
    .flatten()
}

fn append_ui_error(
    root: &std::path::Path,
    scope: &str,
    component: &str,
    message: &str,
) -> std::io::Result<()> {
    let clean = |text: &str, max: usize| -> String {
        let flat: String = text
            .chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .take(4 * max)
            .collect();
        crate::job::sanitize_log_line(&flat)
            .chars()
            .take(max)
            .collect()
    };
    let line = json!({
        "at": chrono::Utc::now().timestamp_millis(),
        "scope": clean(scope, 64),
        "component": clean(component, 128),
        "message": clean(message, 1000),
    });
    append_line(root, "ui", &line)
}

#[test]
fn interface_errors_are_logged_without_private_data() {
    let dir = tempfile::tempdir().unwrap();
    append_ui_error(
        dir.path(),
        "Biblioteca",
        "LibraryTab",
        &format!(
            "TypeError: falhou ao abrir C:\\Users\\leo\\Videos\\x.mp4 via https://cdn.site/v?token=abc\n{}",
            "a".repeat(5000)
        ),
    )
    .unwrap();
    let raw = fs::read_to_string(dir.path().join("ui.jsonl")).unwrap();
    let row: Value = serde_json::from_str(raw.trim()).unwrap();
    assert_eq!(row["scope"], "Biblioteca");
    assert_eq!(row["component"], "LibraryTab");
    let message = row["message"].as_str().unwrap();
    assert!(
        message.starts_with("TypeError: falhou ao abrir "),
        "{message}"
    );
    assert!(message.chars().count() <= 1000);
    for secret in ["leo", "token", "cdn.site", "\n"] {
        assert!(!message.contains(secret), "{secret}: {message}");
    }
}

#[tokio::test]
async fn interface_errors_are_written_by_a_worker_thread() {
    let dir = tempfile::tempdir().unwrap();
    let caller = std::thread::current().id();
    let writer = write_ui_error(
        dir.path().to_path_buf(),
        "Fila".into(),
        "QueueTab".into(),
        "TypeError: x".into(),
    )
    .await;
    assert_ne!(
        writer,
        Some(caller),
        "the command thread never waits on the disk"
    );
    assert!(writer.is_some());
    let raw = fs::read_to_string(dir.path().join("ui.jsonl")).unwrap();
    let row: Value = serde_json::from_str(raw.trim()).unwrap();
    assert_eq!(row["component"], "QueueTab");
}

#[test]
fn rotates_only_job_status() {
    use crate::job::JobState;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let file = root.join("queue.jsonl");
    let id = uuid::Uuid::new_v4();
    for _ in 0..2 {
        fs::File::create(&file).unwrap().set_len(LOG_LIMIT).unwrap();
        append_result(root, id, JobState::Failed, 2, true).unwrap();
        assert_eq!(
            fs::metadata(root.join("queue.previous.jsonl"))
                .unwrap()
                .len(),
            LOG_LIMIT
        );
        let row: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
        assert_eq!(row.as_object().unwrap().len(), 5);
        assert_eq!(row["stage"], "workshop");
        assert_eq!(row["state"], "failed");
        assert_eq!(row["id"], id.to_string());
    }
    assert_eq!(fs::read_dir(root).unwrap().count(), 2);
}

pub fn sweep(app: &tauri::AppHandle) {
    let state = app.state::<AppState>();
    let Some(limit) = state.settings.read().cache_limit_mb else {
        return;
    };
    if state.queue.has_active_jobs()
        || state.mobile.busy()
        || state.gamemode.status().active
        || crate::studio::playing()
    {
        return;
    }
    let keep = media_in_use(&state);
    scan(
        Some(u64::from(limit) * 1_000_000),
        false,
        || busy(&state),
        &keep,
    );
}

/// Cached thumbnails, waveforms and spectrograms the Library or the queue still shows.
fn media_in_use(state: &AppState) -> std::collections::HashSet<PathBuf> {
    let kinds = [
        ("thumb", thumbs_cache_dir()),
        ("wave", waveforms_cache_dir()),
        ("spec", spectrograms_cache_dir()),
    ]
    .map(|(kind, dir)| (crate::paths::local_media_url(kind, ""), dir));
    let cached = |url: &str| {
        kinds.iter().find_map(|(prefix, dir)| {
            url.strip_prefix(prefix.as_str())
                .filter(|name| crate::is_media_cache_name(name))
                .map(|name| dir.join(name))
        })
    };
    state
        .library
        .media_in_use()
        .into_iter()
        .chain(
            state
                .queue
                .snapshot()
                .into_iter()
                .filter_map(|j| j.thumb_url),
        )
        .filter_map(|url| cached(&url))
        .collect()
}

fn busy(state: &AppState) -> bool {
    state.queue.has_active_jobs()
        || state.mobile.busy()
        || state.gamemode.status().active
        || crate::studio::playing()
}
static CACHE_STATS: parking_lot::Mutex<Option<Value>> = parking_lot::Mutex::new(None);
fn scan(
    limit: Option<u64>,
    details: bool,
    stop: impl Fn() -> bool,
    keep: &std::collections::HashSet<PathBuf>,
) -> Value {
    let roots = [
        thumbs_cache_dir(),
        waveforms_cache_dir(),
        spectrograms_cache_dir(),
        crate::studio::preview_dir(),
    ];
    scan_roots(roots, limit, details, stop, keep)
}

/// Sizes of the four caches and, with `limit`, removal of the least recently used files until
/// they fit. Files in `keep` are never removed.
fn scan_roots(
    roots: [PathBuf; 4],
    limit: Option<u64>,
    details: bool,
    stop: impl Fn() -> bool,
    keep: &std::collections::HashSet<PathBuf>,
) -> Value {
    static CLEAN: parking_lot::Mutex<()> = parking_lot::Mutex::new(());
    let _lock = CLEAN.lock();
    let started = std::time::Instant::now();
    let mut skipped = 0usize;
    let mut files = vec![];
    let mut used = [0u64; 4];
    for (i, root) in roots.into_iter().enumerate() {
        let entries = match fs::read_dir(root) {
            Ok(entries) => entries,
            Err(e) => {
                if e.kind() != std::io::ErrorKind::NotFound {
                    skipped += 1
                }
                continue;
            }
        };
        for entry in entries {
            let Ok(entry) = entry else {
                skipped += 1;
                continue;
            };
            if !entry.file_type().is_ok_and(|t| t.is_file())
                || if i == 3 {
                    !crate::studio::is_preview(&entry.path())
                } else {
                    !crate::is_media_cache_name(&entry.file_name().to_string_lossy())
                }
            {
                continue;
            }
            let Ok(m) = entry.metadata() else {
                skipped += 1;
                continue;
            };
            used[i] += m.len();
            files.push((
                m.accessed().or_else(|_| m.modified()).ok(),
                i,
                m.len(),
                entry.path(),
            ));
        }
    }
    let scanned = files.len();
    let before = used.iter().sum::<u64>();
    let mut removed = 0;
    let mut paused = false;
    if let Some(max) = limit {
        files.sort_by_key(|v| v.0);
        for chunk in files.chunks(64) {
            if used.iter().sum::<u64>() <= max {
                break;
            }
            if stop() {
                paused = true;
                break;
            }
            for (_, i, n, path) in chunk {
                if used.iter().sum::<u64>() <= max {
                    break;
                }
                if keep.contains(path) {
                    continue;
                }
                if !fs::symlink_metadata(path).is_ok_and(|m| m.is_file() && m.len() == *n) {
                    skipped += 1;
                    continue;
                }
                if fs::remove_file(path).is_ok() {
                    used[*i] = used[*i].saturating_sub(*n);
                    removed += 1
                } else {
                    skipped += 1
                }
            }
            std::thread::yield_now();
        }
    }
    let result = json!({"used":used,"files":scanned,"removed":removed,"skipped":skipped,"paused":paused,
        "freed":before.saturating_sub(used.iter().sum()),"ms":started.elapsed().as_millis()});
    if limit.is_some() {
        *CACHE_STATS.lock() = Some(result.clone());
    }
    if details {
        result
    } else {
        json!(used)
    }
}
#[test]
fn trimming_the_cache_keeps_what_the_library_and_queue_show() {
    let dir = tempfile::tempdir().unwrap();
    let roots = ["thumbs", "waves", "specs", "previews"].map(|n| dir.path().join(n));
    for root in &roots {
        fs::create_dir_all(root).unwrap();
    }
    let shown_thumb = roots[0].join(format!("{}.img", "a".repeat(64)));
    let old_thumb = roots[0].join(format!("{}.img", "b".repeat(64)));
    let shown_wave = roots[1].join("0f8fad5b-d9cb-469f-a165-70867728950e.png");
    for file in [&shown_thumb, &old_thumb, &shown_wave] {
        fs::write(file, vec![0u8; 1000]).unwrap();
    }
    let keep = [shown_thumb.clone(), shown_wave.clone()]
        .into_iter()
        .collect();
    let result = scan_roots(roots, Some(0), true, || false, &keep);
    assert!(shown_thumb.exists() && shown_wave.exists());
    assert!(!old_thumb.exists());
    assert_eq!(result["removed"], 1);
}

#[tauri::command]
pub async fn cache_usage(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    limit: Option<u64>,
    details: Option<bool>,
) -> Result<Value, String> {
    if limit.is_some() && busy(&state) {
        return Err("busy".into());
    }
    tokio::task::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let keep = if limit.is_some() {
            media_in_use(&state)
        } else {
            Default::default()
        };
        scan(limit, details == Some(true), || busy(&state), &keep)
    })
    .await
    .map_err(|e| e.to_string())
}
/// The file goes where the person chose, maybe a network drive: it is written on a worker.
#[tauri::command]
pub async fn diagnostic_report(
    state: State<'_, AppState>,
    path: Option<PathBuf>,
) -> Result<Value, String> {
    let bins = state.bins.status();
    let queue = state.queue.snapshot();
    let mut errors = std::collections::BTreeMap::new();
    for j in &queue {
        if let Some(e) = &j.error {
            let code = match e.code.as_str() {
                "disk_full_preflight"
                | "disk_full"
                | "studio"
                | "metadata"
                | "bot_check"
                | "http_429"
                | "auth_required"
                | "invalid_args" => e.code.as_str(),
                _ => "other",
            };
            *errors.entry(code).or_insert(0usize) += 1;
        }
    }
    let data = json!({"version":env!("CARGO_PKG_VERSION"),"preview":cfg!(feature="local-preview"),"platform":std::env::consts::OS,"arch":std::env::consts::ARCH,
 "engines":{"yt-dlp":version(&bins.ytdlp_version),"deno":version(&bins.deno_version),"ffmpeg":version(&bins.ffmpeg_version),"ready":bins.ready},
 "filters":{"loudnorm":bins.capabilities.has_loudnorm,"whisper":bins.capabilities.has_whisper,"libass":bins.capabilities.has_libass},
 "youtube":LAST_CHECK.lock().clone(),"lastCacheTrim":CACHE_STATS.lock().clone(),"queue":{"events":crate::queue::measurements(),"unreadable":crate::queue::unreadable_count(),"count":queue.len(),"errors":errors,
 "cleanupPending":state.queue.pending_cleanup(),"cleanupFailures":crate::queue::cleanup_failures()},"startup":crate::ipc::startup::diagnostic()});
    if let Some(p) = path {
        if p.extension().and_then(|s| s.to_str()) != Some("json") {
            return Err("JSON".into());
        }
        // The save dialog already asked before replacing an existing file.
        let bytes = serde_json::to_vec_pretty(&data).map_err(|_| "JSON")?;
        tokio::task::spawn_blocking(move || crate::paths::replace_file(&p, &bytes))
            .await
            .map_err(|_| "file")?
            .map_err(|_| "file")?;
    }
    Ok(data)
}
fn version(raw: &str) -> &str {
    raw.split_ascii_whitespace()
        .find(|s| {
            s.len() < 32
                && s.contains('.')
                && s.bytes().all(|b| b.is_ascii_digit() || b == b'.')
                && s.matches('.').count() <= 2
        })
        .unwrap_or("—")
}
#[test]
fn private_markers() {
    assert_eq!(version("ffmpeg 8.0.1 /Users/private?token=secret"), "8.0.1");
    assert_eq!(version("192.168.0.1 user:pass@localhost"), "—");
}

static LAST_CHECK: parking_lot::Mutex<Option<Value>> = parking_lot::Mutex::new(None);
fn public_video(input: &str) -> Option<String> {
    let parsed = url::Url::parse(input.trim()).ok()?;
    if parsed.scheme() != "https"
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.port().is_some()
    {
        return None;
    }
    let id = match parsed.domain()? {
        "youtu.be" => parsed.path().strip_prefix('/')?.to_owned(),
        "youtube.com" | "www.youtube.com" | "m.youtube.com" if parsed.path() == "/watch" => {
            parsed.query_pairs().find(|v| v.0 == "v")?.1.into_owned()
        }
        "youtube.com" | "www.youtube.com" | "m.youtube.com" => {
            parsed.path().strip_prefix("/shorts/")?.to_owned()
        }
        _ => return None,
    };
    (id.len() == 11
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-'))
    .then(|| format!("https://www.youtube.com/watch?v={id}"))
}

#[tauri::command]
pub async fn test_youtube(
    state: State<'_, AppState>,
    url: String,
    sample: Option<bool>,
) -> Result<Value, String> {
    static SLOT: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);
    let _slot = SLOT.try_acquire().map_err(|_| "busy")?;
    let url = public_video(&url).ok_or("url")?;
    let b = &state.bins;
    let bins = b.status();
    if !bins.ready {
        return Err("engines".into());
    }
    let proxy = state.limiter.public_proxy().ok_or("network")?;
    let start = std::time::Instant::now();
    // The independent measurements use only the fixed public host. Never log
    // resolved IPs, proxy credentials, headers or stream URLs.
    let dns = tokio::time::timeout(
        std::time::Duration::from_secs(4),
        tokio::net::lookup_host(("www.youtube.com", 443)),
    )
    .await
    .ok()
    .and_then(Result::ok)
    .is_some_and(|mut addresses| addresses.next().is_some());
    let dns_ms = start.elapsed().as_millis();
    let connected = std::time::Instant::now();
    let http = async {
        let client = reqwest::Client::builder()
            .proxy(reqwest::Proxy::all(&proxy).ok()?)
            .redirect(reqwest::redirect::Policy::none())
            .timeout(std::time::Duration::from_secs(7))
            .build()
            .ok()?;
        Some(
            client
                .head("https://www.youtube.com/")
                .send()
                .await
                .ok()?
                .status()
                .as_u16(),
        )
    }
    .await;
    let http_ms = connected.elapsed().as_millis();
    let metadata = std::time::Instant::now();
    let mut service = crate::probe::ProbeService::new();
    service.diagnostic = Some(parking_lot::Mutex::new((false, false)));
    let result = service
        .probe_url(
            &url,
            crate::probe::ProbeScope::SingleVideo,
            b,
            Some(proxy),
            crate::args::CookieSource::None,
        )
        .await;
    let metadata_ms = metadata.elapsed().as_millis();
    let (runtime, challenge) = service
        .diagnostic
        .as_ref()
        .map(|v| *v.lock())
        .unwrap_or_default();
    let (status, video, audio) = match result {
        Ok(v) => {
            let audio = v.best_audio_acodec.filter(|s| !s.is_empty() && s != "none");
            let video = v.video_resolutions.len();
            (
                if video == 0 || audio.is_none() {
                    "formats"
                } else {
                    "ok"
                }
                .to_string(),
                video,
                audio,
            )
        }
        Err(e) => (e.code, 0, None),
    };
    let safe_status = match status.as_str() {
        "ok" | "formats" | "http_429" | "auth_required" | "bot_check" | "network" | "timeout"
        | "geo_restricted" | "geo_blocked" | "network_transient" | "extractor_broken"
        | "format_unavailable" | "disk_full" | "unavailable" | "private" => status.as_str(),
        _ => "other",
    };
    let excerpt = if sample == Some(true) && safe_status == "ok" {
        let timer = std::time::Instant::now();
        let result = crate::remote_preview::sample(
            state.clone(),
            url.clone(),
            0.,
            5.,
            uuid::Uuid::new_v4(),
            true,
        )
        .await;
        Some(
            json!({"ms":timer.elapsed().as_millis(),"code":result.as_ref().err().map(String::as_str),"ok":result.as_ref().is_ok_and(|a|a.duration>0. && a.duration<7. && !a.audio.is_empty()),"duration":result.ok().map(|a|a.duration)}),
        )
    } else {
        None
    };
    let stages = json!({"dns":dns,"dnsMs":dns_ms,"http":http,"httpMs":http_ms,"metadataMs":metadata_ms,"sample":excerpt});
    *LAST_CHECK.lock() = Some(
        json!({"at":chrono::Utc::now(),"stages":stages,"bundled":crate::bins::bundled_ytdlp(),"runtime":runtime,"challenge":challenge,"ms":start.elapsed().as_millis(),"status":safe_status,"resolutions":video,"audio":audio.is_some()}),
    );
    Ok(
        json!({"status":status,"video":video,"audio":audio,"stages":stages,"bundled":crate::bins::bundled_ytdlp(),"runtime":runtime,"challenge":challenge,"ms":start.elapsed().as_millis(),"date":chrono::Utc::now(),
        "components":[["yt-dlp",bins.ytdlp_version,b.ytdlp_exe()],["Deno",bins.deno_version,b.deno_exe()],["FFmpeg",bins.ffmpeg_version,b.ffmpeg_exe()],["ffprobe",if b.ffprobe_exe().is_file(){"✓"}else{"—"},b.ffprobe_exe()]],"channel":bins.ytdlp_channel}),
    )
}
#[cfg(test)]
#[test]
fn youtube_privacy() {
    let clean = "https://www.youtube.com/watch?v=aqz-KE-bpKQ";
    assert_eq!(
        public_video("https://youtu.be/aqz-KE-bpKQ?si=private&list=personal").as_deref(),
        Some(clean)
    );
    assert!(public_video("https://youtube.com.example.org/watch?v=aqz-KE-bpKQ").is_none());
    assert!(public_video("https://www.youtube.com/playlist?list=personal").is_none());
}

#[tauri::command]
pub async fn temporary_usage() -> Result<[u64; 3], String> {
    tokio::task::spawn_blocking(|| {
        fn usage(root: &std::path::Path, depth: u8) -> u64 {
            if depth == 0
                || !std::fs::symlink_metadata(root).is_ok_and(|m| m.is_dir() && !m.is_symlink())
            {
                return 0;
            }
            std::fs::read_dir(root)
                .into_iter()
                .flatten()
                .flatten()
                .filter_map(|entry| {
                    let meta = std::fs::symlink_metadata(entry.path()).ok()?;
                    if meta.is_symlink() {
                        return None;
                    }
                    Some(if meta.is_file() {
                        meta.len()
                    } else {
                        usage(&entry.path(), depth - 1)
                    })
                })
                .sum()
        }
        let root = crate::paths::app_local_dir().join("mobile");
        [
            usage(&root.join("incoming"), 3),
            usage(&root.join("archives"), 3),
            usage(&crate::workshop::whisper_models_dir(), 2),
        ]
    })
    .await
    .map_err(|_| "storage".to_owned())
}
