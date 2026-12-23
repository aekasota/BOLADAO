use crate::bins::BinManager;
use crate::library::LibraryStore;
use crate::paths::{
    app_config_dir, app_local_dir, default_install_dir, default_music_root, default_video_root,
    desktop_dir, start_menu_programs_dir, APP_NAME,
};
use crate::settings::load_or_init_settings;
use crate::winproc::CREATE_NO_WINDOW_FLAG;
use serde::{Deserialize, Serialize};
use std::env;
use std::fs::{self, File};
use std::io::{BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Emitter};
use uuid::Uuid;

pub const INSTALLER_MAGIC: &[u8; 16] = b"BOLADAO_INSTALL!";

static EMBEDDED_WEBVIEW2_SETUP: &[u8] =
    include_bytes!("../../../vendor/bin/webview2/MicrosoftEdgeWebview2Setup.exe");

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum LaunchMode {
    App,
    Installer,
    Uninstaller { target_dir: PathBuf },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstallerDefaults {
    pub default_install_dir: PathBuf,
    pub already_installed: bool,
    pub app_version: String,
    pub music_dir: PathBuf,
    pub video_dir: PathBuf,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstallerProgressPayload {
    pub pct: f32,
    pub stage: String,
    pub done: bool,
    pub installed_exe: Option<PathBuf>,
    pub error: Option<String>,
}

pub fn has_installer_magic(exe_path: &Path) -> bool {
    let Ok(mut f) = File::open(exe_path) else {
        return false;
    };
    let Ok(len) = f.metadata().map(|m| m.len()) else {
        return false;
    };
    if len < 16 {
        return false;
    }
    if f.seek(SeekFrom::End(-16)).is_err() {
        return false;
    }
    let mut tail = [0u8; 16];
    if f.read_exact(&mut tail).is_err() {
        return false;
    }
    &tail == INSTALLER_MAGIC
}

pub fn detect_launch_mode() -> LaunchMode {
    let args: Vec<String> = env::args().collect();

    // Step 2 of self-uninstall: running from %TEMP% with target install folder argument
    if let Some(pos) = args.iter().position(|a| a == "--uninstall-from-temp") {
        let target = args
            .get(pos + 1)
            .map(PathBuf::from)
            .unwrap_or_else(default_install_dir);
        return LaunchMode::Uninstaller { target_dir: target };
    }

    // Step 1 of self-uninstall: copy self to %TEMP% so <InstallDir>\Boladão.exe is unlocked, then relaunch
    if args.iter().any(|a| a == "--uninstall") {
        if let Ok(cur_exe) = env::current_exe() {
            let install_dir = cur_exe
                .parent()
                .map(Path::to_path_buf)
                .unwrap_or_else(default_install_dir);
            let temp_exe =
                env::temp_dir().join(format!("Boladao-Uninstall-{}.exe", Uuid::new_v4().simple()));
            if copy_clean_executable(&cur_exe, &temp_exe).is_ok() {
                #[cfg(windows)]
                {
                    use std::os::windows::process::CommandExt;
                    let _ = std::process::Command::new(&temp_exe)
                        .arg("--uninstall-from-temp")
                        .arg(&install_dir)
                        .creation_flags(CREATE_NO_WINDOW_FLAG)
                        .spawn();
                    std::process::exit(0);
                }
            }
            return LaunchMode::Uninstaller {
                target_dir: install_dir,
            };
        }
    }

    if args.iter().any(|a| a == "--installer") {
        return LaunchMode::Installer;
    }

    if let Ok(cur_exe) = env::current_exe() {
        if has_installer_magic(&cur_exe) {
            return LaunchMode::Installer;
        }
        if let Some(stem) = cur_exe.file_stem().and_then(|s| s.to_str()) {
            let lower = stem.to_lowercase();
            if (lower.contains("instal") || lower.contains("setup")) && !lower.contains("uninstal")
            {
                return LaunchMode::Installer;
            }
        }
    }

    LaunchMode::App
}

/// Ensures Microsoft Edge WebView2 Runtime is installed; if missing, extracts and runs the embedded official bootstrapper silently.
pub fn ensure_webview2_or_bootstrap() -> bool {
    if crate::winproc::ensure_webview2_installed() {
        return true;
    }

    let bootstrapper_path = env::temp_dir().join("Boladao-WebView2Setup.exe");
    if fs::write(&bootstrapper_path, EMBEDDED_WEBVIEW2_SETUP).is_ok() {
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            let _ = std::process::Command::new(&bootstrapper_path)
                .args(["/silent", "/install"])
                .creation_flags(CREATE_NO_WINDOW_FLAG)
                .status();
        }
        let _ = fs::remove_file(&bootstrapper_path);
    }

    crate::winproc::ensure_webview2_installed()
}

/// Copies `src_exe` to `dst_exe`, stripping the 16-byte `BOLADAO_INSTALL!` trailer if present so the installed binary opens in normal App mode.
pub fn copy_clean_executable(src_exe: &Path, dst_exe: &Path) -> Result<(), String> {
    let meta = fs::metadata(src_exe).map_err(|e| {
        tr!(
            "Erro ao ler o executável: {e}",
            "Error reading the executable: {e}",
            "Error al leer el ejecutable: {e}"
        )
    })?;
    let copy_len = if has_installer_magic(src_exe) {
        meta.len().saturating_sub(16)
    } else {
        meta.len()
    };

    if let Some(parent) = dst_exe.parent() {
        fs::create_dir_all(parent).map_err(|e| {
            let dir = parent.display();
            tr!(
                "Erro ao criar a pasta {dir}: {e}",
                "Error creating folder {dir}: {e}",
                "Error al crear la carpeta {dir}: {e}"
            )
        })?;
    }

    let tmp_dst = dst_exe.with_extension("exe.installing");
    {
        let src_file = File::open(src_exe).map_err(|e| {
            tr!(
                "Erro ao abrir a origem: {e}",
                "Error opening the source: {e}",
                "Error al abrir el origen: {e}"
            )
        })?;
        let dst_file = File::create(&tmp_dst).map_err(|e| {
            let path = tmp_dst.display();
            tr!(
                "Erro ao criar {path}: {e}",
                "Error creating {path}: {e}",
                "Error al crear {path}: {e}"
            )
        })?;
        let mut reader = BufReader::with_capacity(512 * 1024, src_file.take(copy_len));
        let mut writer = BufWriter::with_capacity(512 * 1024, dst_file);
        std::io::copy(&mut reader, &mut writer).map_err(|e| {
            tr!(
                "Erro ao copiar o executável: {e}",
                "Error copying the binary: {e}",
                "Error al copiar el binario: {e}"
            )
        })?;
        writer.flush().map_err(|e| {
            tr!(
                "Erro ao gravar o executável no disco: {e}",
                "Error writing the binary to disk: {e}",
                "Error al escribir el binario en el disco: {e}"
            )
        })?;
    }

    fs::rename(&tmp_dst, dst_exe).map_err(|e| {
        let _ = fs::remove_file(&tmp_dst);
        let path = dst_exe.display();
        tr!(
            "Não foi possível atualizar {path} (feche o Boladão se estiver aberto): {e}",
            "Couldn't update {path} (close Boladão if it is open): {e}",
            "No se pudo actualizar {path} (cierra Boladão si está abierto): {e}"
        )
    })
}

/// Whether two paths name the same file. Windows ignores case, and a path may come with `.`
/// segments or the `\\?\` prefix.
fn same_file_path(a: &Path, b: &Path) -> bool {
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => {
            let plain = |p: &Path| {
                p.to_string_lossy()
                    .trim_end_matches(['\\', '/'])
                    .to_lowercase()
            };
            plain(a) == plain(b)
        }
    }
}

