// First, so the `tr!` macro is in scope in every module below.
#[macro_use]
pub mod i18n;

pub mod agenda;
pub mod args;
mod backup;
pub mod bins;
pub mod classify;
pub mod cookies;
pub mod errors;
mod follow;
pub mod gamemode;
#[cfg(windows)]
pub mod installer;
pub mod instance;
pub mod ipc;
pub mod job;
pub mod library;
pub mod limiter;
#[cfg(windows)]
mod linkdrop;
mod maintenance;
pub mod mobile;
mod output;
pub mod paths;
#[cfg(target_os = "linux")]
mod playback;
mod power;
pub mod probe;
pub mod queue;
mod remote_preview;
pub mod settings;
pub mod spec;
pub mod studio;
pub mod updater;
pub mod winproc;
pub mod workshop;

use crate::bins::BinManager;
use crate::gamemode::GameModeMonitor;
#[cfg(windows)]
use crate::installer::{detect_launch_mode, ensure_webview2_or_bootstrap, LaunchMode};
use crate::ipc::AppState;
use crate::library::{spectrograms_cache_dir, waveforms_cache_dir, LibraryStore};
use crate::limiter::{BandwidthLimiter, BandwidthProfile};
use crate::paths::{reveal_in_explorer, APP_NAME};
use crate::probe::{thumbs_cache_dir, ProbeService};
use crate::queue::QueueManager;
use crate::settings::{load_or_init_settings, save_settings_to_disk};
use chrono::Utc;
use parking_lot::RwLock;
use std::fs;
use std::sync::Arc;
use std::time::Duration;
use tauri::http::{header, Response, StatusCode};
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::window::Color;
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder, WindowEvent};
use tauri_plugin_notification::NotificationExt;

#[cfg(windows)]
fn run_setup_init() {
    let cfg = load_or_init_settings();
    let _ = fs::create_dir_all(&cfg.music_root);
    let _ = fs::create_dir_all(&cfg.video_root);
    // Over an existing profile the app's first start backs up and migrates the Library.
    installer::create_library_on_new_profile();

    if let Ok(rt) = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        let bins = BinManager::new();
        let _ = rt.block_on(bins.ensure_ready(None, cfg.ytdlp_channel));
    }
}

#[cfg(windows)]
fn run_installer_or_uninstaller_ui(launch_mode: LaunchMode) {
    if !ensure_webview2_or_bootstrap() {
        winproc::show_missing_webview2_dialog();
        return;
    }

    let rt = tokio::runtime::Runtime::new().expect("Falha iniciando runtime Tokio");
    tauri::async_runtime::set(rt.handle().clone());

    let mode_for_setup = launch_mode.clone();
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(launch_mode)
        .setup(move |app| {
            let init_json = serde_json::to_string(&mode_for_setup)
                .unwrap_or_else(|_| "{\"mode\":\"installer\"}".to_string());
            let init_script = format!("window.__BOLADAO_LAUNCH__ = {init_json};");
            let (title, w, h) = match &mode_for_setup {
                LaunchMode::Installer => (
                    tr!("Instalar Boladão", "Install Boladão", "Instalar Boladão"),
                    760.0,
                    548.0,
                ),
                LaunchMode::Uninstaller { .. } => (
                    tr!(
                        "Desinstalar Boladão",
                        "Uninstall Boladão",
                        "Desinstalar Boladão"
                    ),
                    640.0,
                    440.0,
                ),
                LaunchMode::App => (APP_NAME.to_string(), 1120.0, 740.0),
            };

            let [r, g, b] = crate::settings::saved_theme()
                .unwrap_or_default()
                .background();
            let mut window =
                WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
                    .title(title)
                    .inner_size(w, h)
                    .decorations(false)
                    .shadow(true)
                    .resizable(false)
                    .center()
                    .background_color(Color(r, g, b, 255))
                    .on_navigation(own_page)
                    .initialization_script(&init_script);
            // The uninstaller may delete the app's WebView2 profile, so it never runs on it.
            if matches!(mode_for_setup, LaunchMode::Uninstaller { .. }) {
                window = window.data_directory(installer::uninstaller_webview_dir());
            }
            window.build()?;

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            ipc::get_launch_mode,
            ipc::get_system_language,
            ipc::get_installer_defaults,
            ipc::install_boladao,
            ipc::launch_installed_boladao,
            ipc::uninstall_boladao,
            ipc::close_uninstaller,
        ])
        .run(tauri::generate_context!())
        .expect("Erro executando instalador Boladão");
}

