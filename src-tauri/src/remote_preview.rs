//! Optional short preview for the desktop cut controls. Resolving stream URLs
//! and handling the account lease stay in the backend.
use crate::{
    args::CookieSource,
    classify::{classify_url, SourceKind},
    ipc::AppState,
    studio,
    winproc::{spawn_in_job, JobGroup, ProcessPriority},
};
use std::{ffi::OsString, fs, path::PathBuf, sync::LazyLock, time::Duration};
use tauri::State;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

static RUNNING: LazyLock<parking_lot::Mutex<Option<(Uuid, CancellationToken)>>> =
    LazyLock::new(Default::default);
pub fn active() -> bool {
    RUNNING.lock().is_some()
}
struct Temporary {
    dir: PathBuf,
}
impl Drop for Temporary {
    fn drop(&mut self) {
        RUNNING.lock().take();
        // Only the unique unpublished work directory created by this command.
        let _ = fs::remove_dir_all(&self.dir);
    }
}
#[tauri::command]
pub fn cancel_sample(id: Uuid) {
    if let Some((_, token)) = RUNNING.lock().as_ref().filter(|(v, _)| *v == id) {
        token.cancel()
    }
}
#[tauri::command]
pub async fn remote_sample(
    state: State<'_, AppState>,
    url: String,
    start: f64,
    end: f64,
    id: Uuid,
) -> Result<studio::Asset, String> {
    sample(state, url, start, end, id, false).await
}
pub(crate) async fn sample(
    state: State<'_, AppState>,
    url: String,
    start: f64,
    end: f64,
    id: Uuid,
    diagnostic: bool,
) -> Result<studio::Asset, String> {
    generate(state, url, start, end, id, diagnostic, diagnostic).await
}
pub(crate) async fn generate(
    state: State<'_, AppState>,
    url: String,
    start: f64,
    end: f64,
    id: Uuid,
    public: bool,
    diagnostic: bool,
) -> Result<studio::Asset, String> {
    let cls = classify_url(&url).map_err(|_| "invalid")?;
    if cls.is_drm
        || matches!(
            cls.kind,
            SourceKind::Live | SourceKind::Channel | SourceKind::Playlist | SourceKind::Album
        )
        || !(0.0..=172800.).contains(&start)
        || !(0.1..=30.001).contains(&(end - start))
    {
        return Err("invalid".into());
    }
    if state.gamemode.status().active {
        return Err("game".into());
    }
    let root = studio::preview_dir();
    fs::create_dir_all(&root).map_err(|_| "storage")?;
    if crate::paths::free_disk_bytes(&root).is_none_or(|n| n < 384 * 1024 * 1024) {
        return Err("disk_full".into());
    }
    let cancel = CancellationToken::new();
    let dir = root.join(Uuid::new_v4().to_string());
    {
        let mut guard = RUNNING.lock();
        if guard.is_some() {
            return Err("busy".into());
        }
        // No sample runs while the lock is held: folders a crash left behind can go.
        studio::sweep_sample_scratch(&root);
        fs::create_dir(&dir).map_err(|_| "storage")?;
        *guard = Some((id, cancel.clone()));
    }
    let _temp = Temporary { dir: dir.clone() };
    let mut args: Vec<OsString> = [
        "--ignore-config",
        "--no-playlist",
        "--no-plugin-dirs",
        "--no-cache-dir",
        "--no-part",
        "--quiet",
        "--no-warnings",
        "--no-progress",
        "--retries",
        "1",
        "--socket-timeout",
        "12",
        "--js-runtimes",
    ]
    .map(Into::into)
    .to_vec();
    args.push(format!("deno:{}", state.bins.deno_exe().display()).into());
    args.extend([
        "--ffmpeg-location".into(),
        state.bins.ffmpeg_dir().into_os_string(),
    ]);
    args.extend(sample_cut(start, end));
    // Hold the disposable credential file until the downloader exits, including any retry.
    let _lease;
    if public {
        args.push("--no-plugin-dirs".into());
        args.extend([
            "--proxy".into(),
            state
                .limiter
                .public_proxy()
                .ok_or("network_transient")?
                .into(),
        ]);
    } else {
        if let Some(proxy) = state.limiter.proxy_url() {
            args.extend(["--proxy".into(), proxy.into()])
        }
        let (source, lease) = crate::cookies::prepare_cookie_source(
            &cls.platform_id,
            &state.settings.read().accounts,
        );
        _lease = lease;
        match source {
            CookieSource::None => (),
            CookieSource::File(p) => args.extend(["--cookies".into(), p.into_os_string()]),
            CookieSource::FirefoxBrowser => {
                args.extend(["--cookies-from-browser".into(), "firefox".into()])
            }
        }
    }
    args.extend(["--".into(), cls.normalized_url.into()]);
    let deadline = tokio::time::Instant::now() + Duration::from_secs(75);
    let mut attempt = 0;
    let (file, asset) = loop {
        if cancel.is_cancelled() {
            return Err("cancelled".into());
        }
        if state.gamemode.status().active {
            return Err("game".into());
        }
        let work = dir.join(attempt.to_string());
        fs::create_dir(&work).map_err(|_| "storage")?;
        let group = JobGroup::new().map_err(|_| "engine")?;
        let child = spawn_in_job(
            &group,
            &state.bins.ytdlp_exe(),
            args.clone(),
            ProcessPriority::BelowNormal,
            Some(&work),
        )
        .map_err(|_| "engine")?;
        let task = child.wait_with_output();
        tokio::pin!(task);
        let output = loop {
            tokio::select! {
                r=&mut task=>break r.map_err(|_|"engine")?,
                _=cancel.cancelled()=>{group.terminate();let _=task.await;return Err("cancelled".into())},
                _=tokio::time::sleep(Duration::from_millis(300))=>{
                    let problem=if tokio::time::Instant::now()>=deadline {Some("network_transient")}
                    else if state.gamemode.status().active {Some("game")}
                    else if fs::read_dir(&work).map_err(|_|"storage")?.flatten().any(|e|e.metadata().is_ok_and(|m|m.len()>64*1024*1024)){Some("limit")}
                    else {None};
                    if let Some(code)=problem { group.terminate();let _=task.await;return Err(code.into()); }
                }
            }
        };
        if !output.status.success() {
            let code = crate::errors::map_stderr_to_job_error(
                &String::from_utf8_lossy(&output.stderr),
                &cls.platform_id,
                "",
            )
            .code;
            if retry_allowed(
                &code,
                attempt,
                deadline.saturating_duration_since(tokio::time::Instant::now()),
            ) {
                attempt += 1;
                tokio::select! {
                    _=cancel.cancelled()=>return Err("cancelled".into()),
                    _=tokio::time::sleep(Duration::from_millis(1200))=>{}
                }
                continue;
            }
            return Err(code);
        }
        let file = ["sample.mp4", "sample.m4a"]
            .map(|s| work.join(s))
            .into_iter()
            .find(|p| p.is_file())
            .ok_or("format_unavailable")?;
        let asset = studio::probe_checked(&state.bins, file.clone())
            .await
            .map_err(|e| match e.code {
                studio::StudioCode::Unchecked => "engine",
                _ => "media",
            })?;
        if asset.duration > 32. || asset.size > 64 * 1024 * 1024 {
            return Err("limit".into());
        }
        if cancel.is_cancelled() {
            return Err("cancelled".into());
        }
        break (file, asset);
    };
    // The diagnostic returns only scalar measurements. Drop cleans up the scratch file.
    if diagnostic {
        return Ok(asset);
    }
    let ext = if file.extension().is_some_and(|e| e == "m4a") {
        "m4a"
    } else {
        "mp4"
    };
    let path = root.join(format!(
        "{}{}.{ext}",
        Uuid::new_v4().simple(),
        Uuid::new_v4().simple(),
    ));
    fs::rename(file, &path).map_err(|_| "storage")?;
    studio::inspect_media(state, path)
        .await
        .map_err(|_| "media".into())
}