/// Closes the processes running from `exe` and waits for them to exit. Matching by full path,
/// never by image name, spares this process and any other copy of the Boladão: a portable one, a
/// preview, a build in another folder.
fn close_instances_running(exe: &Path) {
    #[cfg(windows)]
    unsafe {
        use std::os::windows::ffi::OsStringExt;
        use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
        use windows_sys::Win32::System::Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
            TH32CS_SNAPPROCESS,
        };
        use windows_sys::Win32::System::Threading::{
            OpenProcess, QueryFullProcessImageNameW, TerminateProcess, WaitForSingleObject,
            PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
            PROCESS_TERMINATE,
        };

        let Some(name) = exe.file_name().map(|n| n.to_string_lossy().to_lowercase()) else {
            return;
        };
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE || snap.is_null() {
            return;
        }
        // The image name narrows the list; the full path decides.
        let mut candidates = Vec::new();
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        if Process32FirstW(snap, &mut entry) != 0 {
            loop {
                let len = entry
                    .szExeFile
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(entry.szExeFile.len());
                let image = String::from_utf16_lossy(&entry.szExeFile[..len]).to_lowercase();
                if image == name && entry.th32ProcessID != std::process::id() {
                    candidates.push(entry.th32ProcessID);
                }
                if Process32NextW(snap, &mut entry) == 0 {
                    break;
                }
            }
        }
        CloseHandle(snap);

        for pid in candidates {
            let process = OpenProcess(
                PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_TERMINATE | PROCESS_SYNCHRONIZE,
                0,
                pid,
            );
            if process.is_null() {
                continue;
            }
            let mut buf = [0u16; 1024];
            let mut size = buf.len() as u32;
            let runs_from_exe = QueryFullProcessImageNameW(
                process,
                PROCESS_NAME_WIN32,
                buf.as_mut_ptr(),
                &mut size,
            ) != 0
                && buf.get(..size as usize).is_some_and(|path| {
                    same_file_path(Path::new(&std::ffi::OsString::from_wide(path)), exe)
                });
            if runs_from_exe && TerminateProcess(process, 1) != 0 {
                WaitForSingleObject(process, 5000);
            }
            CloseHandle(process);
        }
    }
    #[cfg(not(windows))]
    let _ = exe;
}