pub fn run() {
    // WebKitGTK's DMA-BUF renderer leaves parts of the page unpainted (popovers, sometimes the
    // whole window) with NVIDIA drivers, in virtual machines, under WSL and in the AppImage, which
    // carries its own libraries. The older path paints everywhere. The variable only counts when
    // it is in the environment the process starts with (setting it here is too late inside the
    // AppImage), so the app restarts itself once with it; whoever sets it keeps their choice.
    #[cfg(target_os = "linux")]
    if std::env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").is_none() {
        use std::os::unix::process::CommandExt;
        if let Ok(exe) = std::env::current_exe() {
            // Only returns when the restart fails; the app then goes on without it.
            let err = std::process::Command::new(exe)
                .args(std::env::args_os().skip(1))
                .env("WEBKIT_DISABLE_DMABUF_RENDERER", "1")
                .exec();
            eprintln!("[boladao] Não foi possível reabrir com o renderizador compatível: {err}");
        }
    }

    // Messages shown before the settings load (installer, missing WebView2) follow the system.
    i18n::set(i18n::system());

    // Windows installs itself (the app is its own installer); Linux and macOS use their packages.
    // A local preview never installs, uninstalls or registers itself: it would touch the real
    // install folder, shortcuts and Windows' list of apps.
    #[cfg(windows)]
    {
        let preview = cfg!(feature = "local-preview");
        let refuse =
            || eprintln!("[boladao] Prévia local: instalador e desinstalador desativados.");
        if preview && installer::setup_requested(&std::env::args().collect::<Vec<_>>()) {
            refuse();
            return;
        }
        if std::env::args().any(|arg| arg == "--setup-init") {
            run_setup_init();
            return;
        }

        let launch_mode = detect_launch_mode();
        if !matches!(launch_mode, LaunchMode::App) {
            if preview {
                refuse();
                return;
            }
            run_installer_or_uninstaller_ui(launch_mode);
            return;
        }
    }

    // One Boladão per session: a second launch only brings the open window forward, before it
    // touches the queue database or applies an update.
    instance::wait_for_previous_process();
    let Some(single_instance) = instance::acquire() else {
        eprintln!("[boladao] O Boladão já está aberto; a janela dele foi trazida para a frente.");
        return;
    };
    #[cfg(target_os = "linux")]
    if single_instance.holds_lock() {
        winproc::open_session(&paths::app_local_dir());
    }

    // An update downloaded and verified in the previous session is installed before anything opens.
    #[cfg(not(feature = "local-preview"))]
    updater::cleanup_previous_binary();
    #[cfg(not(feature = "local-preview"))]
    match updater::apply_pending(true) {
        Ok(true) => return,
        Ok(false) => {}
        Err(e) => eprintln!("[boladao] Atualização não aplicada: {e}"),
    }
    #[cfg(windows)]
    {
        #[cfg(not(feature = "local-preview"))]
        installer::sync_registered_version();

        if !ensure_webview2_or_bootstrap() {
            winproc::show_missing_webview2_dialog();
            return;
        }
    }

    // Which version ran before is read before the settings load can create the profile.
    ipc::startup::versions();
    let settings = Arc::new(RwLock::new(load_or_init_settings()));
    i18n::apply(settings.read().language);
    {
        let cfg = settings.read();
        let _ = fs::create_dir_all(&cfg.music_root);
        let _ = fs::create_dir_all(&cfg.video_root);
        // `.boladao-tmp` is cleaned by `QueueManager::open_default`, after the queue is loaded,
        // so partial downloads of interrupted jobs survive a restart.
    }
    cookies::secure_cookie_store();

    let bins = BinManager::new();
    let probe = Arc::new(ProbeService::new());
    let gamemode = GameModeMonitor::new();
    // The databases open even read-only or damaged; only an empty in-memory one failing
    // stops the app.
    let library = match LibraryStore::open_default() {
        Ok(library) => Arc::new(library),
        Err(e) => {
            eprintln!("[boladao] Biblioteca indisponível: {e}");
            return;
        }
    };

    let rt = tokio::runtime::Runtime::new().expect("Falha iniciando runtime Tokio");
    tauri::async_runtime::set(rt.handle().clone());

    // The 7-day peak is the highest of the daily peaks still inside the window.
    let today_peak = {
        let mut cfg = settings.write();
        let today = chrono::Local::now().date_naive();
        cfg.peak_7d_bps = limiter::prune_daily_peaks(&mut cfg.daily_peaks, today);
        cfg.daily_peaks
            .get(&today.to_string())
            .copied()
            .unwrap_or(0)
    };

    let limiter = rt.block_on(async {
        let cfg = settings.read();
        BandwidthLimiter::start(
            cfg.bandwidth_profile,
            cfg.custom_limit_bps,
            cfg.light_limit_bps,
            cfg.peak_7d_bps,
        )
        .await
    });
    limiter.seed_today_peak(today_peak);
    // yt-dlp update checks and downloads go through the bandwidth limiter and Game Mode too.
    bins.set_proxy(limiter.proxy_url());

    let queue = rt.block_on(async {
        QueueManager::open_default(
            bins.clone(),
            limiter.clone(),
            gamemode.clone(),
            library.clone(),
            settings.clone(),
        )
    });
    let queue = match queue {
        Ok(queue) => queue,
        Err(e) => {
            eprintln!("[boladao] Fila indisponível: {e}");
            return;
        }
    };
    ipc::startup::finish();

    let app_state = AppState {
        mobile: mobile::Mobile::default(),
        bins: bins.clone(),
        probe,
        limiter: limiter.clone(),
        gamemode: gamemode.clone(),
        library,
        queue: queue.clone(),
        settings: settings.clone(),
    };

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        // Custom CSP-strict local media protocol (`http://boladaomedia.localhost/{thumb|wave|spec}/<file>`)
        // The player reads up to 2 MiB per range from disk: every answer is made off the main
        // thread, so a slow disk never freezes the window.
        .register_asynchronous_uri_scheme_protocol("boladaomedia", |ctx, request, responder| {
            let main = ctx.webview_label() == "main";
            tauri::async_runtime::spawn_blocking(move || {
                responder.respond(serve_media(main, request))
            });
        })
        .manage(app_state)
        .manage(power::Controller::default())
        .setup(move |app| {
            #[cfg(windows)]
            app.manage(LaunchMode::App);
            let handle = app.handle().clone();

            // The interface learns the system here: macOS keeps its own window buttons on the left.
            #[allow(unused_mut)]
            let mut init_script = format!(
                "window.__BOLADAO_LAUNCH__ = {{\"mode\":\"app\"}}; window.__BOLADAO_OS__ = \"{}\";",
                std::env::consts::OS
            );
            // Where the player reads from: only this window learns it.
            #[cfg(target_os = "linux")]
            if let Some(base) = playback::start() {
                init_script.push_str(&format!(" window.__BOLADAO_PLAY__ = \"{base}\";"));
            }
            // Painted before the interface loads: the saved theme's background, never a flash of
            // another one.
            let (theme, still) = {
                let saved = settings.read();
                (saved.theme, saved.reduce_motion)
            };
            let [r, g, b] = if theme == settings::ThemeId::Nostalgia {
                // This theme opens on a black start-up screen, so the page has to know before it draws.
                init_script.push_str(&format!(" window.__BOLADAO_NOSTALGIA__ = {};", !still));
                if still {
                    theme.background()
                } else {
                    [0, 0, 0]
                }
            } else {
                theme.background()
            };
            let builder =
                WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
                    .title(APP_NAME)
                    .inner_size(1120.0, 740.0)
                    .min_inner_size(920.0, 620.0)
                    .shadow(true)
                    .resizable(true)
                    .center()
                    .background_color(Color(r, g, b, 255))
                    .on_navigation(own_page)
                    .initialization_script(&init_script)
                    // A reloaded interface starts over: the media it was allowed to play is
                    // revoked at once instead of after two hours without use.
                    .on_page_load(|_, payload| {
                        if matches!(payload.event(), tauri::webview::PageLoadEvent::Started) {
                            studio::revoke_all_media();
                        }
                    });
            // Windows and Linux draw the title bar themselves; macOS keeps the native buttons over
            // the app's own top bar.
            #[cfg(not(target_os = "macos"))]
            let builder = builder.decorations(false);
            // WebKitGTK refuses every read of the clipboard without this, "Paste links" included.
            #[cfg(target_os = "linux")]
            let builder = builder.enable_clipboard_access();
            #[cfg(target_os = "macos")]
            let builder = builder
                .title_bar_style(tauri::TitleBarStyle::Overlay)
                .hidden_title(true)
                // Centered on the brand pill (32 px tall, 9 px from the top).
                .traffic_light_position(tauri::LogicalPosition::new(16.0, 19.0));
            #[cfg(all(windows, feature = "local-preview"))]
            let builder = builder
                .data_directory(crate::paths::app_local_dir().join("webview"))
                .title("Boladão · Teste local");
            #[cfg(not(windows))]
            builder.build()?;
            #[cfg(windows)]
            linkdrop::install(&builder.build()?);

            queue.bind_app_handle(handle.clone());

            setup_system_tray(&handle)?;
            power::watch(handle.clone());
            let follows = handle.clone();
            tauri::async_runtime::spawn(async move {
                loop {
                    tokio::time::sleep(std::time::Duration::from_secs(20)).await;
                    let app = follows.clone();
                    let due = tokio::task::spawn_blocking(move || {
                        app.state::<AppState>().queue.due_follows()
                    })
                    .await
                    .unwrap_or_default();
                    // Every due source gets its turn; a check always moves its next one forward.
                    for id in due {
                        let _ = follow::check(follows.clone(), id, false).await;
                    }
                }
            });
            let maintenance = handle.clone();
            tauri::async_runtime::spawn(async move {
                loop {
                    let app = maintenance.clone();
                    let _ = tokio::task::spawn_blocking(move || {
                        mobile::cleanup(&app);
                        maintenance::sweep(&app)
                    })
                    .await;
                    tokio::time::sleep(std::time::Duration::from_secs(1800)).await;
                }
            });

            let handle_instance = handle.clone();
            single_instance.listen(move || show_main_window(&handle_instance));
            #[cfg(unix)]
            tauri::async_runtime::spawn(close_on_signal(handle.clone()));

            // Background 1: Extract embedded binaries on first boot + probe FFmpeg capabilities + weekly silent yt-dlp check
            let bins_boot = bins.clone();
            let settings_boot = settings.clone();
            let handle_boot = handle.clone();
            tauri::async_runtime::spawn(async move {
                let channel = settings_boot.read().ytdlp_channel.clone();
                if let Err(e) = bins_boot
                    .ensure_ready(Some(handle_boot.clone()), channel.clone())
                    .await
                {
                    eprintln!("[boladao] Erro extraindo binários: {e}");
                    return;
                }

                // Silent weekly check for yt-dlp updates
                let need_weekly = settings_boot
                    .read()
                    .last_ytdlp_check
                    .map(|dt| (Utc::now() - dt).num_days() >= 7)
                    .unwrap_or(true);
                if need_weekly {
                    if let Ok(Some(new_ver)) = bins_boot.check_ytdlp_update(&channel).await {
                        let _ = handle_boot.emit("bins:update_available", new_ver);
                    }
                    let mut cfg = settings_boot.write();
                    cfg.last_ytdlp_check = Some(Utc::now());
                    let _ = save_settings_to_disk(&cfg);
                }
            });

            // Background 2: Limiter stats emitter at 4 Hz (250ms) + 7-day peak persistence
            let limiter_bg = limiter.clone();
            let settings_lim = settings.clone();
            let handle_lim = handle.clone();
            tauri::async_runtime::spawn(async move {
                let mut ticker = tokio::time::interval(Duration::from_millis(250));
                let mut day = chrono::Local::now().date_naive();
                let mut last: Option<serde_json::Value> = None;
                let mut sent = std::time::Instant::now();
                loop {
                    ticker.tick().await;
                    let today = chrono::Local::now().date_naive();
                    if today != day {
                        day = today;
                        let mut cfg = settings_lim.write();
                        cfg.peak_7d_bps = limiter::prune_daily_peaks(&mut cfg.daily_peaks, today);
                        limiter_bg.start_new_day(cfg.peak_7d_bps);
                        let _ = save_settings_to_disk(&cfg);
                    }
                    let (stats, new_peak) = limiter_bg.sample_tick_250ms();
                    if let Some(pk) = new_peak {
                        let mut cfg = settings_lim.write();
                        cfg.daily_peaks.insert(today.to_string(), pk);
                        cfg.peak_7d_bps = limiter::prune_daily_peaks(&mut cfg.daily_peaks, today);
                        let _ = save_settings_to_disk(&cfg);
                    }
                    let Ok(next) = serde_json::to_value(&stats) else {
                        continue;
                    };
                    // Idle: nothing changes, so nothing goes out (4 re-renders per second before).
                    if stats_due(last.as_ref(), &next, sent.elapsed()) {
                        let _ = handle_lim.emit("limiter:stats", &next);
                        last = Some(next);
                        sent = std::time::Instant::now();
                    }
                }
            });

            // Background 2b: Boladão self-update through GitHub Releases (shortly after start, then every 6 h)
            let limiter_upd = limiter.clone();
            let handle_upd = handle.clone();
            tauri::async_runtime::spawn(async move {
                if cfg!(feature = "local-preview") {
                    return;
                }
                tokio::time::sleep(Duration::from_secs(20)).await;
                loop {
                    match updater::check_and_download(limiter_upd.proxy_url()).await {
                        Ok(Some(update)) => {
                            let _ = handle_upd.emit(
                                "app:update_ready",
                                ipc::AppUpdateInfo {
                                    version: update.version,
                                    notes: update.notes,
                                },
                            );
                        }
                        Ok(None) => {}
                        Err(e) => eprintln!("[boladao] Verificação de atualização: {e}"),
                    }
                    tokio::time::sleep(Duration::from_secs(6 * 60 * 60)).await;
                }
            });

            // Background 3: Game Mode automatic detector every 2s
            let gm_bg = gamemode.clone();
            let limiter_gm = limiter.clone();
            let queue_gm = queue.clone();
            let settings_gm = settings.clone();
            let handle_gm = handle.clone();
            tauri::async_runtime::spawn(async move {
                let mut ticker = tokio::time::interval(Duration::from_secs(2));
                loop {
                    ticker.tick().await;
                    let (auto_en, ovr, exes, g_prof, g_bps) = {
                        let cfg = settings_gm.read();
                        (
                            cfg.game_mode_auto,
                            cfg.game_mode_override,
                            cfg.game_exe_list.clone(),
                            cfg.game_bandwidth_profile,
                            cfg.game_custom_limit_bps,
                        )
                    };
                    if let Some(changed) = gm_bg.poll_step(auto_en, ovr, &exes) {
                        limiter_gm.set_game_mode_active(changed.active, g_prof, g_bps);
                        queue_gm.wake_scheduler();
                        let _ = handle_gm.emit("gamemode:changed", changed);
                    }
                }
            });

            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() != "main" {
                if let WindowEvent::Destroyed = event {
                    if let Some(plat) = window.label().strip_prefix("login-") {
                        let _ = window
                            .app_handle()
                            .emit("accounts:login_window_closed", plat.to_string());
                    }
                }
                return;
            }
            match event {
                WindowEvent::CloseRequested { api, .. } => {
                    let state = window.state::<AppState>();
                    if state.queue.has_active_jobs() || state.mobile.running() {
                        api.prevent_close();
                        let in_tray = tray_is_shown();
                        let _ = if in_tray {
                            window.hide()
                        } else {
                            window.minimize()
                        };
                        let first_time = {
                            let mut cfg = state.settings.write();
                            if !cfg.tray_notice_shown {
                                cfg.tray_notice_shown = true;
                                let _ = save_settings_to_disk(&cfg);
                                true
                            } else {
                                false
                            }
                        };
                        if first_time {
                            let body = if in_tray {
                                tr!(
                                    "O Boladão continua ativo na bandeja do sistema.",
                                    "Boladão is still running in the system tray.",
                                    "Boladão sigue en la bandeja del sistema."
                                )
                            } else {
                                tr!(
                                    "O Boladão continua ativo, com a janela minimizada.",
                                    "Boladão is still running, with its window minimized.",
                                    "Boladão sigue activo, con la ventana minimizada."
                                )
                            };
                            let _ = window
                                .app_handle()
                                .notification()
                                .builder()
                                .title(APP_NAME)
                                .body(body)
                                .show();
                        }
                    }
                }
                WindowEvent::Destroyed => {
                    window.app_handle().exit(0);
                }
                _ => {}
            }
        })
        .invoke_handler(tauri::generate_handler![
            #[cfg(windows)]
            ipc::get_launch_mode,
            ipc::get_system_language,
            #[cfg(windows)]
            ipc::get_installer_defaults,
            #[cfg(windows)]
            ipc::install_boladao,
            #[cfg(windows)]
            ipc::launch_installed_boladao,
            #[cfg(windows)]
            ipc::uninstall_boladao,
            #[cfg(windows)]
            ipc::close_uninstaller,
            mobile::mobile_action,
            ipc::startup::app_versions,
            ipc::keep_original,
            ipc::discard_original,
            ipc::startup::startup_status,
            ipc::get_bins_status,
            ipc::run_ytdlp_diagnostic,
            ipc::list_supported_sites,
            ipc::check_ytdlp_update,
            ipc::update_ytdlp,
            ipc::rollback_ytdlp,
            ipc::get_pending_update,
            ipc::apply_update_now,
            updater::get_update_blocker,
            ipc::open_author_profile,
            ipc::classify_url_cmd,
            ipc::extract_urls_cmd,
            ipc::probe,
            ipc::preview_path_cmd,
            ipc::get_free_disk_space_cmd,
            ipc::enqueue,
            ipc::enqueue_batch,
            ipc::enqueue_selection,
            ipc::enqueue_playlist,
            ipc::get_queue,
            ipc::job_log,
            ipc::pause,
            ipc::resume,
            ipc::cancel,
            ipc::retry,
            ipc::retry_job_on_cpu,
            ipc::remove_jobs_cmd,
            ipc::pause_group_cmd,
            ipc::resume_group_cmd,
            ipc::pause_all_cmd,
            ipc::resume_all_cmd,
            ipc::clear_completed_cmd,
            ipc::reorder,
            ipc::set_concurrency,
            ipc::set_limit,
            ipc::get_gamemode_status,
            ipc::set_gamemode_override,
            ipc::list_running_processes_cmd,
            ipc::equivalent_command,
            ipc::open_file,
            ipc::reveal_in_explorer_cmd,
            ipc::open_data_folder_cmd,
            ipc::start_file_drag,
            ipc::get_settings,
            ipc::save_settings,
            ipc::get_presets,
            ipc::save_custom_preset,
            ipc::delete_custom_preset,
            ipc::login_platform,
            ipc::finish_login_platform,
            ipc::connect_firefox_cookies,
            ipc::import_cookies_file_cmd,
            ipc::logout_platform,
            ipc::query_library,
            maintenance::test_youtube,
            maintenance::cache_usage,
            maintenance::temporary_usage,
            maintenance::diagnostic_report,
            maintenance::record_ui_error,
            ipc::recover_folder,
            ipc::owned_items,
            follow::follow_summaries,
            follow::follow_page,
            follow::review_follow,
            follow::patch_follow,
            follow::follow_history,
            follow::check_follow,
            ipc::refresh_collection,
            backup::portable_settings,
            backup::inspect_backup,
            ipc::delete_library_entry,
            mobile::exchange::share_sizes,
            mobile::exchange::receive_default,
            mobile::exchange::exchange_action,
            mobile::exchange::resolve_link,
            mobile::conversations::phone_conversations,
            mobile::conversations::phone_conversation,
            mobile::conversations::rename_phone,
            mobile::conversations::forget_phone,
            mobile::conversations::mark_phone_read,
            mobile::conversations::phone_history_state,
            remote_preview::remote_sample,
            remote_preview::cancel_sample,
            power::power_simulated,
            power::arm_power,
            power::tick_power,
            agenda::wait_reasons,
            agenda::start_once,
            workshop::speech_model,
            studio::cover_preview,
            studio::compatible_media,
            studio::describe_plans,
            output::preview_download,
            args::parse_extra_args,
            studio::wave_preview,
            studio::cancel_wave,
            studio::gif_preview,
            studio::revoke_media,
            studio::revoke_all_media,
            studio::inspect_media,
            studio::queue_media,
            studio::schedule_job,
            studio::relink_media,
            ipc::generate_spectrogram,
        ])
        .build(tauri::generate_context!())
        .expect("Erro executando aplicação Tauri")
        .run(|_app, _event| {
            if matches!(_event, tauri::RunEvent::Exit) {
                _app.state::<AppState>().mobile.stop();
                _app.state::<AppState>().queue.stop_workers();
            }
            // macOS: clicking the Dock icon brings back the window hidden in the menu bar.
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Reopen { .. } = _event {
                show_main_window(_app);
            }
        });
}