/// The section and format of a link sample.
fn sample_cut(start: f64, end: f64) -> Vec<OsString> {
    vec![
        "--download-sections".into(),
        format!("*{start:.3}-{end:.3}").into(),
        // Cut by copy, from the keyframe before `start`: exact cuts make yt-dlp re-encode the
        // picture with libx264 on the CPU, which the encoder policy rules out for a preview.
        "-f".into(),
        "b[ext=mp4][height<=720]/ba[ext=m4a]/b[ext=mp4]".into(),
        "-o".into(),
        "sample.%(ext)s".into(),
    ]
}
#[test]
fn a_link_sample_is_cut_by_copy_never_re_encoded() {
    let args: Vec<String> = sample_cut(1.5, 9.)
        .iter()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    assert!(args.contains(&"*1.500-9.000".to_string()), "{args:?}");
    // Exact cuts make yt-dlp re-encode with libx264; the sample starts on a keyframe instead.
    assert!(
        !args.iter().any(|a| a == "--force-keyframes-at-cuts"),
        "{args:?}"
    );
}

fn retry_allowed(code: &str, attempt: u8, remaining: Duration) -> bool {
    code == "network_transient" && attempt == 0 && remaining >= Duration::from_secs(15)
}
#[test]
fn only_retry_transient_preview_once_within_budget() {
    let budget = Duration::from_secs(25);
    assert!(retry_allowed("network_transient", 0, budget));
    assert!(!retry_allowed("network_transient", 1, budget));
    assert!(!retry_allowed(
        "network_transient",
        0,
        Duration::from_secs(14)
    ));
    for code in [
        "http_429",
        "auth_required",
        "bot_check",
        "anti_bot_403",
        "disk_full",
        "cancelled",
        "unknown",
    ] {
        assert!(!retry_allowed(code, 0, budget));
    }
}