/// Arguments that start the installer, the uninstaller or the setup step instead of the app.
pub fn setup_requested(args: &[String]) -> bool {
    args.iter().skip(1).any(|arg| {
        matches!(
            arg.as_str(),
            "--installer" | "--uninstall" | "--uninstall-from-temp" | "--setup-init"
        )
    })
}

/// Removes what the installer and the updates put in the install folder, and the folder itself
/// when nothing else is left in it.
fn remove_installed_files(install_dir: &Path) {
    for exe in ["Boladão.exe", "boladao.exe"] {
        let path = install_dir.join(exe);
        // Left by a self-update (`.old`) or by an install or update cut short (`.installing`).
        for leftover in [
            path.with_extension("exe.old"),
            path.with_extension("exe.installing"),
        ] {
            let _ = fs::remove_file(leftover);
        }
        let _ = fs::remove_file(path);
    }
    let _ = fs::remove_file(install_dir.join("uninstall.exe"));
    let _ = fs::remove_dir(install_dir);
}

/// Removes the extracted engines (~360 MB), the caches and a downloaded update, keeping the
/// queue, the Library and the settings.
fn remove_engines_and_caches(local_dir: &Path) {
    for dir in ["bin", "cache", "updates"] {
        let _ = fs::remove_dir_all(local_dir.join(dir));
    }
}

/// Tauri's WebView2 profile, `%LOCALAPPDATA%\<identifier>`: the interface's `localStorage` (custom
/// shortcuts, favourite recipes, the bell, the "what's new" marks) and its caches.
const WEBVIEW_PROFILE: &str = "br.boladao.desktop";

fn webview_profile_dir() -> Option<PathBuf> {
    app_local_dir()
        .parent()
        .map(|local| local.join(WEBVIEW_PROFILE))
}

/// The uninstaller's own WebView2 folder, in the temp folder: it must not hold the app's profile,
/// which it may delete. `close_and_cleanup_temp_uninstaller` removes it after it exits.
pub fn uninstaller_webview_dir() -> PathBuf {
    env::temp_dir().join(format!("Boladao-Desinstalador-{}", std::process::id()))
}

/// Whether the folder being uninstalled is the registered install, the one the shortcuts and the
/// entry in "Installed apps" belong to. Uninstalling a portable copy leaves them alone; without
/// any registration there is nothing else to protect.
fn owns_registration(registered: Option<&Path>, target_dir: &Path) -> bool {
    registered.map_or(true, |dir| same_file_path(dir, target_dir))
}

/// Runs `create` only when `db` does not exist yet, and says whether it ran.
fn create_if_missing(db: &Path, create: impl FnOnce()) -> bool {
    if db.exists() {
        return false;
    }
    create();
    true
}

/// Creates the Library database on a new profile only. Over an existing one (a manual update over
/// 1.3.0), the app's first start opens it, takes the one backup from before the update and
/// migrates it, as after an automatic update.
pub fn create_library_on_new_profile() {
    create_if_missing(&app_config_dir().join("boladao.db"), || {
        let _ = LibraryStore::open_default();
    });
}

/// Deletes the data folders "Also delete settings" covers. WebView2 lets go of its files a moment
/// after the app's processes close, so each folder gets a few tries.
fn remove_data_dirs(dirs: &[PathBuf]) {
    for dir in dirs {
        for _ in 0..6 {
            if fs::remove_dir_all(dir).is_ok() || !dir.exists() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(500));
        }
    }
}

