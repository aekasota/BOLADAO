use crate::bins::{BinManager, BinsStatusPayload};
use crate::classify::{classify_url, extract_urls_from_text, Classification};
use crate::cookies::{
    harvest_login_window_cookies, import_cookies_txt_file, logout_account,
    open_isolated_login_window, prepare_cookie_source, AccountAuthKind, ConnectedAccount,
};
use crate::gamemode::{GameModeMonitor, GameModeOverride, GameModeStatus};
#[cfg(windows)]
use crate::installer::{
    close_and_cleanup_temp_uninstaller, get_installer_defaults_info,
    launch_installed_app_and_close, run_install_pipeline, run_uninstall_pipeline,
    InstallerDefaults, LaunchMode,
};
use crate::job::Job;
use crate::library::{generate_spectrogram_and_cutoff, LibraryEntry, LibraryQuery, LibraryStore};
use crate::limiter::{BandwidthLimiter, BandwidthProfile, LimiterStatsPayload};
use crate::paths::{
    app_config_dir, app_local_dir, free_disk_bytes, open_file_default, open_url_default,
    preview_output_path, reveal_in_explorer, PathPreviewSample,
};
use crate::probe::{PlaylistEntryPreview, ProbeResult, ProbeScope, ProbeService};
use crate::queue::{EnqueueOutcome, EnqueueRequest, QueueManager};
use crate::settings::{save_settings_to_disk, AppSettings};
use crate::spec::{builtin_presets, DownloadSpec, Preset};
use crate::winproc::list_running_exe_names;
use chrono::Utc;
use parking_lot::RwLock;
use std::path::PathBuf;
use std::sync::Arc;
use tauri::{AppHandle, Manager, State, WebviewWindow};
use uuid::Uuid;

pub mod startup;

pub struct AppState {
    pub mobile: crate::mobile::Mobile,
    pub bins: Arc<BinManager>,
    pub probe: Arc<ProbeService>,
    pub limiter: Arc<BandwidthLimiter>,
    pub gamemode: Arc<GameModeMonitor>,
    pub library: Arc<LibraryStore>,
    pub queue: Arc<QueueManager>,
    pub settings: Arc<RwLock<AppSettings>>,
}

#[tauri::command]
pub fn get_bins_status(state: State<'_, AppState>) -> BinsStatusPayload {
    state.bins.status()
}

#[tauri::command]
pub async fn run_ytdlp_diagnostic(state: State<'_, AppState>) -> Result<String, String> {
    state.bins.run_diagnostic().await
}

#[tauri::command]
pub async fn list_supported_sites(state: State<'_, AppState>) -> Result<Vec<String>, String> {
    state.bins.list_supported_sites().await
}

#[tauri::command]
pub async fn check_ytdlp_update(state: State<'_, AppState>) -> Result<Option<String>, String> {
    let channel = state.settings.read().ytdlp_channel.clone();
    let res = state.bins.check_ytdlp_update(&channel).await?;
    {
        let mut cfg = state.settings.write();
        cfg.last_ytdlp_check = Some(Utc::now());
        let _ = save_settings_to_disk(&cfg);
    }
    Ok(res)
}

#[tauri::command]
pub async fn update_ytdlp(
    app: AppHandle,
    state: State<'_, AppState>,
    channel: Option<String>,
) -> Result<String, String> {
    let ch = channel.unwrap_or_else(|| state.settings.read().ytdlp_channel.clone());
    let new_ver = state.bins.update_ytdlp(&ch, Some(&app)).await?;
    {
        let mut cfg = state.settings.write();
        cfg.ytdlp_channel = ch;
        cfg.last_ytdlp_check = Some(Utc::now());
        let _ = save_settings_to_disk(&cfg);
    }
    Ok(new_ver)
}

#[tauri::command]
pub fn rollback_ytdlp(app: AppHandle, state: State<'_, AppState>) -> Result<String, String> {
    state.bins.rollback_ytdlp(Some(&app))
}

/// Windows interface language and regional format, used when the language setting is automatic.
#[derive(serde::Serialize, Clone)]
pub struct SystemLanguage {
    pub language: crate::i18n::Lang,
    pub locale: String,
}

#[tauri::command]
pub fn get_system_language() -> SystemLanguage {
    SystemLanguage {
        language: crate::i18n::system(),
        locale: crate::i18n::system_locale(),
    }
}