/// `limiter:stats` goes out when something changed; the same values again only after 5 s, so a
/// page that reloaded (its store starts at zero) catches up without a 4 Hz stream while idle.
fn stats_due(last: Option<&serde_json::Value>, next: &serde_json::Value, since: Duration) -> bool {
    last != Some(next) || since >= Duration::from_secs(5)
}

/// Cached media names as the app generates them: a SHA-256 hex or a UUID, plus `.img` or `.png`.
/// Answers `boladaomedia` (`http://boladaomedia.localhost/{play|thumb|wave|spec}/<file>`).
fn serve_media(main: bool, request: tauri::http::Request<Vec<u8>>) -> Response<Vec<u8>> {
    // Tauri serves custom protocols to every webview, including the login windows, which
    // load the platforms' own pages and their third-party scripts. Only the app reads media.
    if !main {
        return Response::builder()
            .status(StatusCode::FORBIDDEN)
            .body(Vec::new())
            .unwrap();
    }

    let path = request.uri().path().trim_start_matches('/');
    let mut parts = path.splitn(2, '/');
    let kind = parts.next().unwrap_or("");
    let fname = parts.next().unwrap_or("");

    let asked = request.headers().get(header::ORIGIN);
    let asked = asked.and_then(|o| o.to_str().ok());
    if kind == "play" {
        let mut response = studio::play(&request, fname)
            .unwrap_or_else(|| Response::builder().status(404).body(Vec::new()).unwrap());
        // The app's own page reads the sound it plays (the visualizer), and nobody else.
        response.headers_mut().insert(
            header::ACCESS_CONTROL_ALLOW_ORIGIN,
            header::HeaderValue::from_static(own_origin(asked)),
        );
        return response;
    }
    // Only names the app generates itself, which also rules out traversal (`..`, `/`, `\`)
    // and drive-relative names such as `C:arquivo`.
    if !is_media_cache_name(fname) {
        return Response::builder()
            .status(StatusCode::BAD_REQUEST)
            .body(Vec::new())
            .unwrap();
    }

    let file_path = match kind {
        "thumb" => thumbs_cache_dir().join(fname),
        "wave" => waveforms_cache_dir().join(fname),
        "spec" => spectrograms_cache_dir().join(fname),
        _ => {
            return Response::builder()
                .status(StatusCode::NOT_FOUND)
                .body(Vec::new())
                .unwrap()
        }
    };

    let Ok(bytes) = fs::read(&file_path) else {
        return Response::builder()
            .status(StatusCode::NOT_FOUND)
            .body(Vec::new())
            .unwrap();
    };

    cached_response(kind, asked, bytes)
}