/// Command that deletes, once this process has exited, its temporary copy (when there is one) and
/// its WebView2 folder, both locked while it runs. The line goes to `cmd` as written: the quotes
/// around the paths must reach it unescaped.
fn cleanup_command(
    exe: Option<&Path>,
    webview_dir: &Path,
    wait_seconds: u32,
) -> std::process::Command {
    let mut line = String::new();
    if wait_seconds > 0 {
        line.push_str(&format!("ping 127.0.0.1 -n {} > nul & ", wait_seconds + 1));
    }
    if let Some(exe) = exe {
        line.push_str(&format!("del /f /q \"{}\" & ", exe.display()));
    }
    line.push_str(&format!("rmdir /s /q \"{}\"", webview_dir.display()));
    let mut command = std::process::Command::new("cmd.exe");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command
            .arg("/C")
            .raw_arg(&line)
            .creation_flags(CREATE_NO_WINDOW_FLAG);
    }
    command
}

pub fn get_installer_defaults_info() -> InstallerDefaults {
    let existing = read_registered_install_dir();
    let already_installed = existing
        .as_ref()
        .map(|p| p.join("Boladão.exe").is_file() || p.join("boladao.exe").is_file())
        .unwrap_or(false);
    let default_dir = existing.unwrap_or_else(default_install_dir);

    InstallerDefaults {
        default_install_dir: default_dir,
        already_installed,
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        music_dir: default_music_root(),
        video_dir: default_video_root(),
    }
}

fn emit_progress(
    app: &AppHandle,
    pct: f32,
    stage: impl Into<String>,
    done: bool,
    installed_exe: Option<PathBuf>,
    error: Option<String>,
) {
    let _ = app.emit(
        "installer:progress",
        InstallerProgressPayload {
            pct,
            stage: stage.into(),
            done,
            installed_exe,
            error,
        },
    );
}