#[derive(serde::Serialize, Clone)]
pub struct AppUpdateInfo {
    pub version: String,
    pub notes: Option<String>,
}

/// Update already downloaded and verified, if any (the banner may mount after the event fired).
#[tauri::command]
pub fn get_pending_update() -> Option<AppUpdateInfo> {
    crate::updater::read_pending().map(|p| AppUpdateInfo {
        version: p.version,
        notes: p.notes,
    })
}

/// Installs the pending update and restarts. Running downloads are killed with the old process and
/// resume from their partial files after the restart. Reading, verifying and unpacking the package
/// (up to ~150 MB) runs off the main thread, so the window keeps responding meanwhile.
#[tauri::command]
pub async fn apply_update_now(app: AppHandle) -> Result<(), String> {
    let installed = tauri::async_runtime::spawn_blocking(|| crate::updater::apply_pending(true))
        .await
        .map_err(|e| e.to_string())??;
    if installed {
        app.exit(0);
        Ok(())
    } else {
        Err(tr!(
            "Nenhuma atualização pronta para instalar.",
            "No update ready to install.",
            "No hay ninguna actualización lista para instalar."
        ))
    }
}

/// Opens the author's GitHub profile from the status bar. The URL is fixed here so the webview
/// cannot use this command to open arbitrary targets.
#[tauri::command]
pub fn open_author_profile() -> Result<(), String> {
    open_url_default("https://github.com/aekasota")
}

#[tauri::command]
pub fn classify_url_cmd(url: String) -> Result<Classification, String> {
    classify_url(&url)
}

#[tauri::command]
pub fn extract_urls_cmd(text: String) -> Vec<String> {
    extract_urls_from_text(&text)
}

#[tauri::command]
pub async fn probe(
    state: State<'_, AppState>,
    url: String,
    scope: Option<ProbeScope>,
) -> Result<ProbeResult, crate::errors::JobError> {
    let cls = classify_url(&url).map_err(|msg| crate::errors::JobError {
        code: "invalid_url".to_string(),
        message_pt: msg,
        hint_pt: None,
        action: crate::errors::ErrorAction::None,
        transient: false,
        suggest_impersonate: false,
    })?;
    let (cookies, cookie_lease) = {
        let cfg = state.settings.read();
        prepare_cookie_source(&cls.platform_id, &cfg.accounts)
    };
    let result = state
        .probe
        .probe_url(
            &url,
            scope.unwrap_or(ProbeScope::SingleVideo),
            &state.bins,
            state.limiter.proxy_url(),
            cookies,
        )
        .await;
    drop(cookie_lease);
    result
}

#[tauri::command]
pub fn preview_path_cmd(root_dir: PathBuf, template: String, sample: PathPreviewSample) -> String {
    preview_output_path(&root_dir, &template, &sample)
        .to_string_lossy()
        .into_owned()
}

/// A network drive can take seconds to answer.
#[tauri::command]
pub async fn get_free_disk_space_cmd(path: PathBuf) -> Option<u64> {
    tauri::async_runtime::spawn_blocking(move || free_disk_bytes(&path))
        .await
        .ok()
        .flatten()
}

/// Queue work runs on the blocking pool: as a sync command it would hold the window while SQLite
/// writes, the Library is searched for duplicates or a canceled job's folder is deleted.
async fn off_main<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|_| {
            tr!(
                "A operação foi interrompida. Tente de novo.",
                "The operation was interrupted. Try again.",
                "La operación se interrumpió. Inténtalo de nuevo."
            )
        })?
}

#[tauri::command]
pub async fn enqueue(
    state: State<'_, AppState>,
    mut req: EnqueueRequest,
) -> Result<EnqueueOutcome, String> {
    req.spec.normalize_download();
    state.mobile.validate(&req.delivery)?;
    let (settings, queue) = (state.settings.clone(), state.queue.clone());
    off_main(move || {
        // Remember last choice per platform
        if let Ok(cls) = classify_url(&req.url) {
            let mut cfg = settings.write();
            let mut remembered = req.spec.clone();
            remembered.edits = None;
            cfg.last_spec_by_platform
                .insert(cls.platform_id, remembered);
            let root = req.spec.output_root.clone();
            if !cfg.recent_folders.contains(&root) {
                cfg.recent_folders.insert(0, root);
                cfg.recent_folders.truncate(8);
            }
            let _ = save_settings_to_disk(&cfg);
        }
        queue.enqueue_single(req)
    })
    .await
}