/// A cached image of `kind`. The interface paints a waveform as a mask, and a browser takes a
/// mask from another address only when that address names the page: `wave` names the app's own
/// page and nobody else. Thumbnails and spectrograms are plain images and name no one.
fn cached_response(kind: &str, asked: Option<&str>, bytes: Vec<u8>) -> Response<Vec<u8>> {
    let mut response = media_response(bytes);
    if kind == "wave" {
        response.headers_mut().insert(
            header::ACCESS_CONTROL_ALLOW_ORIGIN,
            header::HeaderValue::from_static(own_origin(asked)),
        );
    }
    response
}

const VITE: &str = "http://localhost:1420";

/// The origin of the app's own page. With `tauri dev` the page comes from Vite.
fn own_origin(asked: Option<&str>) -> &'static str {
    if cfg!(debug_assertions) && asked == Some(VITE) {
        VITE
    } else if cfg!(windows) {
        "http://tauri.localhost"
    } else {
        "tauri://localhost"
    }
}

/// Where the main window may go: the app's own page. A site opened in it, such as a link dropped
/// where nothing takes it, would replace the whole app.
fn own_page(url: &tauri::Url) -> bool {
    let at = |origin: &str| {
        let rest = url.as_str().strip_prefix(origin);
        rest.is_some_and(|rest| rest.is_empty() || rest.starts_with(['/', '?', '#']))
    };
    at(own_origin(None)) || at(own_origin(Some(VITE))) || url.as_str() == "about:blank"
}