pub async fn run_install_pipeline(
    app: AppHandle,
    install_dir: PathBuf,
    create_desktop_shortcut: bool,
    create_start_menu_shortcut: bool,
) -> Result<PathBuf, String> {
    emit_progress(
        &app,
        0.06,
        &tr!(
            "Preparando a pasta de instalação…",
            "Preparing the install folder…",
            "Preparando la carpeta de instalación…"
        ),
        false,
        None,
        None,
    );

    let install_dir_clone = install_dir.clone();
    let target_exe = tokio::task::spawn_blocking(move || -> Result<PathBuf, String> {
        fs::create_dir_all(&install_dir_clone).map_err(|e| {
            let dir = install_dir_clone.display();
            tr!(
                "Não foi possível criar {dir}: {e}",
                "Couldn't create {dir}: {e}",
                "No se pudo crear {dir}: {e}"
            )
        })?;
        let cur_exe = env::current_exe().map_err(|e| {
            tr!(
                "Erro ao localizar o instalador: {e}",
                "Error locating the installer: {e}",
                "Error al localizar el instalador: {e}"
            )
        })?;
        let dst_exe = install_dir_clone.join("Boladão.exe");
        // Clean legacy lowercase binary if upgrading from older NSIS install
        let legacy_lower = install_dir_clone.join("boladao.exe");
        if legacy_lower.is_file() && legacy_lower != dst_exe {
            // Note: Windows NTFS is case-insensitive, so rename/replace handles casing cleanly
            let _ = fs::remove_file(&legacy_lower);
        }
        // Upgrading over an open Boladão: close the one running from this folder, and only it.
        close_instances_running(&dst_exe);
        copy_clean_executable(&cur_exe, &dst_exe)?;
        Ok(dst_exe)
    })
    .await
    .map_err(|e| e.to_string())??;

    emit_progress(
        &app,
        0.28,
        &tr!(
            "Criando as pastas Músicas\\Boladão e Vídeos\\Boladão e o banco local…",
            "Creating Music\\Boladão, Videos\\Boladão and the local database…",
            "Creando las carpetas Música\\Boladão, Videos\\Boladão y la base local…"
        ),
        false,
        None,
        None,
    );

    let ytdlp_channel = tokio::task::spawn_blocking(|| {
        let cfg = load_or_init_settings();
        let _ = fs::create_dir_all(&cfg.music_root);
        let _ = fs::create_dir_all(&cfg.video_root);
        create_library_on_new_profile();
        cfg.ytdlp_channel
    })
    .await
    .map_err(|e| e.to_string())?;

    emit_progress(
        &app,
        0.46,
        &tr!(
            "Extraindo motores embutidos (yt-dlp, Deno, FFmpeg 9.0.2)…",
            "Extracting built-in engines (yt-dlp, Deno, FFmpeg 9.0.2)…",
            "Extrayendo los motores incluidos (yt-dlp, Deno, FFmpeg 9.0.2)…"
        ),
        false,
        None,
        None,
    );

    let bins = BinManager::new();
    bins.ensure_ready(Some(app.clone()), ytdlp_channel).await?;

    emit_progress(
        &app,
        0.86,
        &tr!(
            "Criando atalhos e registrando nos Aplicativos do Windows…",
            "Creating shortcuts and registering in Windows Apps…",
            "Creando accesos directos y registrando en las Aplicaciones de Windows…"
        ),
        false,
        None,
        None,
    );

    let exe_for_shortcuts = target_exe.clone();
    let dir_for_reg = install_dir.clone();
    tokio::task::spawn_blocking(move || -> Result<(), String> {
        if create_desktop_shortcut {
            let lnk = desktop_dir().join(format!("{APP_NAME}.lnk"));
            create_windows_shortcut(&lnk, &exe_for_shortcuts, &dir_for_reg)?;
        }
        if create_start_menu_shortcut {
            let sm_dir = start_menu_programs_dir();
            let _ = fs::create_dir_all(&sm_dir);
            let lnk = sm_dir.join(format!("{APP_NAME}.lnk"));
            create_windows_shortcut(&lnk, &exe_for_shortcuts, &dir_for_reg)?;
        }
        register_windows_uninstaller(&dir_for_reg, &exe_for_shortcuts)?;
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())??;

    emit_progress(
        &app,
        1.0,
        &tr!(
            "Instalação concluída. Tudo pronto para usar.",
            "Installation complete. Everything is ready.",
            "Instalación completada. Todo listo para usar."
        ),
        true,
        Some(target_exe.clone()),
        None,
    );

    Ok(target_exe)
}

pub async fn run_uninstall_pipeline(
    target_dir: PathBuf,
    remove_user_data: bool,
) -> Result<(), String> {
    tokio::task::spawn_blocking(move || -> Result<(), String> {
        // Before the folder goes away: a portable copy must not take the shortcuts and the
        // registry entry of the real install with it.
        let registered = owns_registration(read_registered_install_dir().as_deref(), &target_dir);
        for exe in ["Boladão.exe", "boladao.exe"] {
            close_instances_running(&target_dir.join(exe));
        }

        // 1. Installed binaries, update leftovers and the old NSIS uninstaller, if any
        remove_installed_files(&target_dir);

        // 2. Remove shortcuts
        if registered {
            let _ = fs::remove_file(desktop_dir().join(format!("{APP_NAME}.lnk")));
            let _ = fs::remove_file(start_menu_programs_dir().join(format!("{APP_NAME}.lnk")));
        }

        // 3. Engines, caches and a downloaded update (always preserving Músicas/Vídeos!)
        let local = app_local_dir();
        remove_engines_and_caches(&local);

        if remove_user_data {
            let mut dirs = vec![app_config_dir(), local];
            dirs.extend(webview_profile_dir());
            remove_data_dirs(&dirs);
        }

        // 4. Remove Windows Uninstall registry entry
        if registered {
            unregister_windows_uninstaller();
        }

        Ok(())
    })
    .await
    .map_err(|e| e.to_string())?
}

pub fn launch_installed_app_and_close(app: &AppHandle, installed_exe: &Path) -> Result<(), String> {
    if !installed_exe.is_file() {
        return Err(tr!(
            "Executável instalado não encontrado.",
            "Installed executable not found.",
            "No se encontró el ejecutable instalado."
        ));
    }
    let parent = installed_exe.parent().unwrap_or_else(|| Path::new("."));
    std::process::Command::new(installed_exe)
        .current_dir(parent)
        .spawn()
        .map_err(|e| {
            tr!(
                "Falha ao iniciar Boladão: {e}",
                "Couldn't start Boladão: {e}",
                "No se pudo iniciar Boladão: {e}"
            )
        })?;
    app.exit(0);
    Ok(())
}

pub fn close_and_cleanup_temp_uninstaller(app: &AppHandle) {
    let temp_copy = env::current_exe()
        .ok()
        .filter(|exe| exe.starts_with(env::temp_dir()));
    let _ = cleanup_command(temp_copy.as_deref(), &uninstaller_webview_dir(), 3).spawn();
    app.exit(0);
}

fn create_windows_shortcut(
    lnk_path: &Path,
    target_exe: &Path,
    work_dir: &Path,
) -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let ps_script = r#"
$ws = New-Object -ComObject WScript.Shell
$s = $ws.CreateShortcut($env:BOLADAO_LNK)
$s.TargetPath = $env:BOLADAO_EXE
$s.WorkingDirectory = $env:BOLADAO_DIR
$s.IconLocation = "$($env:BOLADAO_EXE),0"
$s.Description = $env:BOLADAO_DESC
$s.Save()
"#;
        let status = std::process::Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-Command", ps_script])
            .env("BOLADAO_LNK", lnk_path)
            .env("BOLADAO_EXE", target_exe)
            .env("BOLADAO_DIR", work_dir)
            .env(
                "BOLADAO_DESC",
                tr!(
                    "Boladão — Downloader de vídeo e áudio",
                    "Boladão — Video and audio downloader",
                    "Boladão — Descargador de video y audio"
                ),
            )
            .creation_flags(CREATE_NO_WINDOW_FLAG)
            .status()
            .map_err(|e| {
                tr!(
                    "Erro ao criar o atalho: {e}",
                    "Error creating the shortcut: {e}",
                    "Error al crear el acceso directo: {e}"
                )
            })?;
        if !status.success() {
            return Err(tr!(
                "Falha ao gravar atalho .lnk do Windows.",
                "Couldn't write the Windows .lnk shortcut.",
                "No se pudo guardar el acceso directo .lnk de Windows."
            ));
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = (lnk_path, target_exe, work_dir);
        Ok(())
    }
}