#[tauri::command]
pub async fn enqueue_batch(
    state: State<'_, AppState>,
    urls: Vec<String>,
    spec: DownloadSpec,
    high_priority: bool,
    at: Option<i64>,
    names: Option<Vec<String>>,
    delivery: Option<crate::mobile::Delivery>,
) -> Result<Vec<Job>, String> {
    state.mobile.validate(&delivery)?;
    let mut created = Vec::new();
    if names.as_ref().is_some_and(|v| v.len() != urls.len()) {
        return Err("names".into());
    }
    for (i, u) in urls.into_iter().enumerate() {
        let mut spec = spec.clone();
        if let Some(name) = names.as_ref().and_then(|v| v.get(i)) {
            spec.edits.get_or_insert_with(Default::default).name =
                crate::paths::sanitize_windows_component(name)
                    .chars()
                    .take(120)
                    .collect();
        }
        created.push((
            uuid::Uuid::new_v4(),
            EnqueueRequest {
                at,
                delivery: delivery.clone(),
                url: u,
                title: None,
                channel_or_artist: None,
                thumb_url: None,
                duration_s: None,
                estimated_bytes: None,
                extractor_key: None,
                spec: spec.clone(),
                high_priority,
                force_duplicate: true,
                group_id: None,
                collection_url: None,
                group_title: None,
                playlist_index: None,
            },
        ));
    }
    let queue = state.queue.clone();
    off_main(move || {
        queue
            .enqueue_selection(created, None, true)
            .map(|(_, jobs)| jobs)
    })
    .await
}

#[tauri::command]
pub async fn enqueue_selection(
    state: State<'_, AppState>,
    requests: Vec<EnqueueRequest>,
    reviewed: Option<Vec<usize>>,
    skip_existing: bool,
) -> Result<serde_json::Value, String> {
    if requests.is_empty() || requests.len() > 1000 {
        return Err("size".into());
    }
    let mut prepared = Vec::with_capacity(requests.len());
    for mut req in requests {
        state.mobile.validate(&req.delivery)?;
        req.spec.normalize_download();
        prepared.push((Uuid::new_v4(), req));
    }
    let queue = state.queue.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let (duplicates, jobs) = queue.enqueue_selection(prepared, reviewed, skip_existing)?;
        Ok(serde_json::json!({"duplicates":duplicates,"added":jobs.len()}))
    })
    .await
    .map_err(|_| "worker".to_string())?
}

#[tauri::command]
pub async fn enqueue_playlist(
    state: State<'_, AppState>,
    playlist_title: String,
    platform_url: String,
    items: Vec<PlaylistEntryPreview>,
    spec: DownloadSpec,
    high_priority: bool,
    at: Option<i64>,
    names: Option<Vec<String>>,
    delivery: Option<crate::mobile::Delivery>,
) -> Result<Vec<Job>, String> {
    state.mobile.validate(&delivery)?;
    let queue = state.queue.clone();
    let jobs = off_main(move || {
        queue.enqueue_playlist_items(
            playlist_title,
            platform_url,
            items,
            spec,
            at,
            names,
            delivery,
            high_priority,
        )
    })
    .await?;
    state.queue.cache_covers(&jobs);
    Ok(jobs)
}

/// Off the main thread: copying and serializing hundreds of jobs there held every other
/// command of the window, the settings read included (F9: 112 ms with a 200-link batch).
#[tauri::command]
pub async fn get_queue(state: State<'_, AppState>) -> Result<Vec<Job>, String> {
    let queue = state.queue.clone();
    off_main(move || Ok(queue.public_snapshot())).await
}
#[tauri::command]
pub fn job_log(state: State<'_, AppState>, id: Uuid) -> Vec<String> {
    state.queue.job_log(id)
}

#[tauri::command]
pub async fn pause(state: State<'_, AppState>, id: Uuid) -> Result<(), String> {
    let queue = state.queue.clone();
    off_main(move || queue.try_pause_job(id)).await
}

#[tauri::command]
pub async fn resume(state: State<'_, AppState>, id: Uuid) -> Result<(), String> {
    let queue = state.queue.clone();
    off_main(move || queue.try_resume_job(id)).await
}

#[tauri::command]
pub async fn cancel(state: State<'_, AppState>, id: Uuid) -> Result<(), String> {
    let queue = state.queue.clone();
    off_main(move || queue.try_cancel_job(id)).await
}