/// The type comes from the bytes (thumbnails are often WebP or PNG), anything
/// that is not an image is refused, and no other origin may read these private previews
/// (the app's own page reads the waveforms: `own_origin`).
/// `no-cache`: a preview redone in the Workshop shows at once.
fn media_response(bytes: Vec<u8>) -> Response<Vec<u8>> {
    let Some(mime) = mobile::image_type(&bytes) else {
        return Response::builder()
            .status(StatusCode::UNSUPPORTED_MEDIA_TYPE)
            .body(Vec::new())
            .unwrap();
    };

    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, mime)
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
        // F11-7: an image, never a document that could run in the IPC's local origin.
        .header(
            header::CONTENT_SECURITY_POLICY,
            "default-src 'none'; sandbox",
        )
        .header(header::CACHE_CONTROL, "private, no-cache")
        .body(bytes)
        .unwrap()
}

fn is_media_cache_name(name: &str) -> bool {
    let Some((stem, ext)) = name.rsplit_once('.') else {
        return false;
    };
    matches!(ext, "img" | "png")
        && !stem.is_empty()
        && stem.len() <= 64
        && stem.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')
}

/// Tray menu entries, kept so their labels can follow a language change.
struct TrayItems(Vec<MenuItem<tauri::Wry>>);

fn tray_label(id: &str) -> String {
    match id {
        "show" => tr!("Abrir Boladão", "Open Boladão", "Abrir Boladão"),
        "pause_all" => tr!("Pausar tudo", "Pause all", "Pausar todo"),
        "resume_all" => tr!("Retomar tudo", "Resume all", "Reanudar todo"),
        "bw_unlimited" => tr!(
            "Banda: Sem limite (∞)",
            "Bandwidth: Unlimited (∞)",
            "Ancho de banda: Sin límite (∞)"
        ),
        "bw_balanced" => tr!(
            "Banda: Equilibrado (60%)",
            "Bandwidth: Balanced (60%)",
            "Ancho de banda: Equilibrado (60%)"
        ),
        "bw_light" => tr!(
            "Banda: Leve (2 MB/s)",
            "Bandwidth: Light (2 MB/s)",
            "Ancho de banda: Ligero (2 MB/s)"
        ),
        "open_folder" => tr!(
            "Abrir pasta de vídeos",
            "Open videos folder",
            "Abrir carpeta de videos"
        ),
        "mobile_stop" => tr!(
            "Encerrar conexão com os celulares",
            "Close phone connections",
            "Cerrar la conexión con los teléfonos"
        ),
        "power_cancel" => tr!(
            "Cancelar ação de energia",
            "Cancel power action",
            "Cancelar acción de energía"
        ),
        "quit" => tr!("Sair", "Quit", "Salir"),
        _ => String::new(),
    }
}