#[cfg(windows)]
fn wide_null(s: &str) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    std::ffi::OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

#[cfg(windows)]
fn set_reg_sz(hkey: windows_sys::Win32::System::Registry::HKEY, name: &str, val: &str) {
    unsafe {
        use windows_sys::Win32::System::Registry::{RegSetValueExW, REG_SZ};
        let wname = wide_null(name);
        let wval = wide_null(val);
        let byte_len = (wval.len() * 2) as u32;
        let _ = RegSetValueExW(
            hkey,
            wname.as_ptr(),
            0,
            REG_SZ,
            wval.as_ptr() as *const u8,
            byte_len,
        );
    }
}

#[cfg(windows)]
fn set_reg_dword(hkey: windows_sys::Win32::System::Registry::HKEY, name: &str, val: u32) {
    unsafe {
        use windows_sys::Win32::System::Registry::{RegSetValueExW, REG_DWORD};
        let wname = wide_null(name);
        let bytes = val.to_le_bytes();
        let _ = RegSetValueExW(hkey, wname.as_ptr(), 0, REG_DWORD, bytes.as_ptr(), 4);
    }
}

fn register_windows_uninstaller(install_dir: &Path, target_exe: &Path) -> Result<(), String> {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::System::Registry::{
            RegCloseKey, RegCreateKeyExW, HKEY, HKEY_CURRENT_USER, KEY_WRITE,
            REG_OPTION_NON_VOLATILE,
        };
        let subkey = wide_null("Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Boladão");
        let mut hkey: HKEY = std::ptr::null_mut();
        let status = RegCreateKeyExW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            0,
            std::ptr::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            std::ptr::null(),
            &mut hkey,
            std::ptr::null_mut(),
        );
        if status != 0 {
            return Err(tr!(
                "Erro ao registrar o aplicativo no Windows (código {status}).",
                "Error registering the app in Windows (code {status}).",
                "Error al registrar la aplicación en Windows (código {status})."
            ));
        }

        let icon_str = format!("\"{}\",0", target_exe.display());
        let uninst_str = format!("\"{}\" --uninstall", target_exe.display());
        set_reg_sz(hkey, "DisplayName", APP_NAME);
        set_reg_sz(hkey, "DisplayIcon", &icon_str);
        set_reg_sz(hkey, "DisplayVersion", env!("CARGO_PKG_VERSION"));
        set_reg_sz(hkey, "Publisher", "hyak");
        set_reg_sz(hkey, "InstallLocation", &install_dir.to_string_lossy());
        set_reg_sz(hkey, "UninstallString", &uninst_str);
        set_reg_dword(hkey, "NoModify", 1);
        set_reg_dword(hkey, "NoRepair", 1);
        set_reg_dword(hkey, "EstimatedSize", 495_000);

        let _ = RegCloseKey(hkey);
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = (install_dir, target_exe);
        Ok(())
    }
}

/// Keeps "Aplicativos instalados" showing the running version: a self-update swaps the executable
/// without going through the installer, so the registered `DisplayVersion` would stay behind.
pub fn sync_registered_version() {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::System::Registry::{
            RegCloseKey, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE,
        };
        let Some(dir) = read_registered_install_dir() else {
            return;
        };
        let runs_from_install_dir = env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(|p| p.to_string_lossy().to_lowercase()))
            .map(|parent| parent == dir.to_string_lossy().trim_end_matches('\\').to_lowercase())
            .unwrap_or(false);
        if !runs_from_install_dir {
            return;
        }
        let subkey = wide_null("Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Boladão");
        let mut hkey: HKEY = std::ptr::null_mut();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            0,
            KEY_SET_VALUE,
            &mut hkey,
        ) == 0
        {
            set_reg_sz(hkey, "DisplayVersion", env!("CARGO_PKG_VERSION"));
            let _ = RegCloseKey(hkey);
        }
    }
}