#[tauri::command]
pub async fn retry(state: State<'_, AppState>, id: Uuid) -> Result<(), String> {
    let queue = state.queue.clone();
    off_main(move || queue.retry_job(id)).await
}

/// "Try on the CPU" for a job whose GPU video encoder failed.
#[tauri::command]
pub async fn retry_job_on_cpu(state: State<'_, AppState>, id: Uuid) -> Result<(), String> {
    let queue = state.queue.clone();
    off_main(move || queue.retry_job_on_cpu(id)).await
}

#[tauri::command]
pub async fn remove_jobs_cmd(state: State<'_, AppState>, ids: Vec<Uuid>) -> Result<(), String> {
    let queue = state.queue.clone();
    off_main(move || queue.remove_jobs(&ids)).await
}

#[tauri::command]
pub async fn pause_group_cmd(state: State<'_, AppState>, group_id: Uuid) -> Result<(), String> {
    let queue = state.queue.clone();
    off_main(move || queue.pause_group(group_id)).await
}

#[tauri::command]
pub async fn resume_group_cmd(state: State<'_, AppState>, group_id: Uuid) -> Result<(), String> {
    let queue = state.queue.clone();
    off_main(move || queue.resume_group(group_id)).await
}

#[tauri::command]
pub async fn pause_all_cmd(state: State<'_, AppState>) -> Result<(), String> {
    let queue = state.queue.clone();
    off_main(move || queue.pause_all()).await
}

#[tauri::command]
pub async fn resume_all_cmd(state: State<'_, AppState>) -> Result<(), String> {
    let queue = state.queue.clone();
    off_main(move || queue.resume_all()).await
}

#[tauri::command]
pub async fn clear_completed_cmd(state: State<'_, AppState>) -> Result<(), String> {
    let queue = state.queue.clone();
    off_main(move || queue.clear_completed()).await
}

#[tauri::command]
pub async fn reorder(state: State<'_, AppState>, ordered_ids: Vec<Uuid>) -> Result<(), String> {
    let queue = state.queue.clone();
    off_main(move || queue.reorder_jobs(&ordered_ids)).await
}

#[tauri::command]
pub fn set_concurrency(state: State<'_, AppState>, concurrency: usize) -> Result<(), String> {
    {
        let mut cfg = state.settings.write();
        cfg.global_concurrency = concurrency.clamp(1, 6);
        save_settings_to_disk(&cfg)?;
    }
    state.queue.wake_scheduler();
    Ok(())
}

#[tauri::command]
pub fn set_limit(
    state: State<'_, AppState>,
    profile: BandwidthProfile,
    custom_bps: Option<u64>,
) -> Result<LimiterStatsPayload, String> {
    let light_bps = {
        let mut cfg = state.settings.write();
        cfg.bandwidth_profile = profile;
        if let Some(c) = custom_bps {
            cfg.custom_limit_bps = c;
        }
        save_settings_to_disk(&cfg)?;
        cfg.light_limit_bps
    };
    state
        .limiter
        .apply_profile(profile, custom_bps, Some(light_bps));
    let (stats, _) = state.limiter.sample_tick_250ms();
    Ok(stats)
}

#[tauri::command]
pub fn get_gamemode_status(state: State<'_, AppState>) -> GameModeStatus {
    state.gamemode.status()
}

#[tauri::command]
pub fn set_gamemode_override(
    app: AppHandle,
    state: State<'_, AppState>,
    override_mode: GameModeOverride,
) -> Result<GameModeStatus, String> {
    use tauri::Emitter;
    let (auto_en, exes, g_prof, g_bps) = {
        let mut cfg = state.settings.write();
        cfg.game_mode_override = override_mode;
        save_settings_to_disk(&cfg)?;
        (
            cfg.game_mode_auto,
            cfg.game_exe_list.clone(),
            cfg.game_bandwidth_profile,
            cfg.game_custom_limit_bps,
        )
    };
    if let Some(changed) = state.gamemode.poll_step(auto_en, override_mode, &exes) {
        state
            .limiter
            .set_game_mode_active(changed.active, g_prof, g_bps);
        state.queue.wake_scheduler();
        // The detector only announces what it changes itself: the chip, the tray and the other
        // windows learn about this change from the same event.
        let _ = app.emit("gamemode:changed", &changed);
        return Ok(changed);
    }
    Ok(state.gamemode.status())
}