/// Rewrites the tray labels in the current language.
pub fn refresh_tray_texts(app: &AppHandle) {
    if let Some(items) = app.try_state::<TrayItems>() {
        for item in &items.0 {
            let _ = item.set_text(tray_label(item.id().as_ref()));
        }
    }
}

/// Ctrl+C in a terminal, `kill` and the end of the session close the app as "Quit" does: the
/// downloads stop, stay in the queue and leave nothing running behind.
#[cfg(unix)]
async fn close_on_signal(app: AppHandle) {
    use tokio::signal::unix::{signal, SignalKind};
    // A signal whoever started the app chose to ignore (`nohup`) stays ignored.
    let ignored = |kind: SignalKind| {
        // SAFETY: a query; the current action is written to a valid structure.
        unsafe {
            let mut now: libc::sigaction = std::mem::zeroed();
            libc::sigaction(kind.as_raw_value(), std::ptr::null(), &mut now) == 0
                && now.sa_sigaction == libc::SIG_IGN
        }
    };
    let waits: Vec<_> = [
        SignalKind::terminate(),
        SignalKind::interrupt(),
        SignalKind::hangup(),
    ]
    .into_iter()
    .filter(|kind| !ignored(*kind))
    .filter_map(|kind| signal(kind).ok())
    .map(|mut arrived| {
        Box::pin(async move {
            arrived.recv().await;
        })
    })
    .collect();
    if waits.is_empty() {
        return;
    }
    futures_util::future::select_all(waits).await;
    app.exit(0);
    // A window that no longer answers does not hold the end of the session.
    tokio::time::sleep(Duration::from_secs(10)).await;
    std::process::exit(1);
}