fn read_registered_install_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::System::Registry::{
            RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ, REG_SZ,
        };
        let subkey = wide_null("Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Boladão");
        let mut hkey: HKEY = std::ptr::null_mut();
        if RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_READ, &mut hkey) != 0 {
            return None;
        }
        let wname = wide_null("InstallLocation");
        let mut reg_type: u32 = 0;
        let mut buf = vec![0u16; 520];
        let mut byte_len = (buf.len() * 2) as u32;
        let ok = RegQueryValueExW(
            hkey,
            wname.as_ptr(),
            std::ptr::null(),
            &mut reg_type,
            buf.as_mut_ptr() as *mut u8,
            &mut byte_len,
        );
        let _ = RegCloseKey(hkey);
        if ok == 0 && reg_type == REG_SZ && byte_len >= 2 {
            let u16_len = (byte_len as usize / 2).saturating_sub(1);
            let s = String::from_utf16_lossy(&buf[..u16_len]);
            let trimmed = s.trim().trim_matches('"');
            if !trimmed.is_empty() {
                return Some(PathBuf::from(trimmed));
            }
        }
        None
    }
    #[cfg(not(windows))]
    {
        None
    }
}

fn unregister_windows_uninstaller() {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::System::Registry::{RegDeleteTreeW, HKEY_CURRENT_USER};
        let subkey = wide_null("Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Boladão");
        let _ = RegDeleteTreeW(HKEY_CURRENT_USER, subkey.as_ptr());
        let legacy_manu = wide_null("Software\\Boladão");
        let _ = RegDeleteTreeW(HKEY_CURRENT_USER, legacy_manu.as_ptr());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    #[test]
    fn compares_executable_paths_like_windows_does() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("Boladão.exe");
        fs::write(&exe, b"x").unwrap();
        let upper = PathBuf::from(exe.to_string_lossy().to_uppercase());
        assert!(same_file_path(&exe, &upper));
        assert!(same_file_path(
            &exe,
            &dir.path().join(".").join("Boladão.exe")
        ));
        assert!(!same_file_path(
            &exe,
            &dir.path().join("outra").join("Boladão.exe")
        ));
    }

    /// Stays alive for the process test below when started by it; returns at once otherwise.
    #[test]
    #[ignore = "helper process of closes_only_instances_running_from_the_given_path"]
    fn helper_process_that_waits() {
        if env::var_os("BOLADAO_INSTALLER_TEST_HELPER").is_some() {
            std::thread::sleep(Duration::from_secs(60));
        }
    }

    #[test]
    fn closes_only_instances_running_from_the_given_path() {
        let dir = tempfile::tempdir().unwrap();
        let installed = dir.path().join("Boladão.exe");
        let portable_dir = dir.path().join("portatil");
        fs::create_dir(&portable_dir).unwrap();
        let portable = portable_dir.join("Boladão.exe");
        let me = env::current_exe().unwrap();
        fs::copy(&me, &installed).unwrap();
        fs::copy(&me, &portable).unwrap();
        let spawn = |exe: &Path| {
            Command::new(exe)
                .args([
                    "--exact",
                    "installer::tests::helper_process_that_waits",
                    "--ignored",
                ])
                .env("BOLADAO_INSTALLER_TEST_HELPER", "1")
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .unwrap()
        };
        let mut from_install = spawn(&installed);
        let mut elsewhere = spawn(&portable);
        std::thread::sleep(Duration::from_millis(400));

        close_instances_running(&installed);

        let started = Instant::now();
        while from_install.try_wait().unwrap().is_none() {
            assert!(
                started.elapsed() < Duration::from_secs(10),
                "the instance in the install folder kept running"
            );
            std::thread::sleep(Duration::from_millis(50));
        }
        let survived = elsewhere.try_wait().unwrap().is_none();
        let _ = elsewhere.kill();
        let _ = elsewhere.wait();
        assert!(survived, "a copy running from another folder was closed");
    }

    #[test]
    fn uninstall_removes_the_leftovers_of_updates() {
        let dir = tempfile::tempdir().unwrap();
        let install = dir.path().join("Boladão");
        fs::create_dir(&install).unwrap();
        for name in [
            "Boladão.exe",
            "Boladão.exe.old",
            "Boladão.exe.installing",
            "boladao.exe",
            "uninstall.exe",
        ] {
            fs::write(install.join(name), b"x").unwrap();
        }
        remove_installed_files(&install);
        assert!(!install.exists(), "the install folder stayed");

        let local = dir.path().join("local");
        for sub in ["bin", "cache", "updates", "queue"] {
            fs::create_dir_all(local.join(sub)).unwrap();
        }
        fs::write(local.join("updates").join("pending.json"), b"{}").unwrap();
        remove_engines_and_caches(&local);
        assert!(!local.join("bin").exists());
        assert!(!local.join("cache").exists());
        assert!(!local.join("updates").exists());
        assert!(local.join("queue").exists(), "user data must stay");
    }

    #[test]
    fn keeps_user_files_in_the_install_folder() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("Boladão.exe"), b"x").unwrap();
        fs::write(dir.path().join("notas.txt"), b"meu").unwrap();
        remove_installed_files(dir.path());
        assert!(dir.path().join("notas.txt").is_file());
        assert!(!dir.path().join("Boladão.exe").exists());
    }

    #[test]
    fn only_the_registered_install_owns_the_shortcuts_and_the_registry() {
        let dir = tempfile::tempdir().unwrap();
        let installed = dir.path().join("Boladão");
        let portable = dir.path().join("portatil");
        fs::create_dir(&installed).unwrap();
        fs::create_dir(&portable).unwrap();
        // No registration at all: clean up as always.
        assert!(owns_registration(None, &installed));
        assert!(owns_registration(Some(&installed), &installed));
        // The registry may keep another case and a trailing backslash.
        let registered = PathBuf::from(format!("{}\\", installed.to_string_lossy().to_uppercase()));
        assert!(owns_registration(Some(&registered), &installed));
        // A portable copy never touches the shortcuts and the entry of the real install.
        assert!(!owns_registration(Some(&installed), &portable));
    }

    #[test]
    fn the_installer_creates_the_library_only_on_a_new_profile() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("boladao.db");
        let mut opened = 0;
        assert!(create_if_missing(&db, || opened += 1));
        fs::write(&db, b"perfil da 1.3.0").unwrap();
        // Over an existing profile the app's first start backs it up and migrates it, once.
        assert!(!create_if_missing(&db, || opened += 1));
        assert_eq!(opened, 1);
    }

    #[test]
    fn the_webview_profile_is_named_after_the_app_identifier() {
        let conf: serde_json::Value =
            serde_json::from_str(include_str!("../../tauri.conf.json")).unwrap();
        assert_eq!(conf["identifier"], WEBVIEW_PROFILE);
    }

    #[test]
    fn the_uninstaller_keeps_its_webview_in_the_temp_folder() {
        let dir = uninstaller_webview_dir();
        assert!(dir.starts_with(env::temp_dir()));
        assert!(dir
            .to_string_lossy()
            .ends_with(&std::process::id().to_string()));
    }

    #[test]
    fn deleting_the_data_also_deletes_the_webview_profile() {
        let dir = tempfile::tempdir().unwrap();
        let dirs = ["config", "local", WEBVIEW_PROFILE].map(|d| dir.path().join(d));
        for d in &dirs {
            fs::create_dir_all(d.join("EBWebView")).unwrap();
            fs::write(d.join("EBWebView").join("Local State"), b"{}").unwrap();
        }
        remove_data_dirs(&dirs);
        assert!(dirs.iter().all(|d| !d.exists()));
    }

    #[test]
    fn the_cleanup_after_exit_removes_the_copy_and_its_webview() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().join("Boladão desinstalador");
        fs::create_dir(&base).unwrap();
        let exe = base.join("Boladao-Uninstall-1.exe");
        fs::write(&exe, b"x").unwrap();
        let webview = base.join("Boladao-Desinstalador-1");
        fs::create_dir_all(webview.join("EBWebView")).unwrap();
        fs::write(webview.join("EBWebView").join("Local State"), b"{}").unwrap();
        let status = cleanup_command(Some(&exe), &webview, 0).status().unwrap();
        assert!(status.success());
        assert!(!exe.exists(), "the temporary copy stayed");
        assert!(
            !webview.exists(),
            "the uninstaller's WebView2 folder stayed"
        );
        assert!(base.exists());
    }

    #[test]
    fn recognizes_every_setup_mode_argument() {
        let args = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert!(!setup_requested(&args(&["boladao.exe"])));
        assert!(!setup_requested(&args(&[
            "boladao.exe",
            "--wait-for-pid",
            "12"
        ])));
        for flag in [
            "--installer",
            "--uninstall",
            "--uninstall-from-temp",
            "--setup-init",
        ] {
            assert!(setup_requested(&args(&["boladao.exe", flag])), "{flag}");
        }
    }
}