#[tauri::command]
pub async fn list_running_processes_cmd() -> Vec<String> {
    tauri::async_runtime::spawn_blocking(list_running_exe_names)
        .await
        .unwrap_or_default()
}

/// A command saved by an older version is masked again on the way out: passwords, two-factor
/// codes and private query parameters never reach the screen (W2-m1).
fn redact_saved_command(command: &str) -> Option<String> {
    let tokens = crate::args::split_extra_args(command).ok()?;
    let (exe, args) = tokens.split_first()?;
    let args: Vec<std::ffi::OsString> = args.iter().map(Into::into).collect();
    Some(crate::args::format_equivalent_command(
        std::path::Path::new(exe),
        &args,
        true,
    ))
}

#[test]
fn saved_commands_are_masked_again_when_read() {
    let saved = r#""C:\Program Files\Boladão\yt-dlp.exe" -pSEGREDO --twofactor 123456 --password=abc "https://www.youtube.com/watch?v=dQw4w9WgXcQ&token=xyz""#;
    let shown = redact_saved_command(saved).unwrap();
    for secret in ["SEGREDO", "123456", "abc", "token", "xyz"] {
        assert!(!shown.contains(secret), "{secret}: {shown}");
    }
    assert!(shown.contains("watch?v=dQw4w9WgXcQ"), "{shown}");
    assert!(
        shown.starts_with("\"C:\\Program Files\\Boladão\\yt-dlp.exe\""),
        "{shown}"
    );
    assert_eq!(
        redact_saved_command(&shown).as_deref(),
        Some(shown.as_str())
    );
    assert!(redact_saved_command("yt-dlp \"unclosed").is_none());
}

/// The Library lookup reads SQLite: off the main thread (N7).
#[tauri::command]
pub async fn equivalent_command(
    state: State<'_, AppState>,
    job_id: Uuid,
) -> Result<String, String> {
    let (queue, library) = (state.queue.clone(), state.library.clone());
    off_main(move || {
        let saved = queue
            .get_job(job_id)
            .map(|j| j.equivalent_cmd)
            .filter(|c| !c.is_empty())
            .or_else(|| library.get_by_id(job_id).map(|e| e.equivalent_cmd));
        if let Some(shown) = saved.as_deref().and_then(redact_saved_command) {
            return Ok(shown);
        }
        Err(tr!(
            "Comando equivalente ainda não disponível.",
            "Equivalent command not available yet.",
            "El comando equivalente aún no está disponible."
        ))
    })
    .await
}

/// The system's file association and the shell can hold the caller for a while.
#[tauri::command]
pub async fn open_file(state: State<'_, AppState>, path: PathBuf) -> Result<(), String> {
    let (queue, library) = (state.queue.clone(), state.library.clone());
    off_main(move || {
        if !path.is_absolute()
            || !crate::mobile::is_media(&path)
            || !std::fs::symlink_metadata(&path).is_ok_and(|m| m.is_file())
            || !(queue.owns_output(&path)
                || crate::studio::openable(&path)
                || library.owns_path(&path))
        {
            return Err(tr!(
                "Mídia indisponível. Confira a localização na Biblioteca.",
                "Media unavailable. Check its location in the Library.",
                "Medio no disponible. Revisa su ubicación en la Biblioteca."
            ));
        }
        open_file_default(&path)
    })
    .await
}

#[tauri::command]
pub async fn reveal_in_explorer_cmd(path: PathBuf) -> Result<(), String> {
    off_main(move || reveal_in_explorer(&path)).await
}

#[tauri::command]
pub async fn open_data_folder_cmd(which: String) -> Result<(), String> {
    off_main(move || {
        let dir = if which == "local" {
            app_local_dir()
        } else {
            app_config_dir()
        };
        reveal_in_explorer(&dir)
    })
    .await
}