/// The library that draws the tray icon on Linux, loaded only when the icon is made. Not every
/// system has it, and without it the app opens all the same, only with no icon.
#[cfg(target_os = "linux")]
fn tray_library() -> bool {
    [
        c"libayatana-appindicator3.so.1",
        c"libappindicator3.so.1",
        c"libayatana-appindicator3.so",
        c"libappindicator3.so",
    ]
    .iter()
    // SAFETY: a valid C string; the library stays loaded, as the tray icon needs it.
    .any(|name| unsafe { !libc::dlopen(name.as_ptr(), libc::RTLD_LAZY).is_null() })
}

/// Whether the desktop shows the tray icon. GNOME does not without an extension, and a window
/// hidden there would leave the owner with nothing to click. Without a way to ask, yes.
#[cfg(target_os = "linux")]
fn tray_is_shown() -> bool {
    if !tray_library() {
        return false;
    }
    paths::system_command("dbus-send")
        .args([
            "--session",
            "--print-reply",
            "--reply-timeout=1000",
            "--dest=org.kde.StatusNotifierWatcher",
            "/StatusNotifierWatcher",
            "org.freedesktop.DBus.Properties.Get",
            "string:org.kde.StatusNotifierWatcher",
            "string:IsStatusNotifierHostRegistered",
        ])
        .output()
        .map_or(true, |reply| {
            String::from_utf8_lossy(&reply.stdout).contains("boolean true")
        })
}
#[cfg(not(target_os = "linux"))]
fn tray_is_shown() -> bool {
    true
}