/// Starts a native drag of the file out of the app window into the file manager, a DAW or a
/// video editor. Sync command: it runs on the main thread, as GTK requires on Linux.
#[tauri::command]
pub fn start_file_drag(window: WebviewWindow, path: PathBuf) -> Result<(), String> {
    if !path.exists() {
        return Err(tr!(
            "Arquivo não encontrado para arrastar.",
            "File not found to drag.",
            "No se encontró el archivo para arrastrar."
        ));
    }
    // Use tiny 1x1 valid PNG drag preview icon
    const DRAG_PNG: &[u8] = &[
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F,
        0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0xF8,
        0xCF, 0xC0, 0xF0, 0x1F, 0x00, 0x05, 0x00, 0x01, 0xFF, 0x89, 0x99, 0x3D, 0x1D, 0x00, 0x00,
        0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ];
    let item = drag::DragItem::Files(vec![path]);
    let image = drag::Image::Raw(DRAG_PNG.to_vec());
    // On Linux the drag starts from the GTK window that holds the webview.
    #[cfg(target_os = "linux")]
    let window = window.gtk_window().map_err(|e| e.to_string())?;
    let _ = drag::start_drag(
        &window,
        item,
        image,
        |_res, _pos| {},
        drag::Options::default(),
    );
    Ok(())
}

#[tauri::command]
pub fn get_settings(state: State<'_, AppState>) -> AppSettings {
    state.settings.read().clone()
}

#[tauri::command]
pub fn save_settings(
    app: AppHandle,
    state: State<'_, AppState>,
    settings: serde_json::Map<String, serde_json::Value>,
) -> Result<(), String> {
    let mut current = state.settings.write();
    let mut merged = serde_json::to_value(&*current).map_err(|e| e.to_string())?;
    for (key, value) in settings {
        if key != "daily_peaks" && key != "peak_7d_bps" && merged.get(&key).is_some() {
            merged[key] = value;
        }
    }
    let mut settings: AppSettings = serde_json::from_value(merged).map_err(|e| e.to_string())?;
    settings.global_concurrency = settings.global_concurrency.clamp(1, 6);
    save_settings_to_disk(&settings)?;
    let before = std::mem::replace(&mut *current, settings.clone());
    drop(current);
    settings_applied(&app, &before, &settings);
    state.limiter.apply_profile(
        settings.bandwidth_profile,
        Some(settings.custom_limit_bps),
        Some(settings.light_limit_bps),
    );
    state.queue.wake_scheduler();
    Ok(())
}

/// What a saved change of settings means outside the settings themselves: the language of the
/// native texts and the window's background. Shared by Settings and by restoring a backup.
pub(crate) fn settings_applied(app: &AppHandle, before: &AppSettings, after: &AppSettings) {
    if before.language != after.language {
        crate::i18n::apply(after.language);
        crate::refresh_tray_texts(app);
    }
    if before.theme != after.theme {
        let [r, g, b] = after.theme.background();
        if let Some(window) = app.get_webview_window("main") {
            let _ = window.set_background_color(Some(tauri::window::Color(r, g, b, 255)));
        }
    }
}

#[tauri::command]
pub fn get_presets(state: State<'_, AppState>) -> Vec<Preset> {
    let cfg = state.settings.read();
    let mut all = builtin_presets(&cfg.music_root, &cfg.video_root);
    all.extend(cfg.custom_presets.clone());
    all
}

#[tauri::command]
pub fn save_custom_preset(
    state: State<'_, AppState>,
    name: String,
    description: String,
    spec: DownloadSpec,
) -> Result<Preset, String> {
    let preset = Preset {
        id: format!("custom-{}", Uuid::new_v4().simple()),
        name,
        description,
        builtin: false,
        spec,
    };
    let mut cfg = state.settings.write();
    cfg.custom_presets.push(preset.clone());
    save_settings_to_disk(&cfg)?;
    Ok(preset)
}

#[tauri::command]
pub fn delete_custom_preset(state: State<'_, AppState>, preset_id: String) -> Result<(), String> {
    let mut cfg = state.settings.write();
    cfg.custom_presets.retain(|p| p.id != preset_id);
    save_settings_to_disk(&cfg)
}

// Accounts & Cookies
// IMPORTANT: Must be `async fn` on Windows so WebviewWindowBuilder::build() and cookies_for_url()
// execute off the Win32 main UI thread and never deadlock the WebView2 message pump!
#[tauri::command]
pub async fn login_platform(app: AppHandle, platform_id: String) -> Result<String, String> {
    tokio::task::spawn_blocking(move || open_isolated_login_window(&app, &platform_id))
        .await
        .map_err(|e| {
            tr!(
                "Erro ao abrir a janela de login: {e}",
                "Error opening the sign-in window: {e}",
                "Error al abrir la ventana de inicio de sesión: {e}"
            )
        })?
}

#[tauri::command]
pub async fn finish_login_platform(
    app: AppHandle,
    state: State<'_, AppState>,
    platform_id: String,
) -> Result<ConnectedAccount, String> {
    let acc = tokio::task::spawn_blocking(move || harvest_login_window_cookies(&app, &platform_id))
        .await
        .map_err(|e| {
            tr!(
                "Erro ao ler os cookies: {e}",
                "Error reading cookies: {e}",
                "Error al leer las cookies: {e}"
            )
        })??;
    let mut cfg = state.settings.write();
    cfg.accounts.insert(acc.platform_id.clone(), acc.clone());
    save_settings_to_disk(&cfg)?;
    Ok(acc)
}

/// The account Firefox's cookies stand for. The platform is checked before it becomes a key.
fn firefox_account(platform_id: &str) -> Result<ConnectedAccount, String> {
    let key = crate::cookies::known_key(platform_id)?;
    Ok(ConnectedAccount {
        platform_id: key.to_owned(),
        auth_kind: AccountAuthKind::FirefoxBrowser,
        connected_at: Utc::now(),
        earliest_expiry_ts: None,
        cookie_count: 0,
    })
}

#[test]
fn firefox_cookies_only_for_a_known_platform() {
    assert_eq!(
        firefox_account("youtube_music").unwrap().platform_id,
        "youtube"
    );
    for bad in [
        "",
        "../../settings",
        "C:\\x",
        "youtube/../x",
        "plataforma-inventada",
    ] {
        assert!(firefox_account(bad).is_err(), "{bad}");
    }
}

#[tauri::command]
pub fn connect_firefox_cookies(
    state: State<'_, AppState>,
    platform_id: String,
) -> Result<ConnectedAccount, String> {
    let acc = firefox_account(&platform_id)?;
    let mut cfg = state.settings.write();
    cfg.accounts.insert(acc.platform_id.clone(), acc.clone());
    save_settings_to_disk(&cfg)?;
    Ok(acc)
}

#[tauri::command]
pub async fn import_cookies_file_cmd(
    state: State<'_, AppState>,
    platform_id: String,
    file_path: PathBuf,
) -> Result<ConnectedAccount, String> {
    let acc = off_main(move || import_cookies_txt_file(&platform_id, &file_path)).await?;
    let mut cfg = state.settings.write();
    cfg.accounts.insert(acc.platform_id.clone(), acc.clone());
    save_settings_to_disk(&cfg)?;
    Ok(acc)
}

#[tauri::command]
pub async fn logout_platform(
    app: AppHandle,
    state: State<'_, AppState>,
    platform_id: String,
) -> Result<(), String> {
    let key = if platform_id == "youtube_music" {
        "youtube".to_string()
    } else {
        platform_id
    };
    let key_for_close = key.clone();
    let _ = tokio::task::spawn_blocking(move || {
        logout_account(Some(&app), &key_for_close);
    })
    .await;
    let mut cfg = state.settings.write();
    cfg.accounts.remove(&key);
    save_settings_to_disk(&cfg)
}

/// The files a failed Workshop step kept go to the destination as they are.
#[tauri::command]
pub async fn keep_original(state: State<'_, AppState>, job_id: Uuid) -> Result<(), String> {
    state.queue.clone().keep_original(job_id).await
}