/// Brings the main window back from the tray (or from minimized) and gives it focus.
fn show_main_window(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

fn setup_system_tray(app: &AppHandle) -> tauri::Result<()> {
    #[cfg(target_os = "linux")]
    if !tray_library() {
        eprintln!("[boladao] Sem ícone na bandeja: falta a biblioteca libayatana-appindicator3.");
        return Ok(());
    }
    let item = |id: &str| MenuItem::with_id(app, id, tray_label(id), true, None::<&str>);
    let show_i = item("show")?;
    let sep1 = PredefinedMenuItem::separator(app)?;
    let pause_i = item("pause_all")?;
    let resume_i = item("resume_all")?;
    let sep2 = PredefinedMenuItem::separator(app)?;
    let bw_inf = item("bw_unlimited")?;
    let bw_bal = item("bw_balanced")?;
    let bw_light = item("bw_light")?;
    let sep3 = PredefinedMenuItem::separator(app)?;
    let open_dir = item("open_folder")?;
    let stop_i = item("mobile_stop")?;
    stop_i.set_enabled(false)?;
    let power_i = item("power_cancel")?;
    power_i.set_enabled(false)?;
    let quit_i = item("quit")?;
    app.manage(TrayItems(vec![
        show_i.clone(),
        pause_i.clone(),
        resume_i.clone(),
        bw_inf.clone(),
        bw_bal.clone(),
        bw_light.clone(),
        open_dir.clone(),
        stop_i.clone(),
        power_i.clone(),
        quit_i.clone(),
    ]));

    let menu = Menu::with_items(
        app,
        &[
            &show_i, &sep1, &pause_i, &resume_i, &sep2, &bw_inf, &bw_bal, &bw_light, &sep3,
            &open_dir, &stop_i, &power_i, &quit_i,
        ],
    )?;

    let mut builder = TrayIconBuilder::new()
        .menu(&menu)
        .tooltip(APP_NAME)
        // macOS opens menu bar menus with a plain click; Windows keeps the click for the window.
        .show_menu_on_left_click(cfg!(target_os = "macos"))
        .on_menu_event(|app, event| {
            let state = app.state::<AppState>();
            match event.id.as_ref() {
                "show" => show_main_window(app),
                "power_cancel" => power::cancel(app),
                // Off the main thread; a failure is reported by the queue's storage event.
                "pause_all" => {
                    let queue = state.queue.clone();
                    tauri::async_runtime::spawn_blocking(move || queue.pause_all());
                }
                "resume_all" => {
                    let queue = state.queue.clone();
                    tauri::async_runtime::spawn_blocking(move || queue.resume_all());
                }
                "bw_unlimited" => {
                    state
                        .limiter
                        .apply_profile(BandwidthProfile::Unlimited, None, None);
                }
                "bw_balanced" => {
                    state
                        .limiter
                        .apply_profile(BandwidthProfile::Balanced, None, None);
                }
                "bw_light" => {
                    state
                        .limiter
                        .apply_profile(BandwidthProfile::Light, None, None);
                }
                "open_folder" => {
                    let root = state.settings.read().video_root.clone();
                    let _ = fs::create_dir_all(&root);
                    let _ = reveal_in_explorer(&root);
                }
                // Nothing is paused on the way out: the running processes are stopped, and
                // on the next start active items go back to the queue and resume their `.part`
                // files, while queued ones simply stay queued.
                "mobile_stop" | "quit" if state.mobile.busy() => {
                    use tauri_plugin_dialog::{DialogExt, MessageDialogButtons};
                    let quit = event.id.as_ref() == "quit";
                    let handle = app.clone();
                    app.dialog()
                        .message(tr!(
                            "Interromper as transferências com os celulares?",
                            "Stop the phone transfers?",
                            "¿Interrumpir las transferencias con los teléfonos?"
                        ))
                        .buttons(MessageDialogButtons::OkCancel)
                        .show(move |ok| {
                            if ok {
                                handle.state::<AppState>().mobile.stop();
                                if quit {
                                    handle.exit(0)
                                }
                            }
                        });
                }
                "mobile_stop" => state.mobile.stop(),
                "quit" => app.exit(0),
                _ => {}
            }
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main_window(tray.app_handle());
            }
        });

    if let Some(icon) = app.default_window_icon().cloned() {
        builder = builder.icon(icon);
    }

    builder.build(app)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{is_media_cache_name, own_origin, own_page, stats_due};
    use std::time::Duration;

    #[test]
    fn bandwidth_stats_rest_while_nothing_changes() {
        let idle = serde_json::json!({"current_bps": 0, "sparkline_60s": [0, 0]});
        let busy = serde_json::json!({"current_bps": 512, "sparkline_60s": [0, 512]});
        let tick = Duration::from_millis(250);
        assert!(!stats_due(Some(&idle), &idle, tick), "idle: no 4 Hz stream");
        assert!(
            stats_due(Some(&idle), &idle, Duration::from_secs(5)),
            "heartbeat"
        );
        assert!(stats_due(Some(&idle), &busy, tick));
        assert!(stats_due(None, &idle, tick));
    }

    #[test]
    fn cached_media_is_an_image_in_a_sandbox() {
        // Type from the bytes, a sandbox CSP, and no other origin.
        let png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        let r = super::media_response(png);
        assert_eq!(r.status(), 200);
        let h = r.headers();
        assert_eq!(h["content-type"], "image/png");
        assert_eq!(h["content-security-policy"], "default-src 'none'; sandbox");
        assert_eq!(h["x-content-type-options"], "nosniff");
        assert_eq!(h["cache-control"], "private, no-cache");
        assert!(h.get("access-control-allow-origin").is_none());
        let page = super::media_response(b"<html><script>alert(1)</script>".to_vec());
        assert_eq!(page.status(), 415, "what is not an image is refused");
        assert!(page.body().is_empty());
    }

    #[test]
    fn a_waveform_is_readable_by_the_apps_own_page_and_no_other() {
        let page = if cfg!(windows) {
            "http://tauri.localhost"
        } else {
            "tauri://localhost"
        };
        for asked in [None, Some("null"), Some("https://site.example"), Some(page)] {
            assert_eq!(own_origin(asked), page, "{asked:?}");
        }
        // Tests are a debug build, where `tauri dev` serves the page.
        assert_eq!(
            own_origin(Some("http://localhost:1420")),
            "http://localhost:1420"
        );
        assert_eq!(own_origin(Some("http://localhost:1421")), page);

        // Only a waveform names an origin.
        let png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";
        for kind in ["wave", "thumb", "spec"] {
            let answer = super::cached_response(kind, Some(page), png.to_vec());
            assert_eq!(answer.status(), 200, "{kind}");
            let named = answer.headers().get("access-control-allow-origin");
            let wanted = (kind == "wave").then_some(page);
            assert_eq!(named.and_then(|v| v.to_str().ok()), wanted, "{kind}");
        }
    }

    #[test]
    fn the_window_never_leaves_the_apps_own_page() {
        let goes = |url: &str| own_page(&url.parse().unwrap());
        let page = own_origin(None);
        for own in [
            page,
            &format!("{page}/"),
            &format!("{page}/index.html?a#b"),
            "http://localhost:1420/",
            "about:blank",
        ] {
            assert!(goes(own), "{own}");
        }
        for other in [
            "https://www.youtube.com/watch?v=1",
            "http://tauri.localhost.site.example/",
            "http://tauri.localhost@site.example/",
            "http://localhost:14200/",
            "file:///C:/Windows/win.ini",
            "data:text/html,x",
            "javascript:alert(1)",
        ] {
            assert!(!goes(other), "{other}");
        }
    }

    #[test]
    fn media_protocol_serves_only_names_the_app_generates() {
        assert!(is_media_cache_name(&format!("{}.img", "a1".repeat(32))));
        assert!(is_media_cache_name(
            "0f8fad5b-d9cb-469f-a165-70867728950e.png"
        ));

        let too_long = format!("{}.img", "a".repeat(65));
        for bad in [
            "",
            ".png",
            "C:segredo.png",
            "D:a.png",
            "..\\settings.json",
            "a/b.png",
            "%2e%2e.png",
            "abc.exe",
            "abc.png:fluxo",
            "abc",
            too_long.as_str(),
        ] {
            assert!(!is_media_cache_name(bad), "{bad:?} não pode ser servido");
        }
    }
}