/// The files a failed Workshop step kept are deleted; the job stays failed.
#[tauri::command]
pub async fn discard_original(state: State<'_, AppState>, job_id: Uuid) -> Result<(), String> {
    let queue = state.queue.clone();
    off_main(move || queue.discard_original(job_id)).await
}
#[tauri::command]
pub async fn recover_folder(
    state: State<'_, AppState>,
    id: Uuid,
    folder: PathBuf,
    selection: Option<Vec<Uuid>>,
) -> Result<Vec<(Uuid, String)>, String> {
    let lib = state.library.clone();
    let apply = selection.is_some();
    let matches = tokio::task::spawn_blocking(move || lib.recover_folder(id, folder, selection))
        .await
        .map_err(|_| "task")??;
    if apply {
        for (id, _) in &matches {
            if let Some(entry) = state.library.get_by_id(*id) {
                crate::library::clear_previews(*id);
                state.queue.relink(*id, entry.primary_path);
            }
        }
    }
    Ok(matches)
}
#[tauri::command]
pub async fn owned_items(
    state: State<'_, AppState>,
    urls: Vec<String>,
    spec: Option<DownloadSpec>,
) -> Result<Vec<bool>, String> {
    let intent = spec
        .as_ref()
        .map(|s| crate::queue::intent(s, None))
        .transpose()?;
    if urls.len() > 20000 {
        return Err("size".into());
    }
    let lib = state.library.clone();
    tokio::task::spawn_blocking(move || {
        urls.into_iter()
            .map(|url| {
                crate::classify::normalize_url_for_dedup(&url)
                    .and_then(|k| {
                        lib.find_download(&k, |entry| {
                            intent.as_ref().is_none_or(|key| {
                                crate::queue::intent(&entry.spec, None).is_ok_and(|v| v == *key)
                            })
                        })
                    })
                    .is_some_and(|e| e.file_exists)
            })
            .collect()
    })
    .await
    .map_err(|e| e.to_string())
}
#[tauri::command]
pub async fn refresh_collection(
    state: State<'_, AppState>,
    url: String,
    start: Option<u32>,
) -> Result<crate::probe::CollectionPage, String> {
    let cls = classify_url(&url).map_err(|_| "invalid")?;
    let (cookie, lease) = prepare_cookie_source(&cls.platform_id, &state.settings.read().accounts);
    let result = crate::probe::collection_page(
        &cls,
        start.unwrap_or(1),
        &state.bins,
        state.limiter.proxy_url(),
        cookie,
    )
    .await;
    drop(lease);
    result
}

// Library & Standalone Workshop
#[tauri::command]
pub async fn query_library(
    state: State<'_, AppState>,
    query: LibraryQuery,
) -> Result<Vec<LibraryEntry>, String> {
    let library = state.library.clone();
    tokio::task::spawn_blocking(move || library.query(&query))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn delete_library_entry(
    state: State<'_, AppState>,
    id: Uuid,
    delete_disk_file: bool,
) -> Result<(), String> {
    let library = state.library.clone();
    tokio::task::spawn_blocking(move || library.delete_entry(id, delete_disk_file))
        .await
        .map_err(|_| "task")?
}

#[tauri::command]
pub async fn generate_spectrogram(
    state: State<'_, AppState>,
    id: Uuid,
) -> Result<LibraryEntry, String> {
    let mut entry = state.library.get_by_id(id).ok_or_else(|| {
        tr!(
            "Item não encontrado na Biblioteca.",
            "Item not found in the Library.",
            "Elemento no encontrado en la Biblioteca."
        )
    })?;
    let (spec_url, cutoff) =
        generate_spectrogram_and_cutoff(id, &entry.primary_path, &state.bins).await?;
    entry.spectrogram_url = Some(spec_url);
    entry.details.lossy_cutoff_note = cutoff;
    state.library.insert_or_update(&entry)?;
    Ok(entry)
}

// Custom Op-Art Installer & Uninstaller IPC Commands
#[cfg(windows)]
#[tauri::command]
pub fn get_launch_mode(mode: State<'_, LaunchMode>) -> LaunchMode {
    (*mode).clone()
}

#[cfg(windows)]
#[tauri::command]
pub fn get_installer_defaults() -> InstallerDefaults {
    get_installer_defaults_info()
}

#[cfg(windows)]
#[tauri::command]
pub async fn install_boladao(
    app: AppHandle,
    install_dir: PathBuf,
    create_desktop_shortcut: bool,
    create_start_menu_shortcut: bool,
) -> Result<PathBuf, String> {
    run_install_pipeline(
        app,
        install_dir,
        create_desktop_shortcut,
        create_start_menu_shortcut,
    )
    .await
}

#[cfg(windows)]
#[tauri::command]
pub async fn launch_installed_boladao(
    app: AppHandle,
    installed_exe: PathBuf,
) -> Result<(), String> {
    tokio::task::spawn_blocking(move || launch_installed_app_and_close(&app, &installed_exe))
        .await
        .map_err(|e| e.to_string())?
}

#[cfg(windows)]
#[tauri::command]
pub async fn uninstall_boladao(target_dir: PathBuf, remove_user_data: bool) -> Result<(), String> {
    run_uninstall_pipeline(target_dir, remove_user_data).await
}

#[cfg(windows)]
#[tauri::command]
pub async fn close_uninstaller(app: AppHandle) -> Result<(), String> {
    tokio::task::spawn_blocking(move || close_and_cleanup_temp_uninstaller(&app))
        .await
        .map_err(|e| e.to_string())
}
