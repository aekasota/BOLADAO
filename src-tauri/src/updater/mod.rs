//! Self-update through GitHub Releases, with no server of our own.
//!
//! Every release carries one manifest per system (version, download URL and a minisign signature
//! of the package): `latest.json` for `Boladao-Instalador.exe` on Windows (scripts/build-installer.ps1),
//! `latest-linux-<arch>.json` for the AppImage of each architecture and `latest-macos.json` for the
//! universal `.app` packed as `.tar.gz` (all from the release workflow). The app reads its manifest,
//! downloads the package through the bandwidth limiter, checks the signature against `PUBLIC_KEY`
//! and keeps the file in its data folder (`updates`). The update is applied when the user restarts
//! from the banner or, at the latest, the next time the app opens.

#[cfg(windows)]
use crate::installer::INSTALLER_MAGIC;
use crate::paths::app_local_dir;
use base64::Engine;
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Largest package the updater takes. The packages are about 150 MB; anything far above that is
/// not a Boladão release.
const MAX_PACKAGE_BYTES: u64 = 512 * 1024 * 1024;
/// A download that receives nothing for this long is dropped and retried at the next check. Long
/// enough for the bandwidth limit and Game Mode, which slow the download down through the proxy.
const READ_TIMEOUT: Duration = Duration::from_secs(120);
/// Largest manifest the updater reads: a real one is a few hundred bytes (version, address and
/// signature).
const MAX_MANIFEST_BYTES: u64 = 64 * 1024;

/// This system's manifest. GitHub redirects `releases/latest/download/<asset>` to the newest
/// published release.
#[cfg(windows)]
const MANIFEST_NAME: &str = "latest.json";
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
const MANIFEST_NAME: &str = "latest-linux-x86_64.json";
#[cfg(all(target_os = "linux", target_arch = "aarch64"))]
const MANIFEST_NAME: &str = "latest-linux-aarch64.json";
#[cfg(target_os = "macos")]
const MANIFEST_NAME: &str = "latest-macos.json";

/// Extension of the downloaded package.
#[cfg(windows)]
const PACKAGE_EXT: &str = "exe";
#[cfg(target_os = "linux")]
const PACKAGE_EXT: &str = "AppImage";
#[cfg(target_os = "macos")]
const PACKAGE_EXT: &str = "app.tar.gz";

fn manifest_url() -> String {
    format!("https://github.com/aekasota/BOLADAO/releases/latest/download/{MANIFEST_NAME}")
}
/// Public half of the minisign key that signs releases. The private half never enters the
/// repository: it lives in `%USERPROFILE%\.boladao\updater.key` on the release machine.
/// Rotating it requires a release installed by hand, since older builds only trust this key.
const PUBLIC_KEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IEU0MDAzRjZFRjRDNTYwNDcKUldSSFlNWDBiajhBNVB2OEtrRml6M0Z2clVONWMyTlFjazJNdlpJaXNuUmljYllPbVdYZmY3cG8K";

#[derive(Debug, Deserialize)]
struct Manifest {
    version: String,
    url: String,
    signature: String,
    #[serde(default)]
    notes: Option<String>,
}

/// A downloaded, signature-checked update waiting to be applied.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PendingUpdate {
    pub version: String,
    pub notes: Option<String>,
    file: PathBuf,
    signature: String,
}

/// Why this copy cannot replace itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Blocker {
    /// macOS ran the app from a randomized read-only copy (App Translocation): it was opened
    /// without being moved out of the download or the disk image first.
    Translocated,
    /// Opened straight from the mounted `.dmg`.
    DiskImage,
    /// The folder of the app does not take new files for this user (`/opt`, Program Files...).
    ReadOnly,
}

impl Blocker {
    pub fn message(self) -> String {
        match self {
            Blocker::Translocated | Blocker::DiskImage => tr!(
                "Para receber atualizações, arraste o Boladão para a pasta Aplicativos e abra de lá.",
                "To get updates, drag Boladão to the Applications folder and open it from there.",
                "Para recibir actualizaciones, arrastra Boladão a la carpeta Aplicaciones y ábrelo desde allí."
            ),
            Blocker::ReadOnly => tr!(
                "Para receber atualizações, mova o Boladão para uma pasta em que você possa gravar.",
                "To get updates, move Boladão to a folder you can write to.",
                "Para recibir actualizaciones, mueve Boladão a una carpeta en la que puedas escribir."
            ),
        }
    }
}

/// What this copy would replace: the `.exe` on Windows, the AppImage on Linux and the `.app`
/// bundle on macOS. `None` for a `.deb` or `.rpm` install, updated by the user.
fn running_target() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        std::env::current_exe().ok()
    }
    #[cfg(target_os = "linux")]
    {
        let var = |name| std::env::var_os(name).map(PathBuf::from);
        running_appimage(
            &std::env::current_exe().ok()?,
            var("APPIMAGE")?,
            &var("APPDIR")?,
        )
    }
    #[cfg(target_os = "macos")]
    {
        let exe = std::env::current_exe().ok()?;
        exe.ancestors()
            .find(|p| p.extension().is_some_and(|e| e == "app"))
            .map(Path::to_path_buf)
    }
}

/// `appimage`, when `exe` runs from inside it (`appdir` is where the AppImage is mounted). Programs
/// started by an AppImage inherit both variables, so a `.deb` or `.rpm` Boladão opened from a
/// terminal or an editor that is an AppImage would otherwise replace that program with itself.
#[cfg(target_os = "linux")]
fn running_appimage(exe: &Path, appimage: PathBuf, appdir: &Path) -> Option<PathBuf> {
    let mounted = fs::canonicalize(appdir).ok()?;
    (fs::canonicalize(exe).ok()?.starts_with(mounted) && appimage.is_file()).then_some(appimage)
}

/// The update is swapped in by renames inside the target's folder, so that folder must take new
/// files. A translocated copy is read-only and moves on every launch, so it never updates.
fn blocker_for(target: &Path, folder_writable: bool) -> Option<Blocker> {
    let text = target.to_string_lossy();
    if text.contains("/AppTranslocation/") {
        Some(Blocker::Translocated)
    } else if folder_writable {
        None
    } else if text.starts_with("/Volumes/") {
        Some(Blocker::DiskImage)
    } else {
        Some(Blocker::ReadOnly)
    }
}

/// Creates and removes a small file in `dir`: permissions alone do not tell (a read-only volume, an
/// ACL), and Windows ignores the read-only attribute of folders.
fn dir_is_writable(dir: &Path) -> bool {
    // A name of its own, so two checks at once never see each other's probe.
    let probe = dir.join(format!(
        ".boladao-write-test-{}",
        uuid::Uuid::new_v4().simple()
    ));
    match fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe)
    {
        Ok(file) => {
            drop(file);
            let _ = fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

fn target_status() -> Option<Result<PathBuf, Blocker>> {
    let target = running_target()?;
    let writable = target.parent().is_some_and(dir_is_writable);
    Some(match blocker_for(&target, writable) {
        Some(blocker) => Err(blocker),
        None => Ok(target),
    })
}

/// What an update replaces, when this copy can replace itself.
pub fn install_target() -> Option<PathBuf> {
    target_status()?.ok()
}

/// Why this copy does not update itself, in the app's language, for the interface to tell the
/// user what to do. `None` when it updates, and for a `.deb` or `.rpm` install.
pub fn update_blocker() -> Option<String> {
    target_status()?.err().map(Blocker::message)
}

#[tauri::command]
pub fn get_update_blocker() -> Option<String> {
    update_blocker()
}

/// Writes `path` through a temporary file in the same folder, so a crash or a full disk never
/// leaves it half written.
fn write_atomic(path: &Path, data: &[u8]) -> std::io::Result<()> {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".tmp");
    let tmp = path.with_file_name(name);
    let written = (|| {
        let mut file = File::create(&tmp)?;
        file.write_all(data)?;
        file.sync_all()?;
        fs::rename(&tmp, path)
    })();
    if written.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    written
}

/// Where the replaced version stays until the next start: `<exe>.exe.old` on Windows,
/// `<AppImage>.old` and `<bundle>.app.old` elsewhere.
fn old_path(target: &Path) -> PathBuf {
    if cfg!(windows) {
        return target.with_extension("exe.old");
    }
    let mut name = target.file_name().unwrap_or_default().to_os_string();
    name.push(".old");
    target.with_file_name(name)
}

fn updates_dir() -> PathBuf {
    app_local_dir().join("updates")
}

fn pending_path() -> PathBuf {
    updates_dir().join("pending.json")
}

fn version_parts(v: &str) -> [u64; 3] {
    let mut parts = [0u64; 3];
    for (slot, piece) in parts
        .iter_mut()
        .zip(v.trim().trim_start_matches('v').split(['.', '-', '+']))
    {
        *slot = piece.parse().unwrap_or(0);
    }
    parts
}

/// A published release: `MAJOR.MINOR.PATCH`, with an optional leading `v`. A pre-release, build
/// metadata or anything else is not installed. The version also names the downloaded file, so
/// only digits and dots get that far.
fn release_version(v: &str) -> Option<[u64; 3]> {
    let mut pieces = v.strip_prefix('v').unwrap_or(v).split('.');
    let mut parts = [0u64; 3];
    for slot in &mut parts {
        let piece = pieces.next()?;
        if piece.is_empty() || !piece.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        *slot = piece.parse().ok()?;
    }
    pieces.next().is_none().then_some(parts)
}

/// `true` when `candidate` is a release strictly newer than `current`.
pub fn is_newer(candidate: &str, current: &str) -> bool {
    release_version(candidate).is_some_and(|c| c > version_parts(current))
}

/// Unix time this binary was built (`build.rs`).
fn built_unix() -> u64 {
    env!("BOLADAO_BUILD_UNIX").parse().unwrap_or(0)
}

/// Slack for the clocks of the build and the signing machines. Releases are days apart.
const BUILD_CLOCK_MARGIN: u64 = 60 * 60;

/// The `timestamp:` field of a trusted comment (`timestamp:<unix>\tfile:<name>`), which the
/// signature covers.
fn trusted_timestamp(comment: &str) -> Option<u64> {
    comment
        .split('\t')
        .find_map(|field| field.strip_prefix("timestamp:")?.parse().ok())
}

/// Whether a package signed at `signed_at` is newer than a build made at `built`. The version in
/// `latest.json` is not signed: without this, an old installer signed by the release key could be
/// served under any version number and "update" the app back to it (F11-3).
fn signed_after(signed_at: u64, built: u64) -> bool {
    signed_at.saturating_add(BUILD_CLOCK_MARGIN) > built
}

fn older_than_installed() -> String {
    tr!(
        "Essa atualização é mais antiga que a versão instalada.",
        "This update is older than the installed version.",
        "Esta actualización es más antigua que la versión instalada."
    )
}

/// The package of `version` in this repository's releases. Checked on the parsed URL, after `..`,
/// `%2e%2e` and `\` are normalized: a prefix of the text would let the request leave the
/// repository (F11-4).
pub fn release_url_ok(raw: &str, version: &str) -> bool {
    let Ok(url) = url::Url::parse(raw) else {
        return false;
    };
    let segments: Vec<&str> = url.path_segments().map(|s| s.collect()).unwrap_or_default();
    url.scheme() == "https"
        && url.host_str() == Some("github.com")
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && url.query().is_none()
        && url.fragment().is_none()
        && segments.len() == 6
        && segments[..4] == ["aekasota", "BOLADAO", "releases", "download"]
        && segments[4] == format!("v{}", version.trim_start_matches('v'))
        && !segments[5].is_empty()
}

/// Checks `data` against `PUBLIC_KEY` and returns the signed time (0 when the signature has none,
/// which every build then refuses).
fn verify_signature(data: &[u8], signature_b64: &str) -> Result<u64, String> {
    let decode = |text: &str| {
        base64::engine::general_purpose::STANDARD
            .decode(text.trim())
            .ok()
            .and_then(|bytes| String::from_utf8(bytes).ok())
            .ok_or_else(|| {
                tr!(
                    "A assinatura da atualização está em um formato inválido.",
                    "The update's signature has an invalid format.",
                    "La firma de la actualización tiene un formato no válido."
                )
            })
    };
    let key = minisign_verify::PublicKey::decode(&decode(PUBLIC_KEY)?).map_err(|e| {
        tr!(
            "Chave pública inválida: {e}",
            "Invalid public key: {e}",
            "Clave pública no válida: {e}"
        )
    })?;
    let signature = minisign_verify::Signature::decode(&decode(signature_b64)?).map_err(|e| {
        tr!(
            "Assinatura da atualização inválida: {e}",
            "Invalid update signature: {e}",
            "Firma de la actualización no válida: {e}"
        )
    })?;
    key.verify(data, &signature, true).map_err(|_| {
        tr!(
            "A assinatura não confere com o arquivo baixado.",
            "The signature doesn't match the downloaded file.",
            "La firma no coincide con el archivo descargado."
        )
    })?;
    Ok(trusted_timestamp(signature.trusted_comment()).unwrap_or(0))
}

/// `e_machine` of the executables this build runs: `EM_AARCH64` or `EM_X86_64`.
#[cfg(target_os = "linux")]
const ELF_MACHINE: u16 = if cfg!(target_arch = "aarch64") {
    183
} else {
    62
};

/// Refuses a package this computer cannot run. The same key signs every package and the manifest is
/// not signed, so a swapped address could hand an ARM64 app the x86_64 AppImage, which would never
/// open again. The macOS package is universal and Windows has a single architecture.
fn runs_here(data: &[u8]) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    {
        // ELF header: magic, 64-bit, little-endian, then `e_machine` at byte 18.
        let fits = data.starts_with(b"\x7fELF\x02\x01")
            && data.get(18..20) == Some(ELF_MACHINE.to_le_bytes().as_slice());
        if !fits {
            return Err(tr!(
                "O pacote da atualização não é para este computador.",
                "The update package isn't for this computer.",
                "El paquete de la actualización no es para este equipo."
            ));
        }
    }
    let _ = data;
    Ok(())
}

pub fn read_pending() -> Option<PendingUpdate> {
    let raw = fs::read_to_string(pending_path()).ok()?;
    let pending: PendingUpdate = serde_json::from_str(&raw).ok()?;
    if pending.file.is_file() && is_newer(&pending.version, env!("CARGO_PKG_VERSION")) {
        Some(pending)
    } else {
        discard_pending();
        None
    }
}

fn discard_pending() {
    let _ = fs::remove_dir_all(updates_dir());
}

fn check_error(e: impl std::fmt::Display) -> String {
    tr!(
        "Não foi possível consultar as atualizações: {e}",
        "Couldn't check for updates: {e}",
        "No se pudieron buscar actualizaciones: {e}"
    )
}

fn download_error(e: impl std::fmt::Display) -> String {
    tr!(
        "Não foi possível baixar a atualização: {e}",
        "Couldn't download the update: {e}",
        "No se pudo descargar la actualización: {e}"
    )
}

fn save_error(e: impl std::fmt::Display) -> String {
    tr!(
        "Não foi possível salvar a atualização: {e}",
        "Couldn't save the update: {e}",
        "No se pudo guardar la actualización: {e}"
    )
}

/// `read_timeout` drops a connection that stops sending, so a stuck download never hangs the
/// update check for good.
fn http_client(
    proxy_url: Option<String>,
    read_timeout: Duration,
) -> Result<reqwest::Client, String> {
    let mut builder = reqwest::Client::builder()
        .user_agent(concat!("Boladao/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(15))
        .read_timeout(read_timeout);
    if let Some(proxy) = proxy_url {
        // Through the local limiter, so the global bandwidth limit and Game Mode also apply here.
        builder = builder.proxy(reqwest::Proxy::all(proxy).map_err(check_error)?);
    }
    builder.build().map_err(check_error)
}

/// Downloads `url` into memory, refusing more than `max` bytes, announced or not.
/// Reads a response body, refusing more than `max` bytes, announced or not.
async fn read_capped(mut resp: reqwest::Response, max: u64) -> Result<Vec<u8>, String> {
    let too_big = || {
        tr!(
            "o arquivo passa do tamanho máximo",
            "the file is above the maximum size",
            "el archivo supera el tamaño máximo"
        )
    };
    let announced = resp.content_length().unwrap_or(0);
    if announced > max {
        return Err(too_big());
    }
    let mut data = Vec::with_capacity(announced as usize);
    while let Some(chunk) = resp.chunk().await.map_err(|e| e.to_string())? {
        if (data.len() + chunk.len()) as u64 > max {
            return Err(too_big());
        }
        data.extend_from_slice(&chunk);
    }
    Ok(data)
}

/// Downloads `url` into memory, refusing more than `max` bytes, announced or not.
async fn download_capped(client: &reqwest::Client, url: &str, max: u64) -> Result<Vec<u8>, String> {
    let resp = client
        .get(url)
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(download_error)?;
    read_capped(resp, max).await.map_err(download_error)
}

/// The release's manifest, or `None` for a release published before the updater existed.
async fn fetch_manifest(client: &reqwest::Client, url: &str) -> Result<Option<Manifest>, String> {
    let resp = client
        .get(url)
        .timeout(Duration::from_secs(20))
        .send()
        .await
        .map_err(check_error)?;
    if resp.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    let resp = resp.error_for_status().map_err(check_error)?;
    let body = read_capped(resp, MAX_MANIFEST_BYTES)
        .await
        .map_err(check_error)?;
    let text = String::from_utf8_lossy(&body);
    serde_json::from_str(text.trim_start_matches('\u{feff}'))
        .map(Some)
        .map_err(|e| {
            tr!(
                "O {MANIFEST_NAME} da release é inválido: {e}",
                "The release's {MANIFEST_NAME} is invalid: {e}",
                "El {MANIFEST_NAME} de la versión no es válido: {e}"
            )
        })
}

/// Checks the latest release and, when it is newer, downloads and verifies it.
/// Returns the update that is ready to apply, if any.
pub async fn check_and_download(
    proxy_url: Option<String>,
) -> Result<Option<PendingUpdate>, String> {
    if install_target().is_none() {
        return Ok(None);
    }
    let client = http_client(proxy_url, READ_TIMEOUT)?;

    let Some(manifest) = fetch_manifest(&client, &manifest_url()).await? else {
        return Ok(None);
    };

    if !is_newer(&manifest.version, env!("CARGO_PKG_VERSION")) {
        return Ok(None);
    }
    if !release_url_ok(&manifest.url, &manifest.version) {
        return Err(tr!(
            "O {MANIFEST_NAME} aponta para fora das releases do Boladão.",
            "The {MANIFEST_NAME} points outside Boladão's releases.",
            "El {MANIFEST_NAME} apunta fuera de las versiones de Boladão."
        ));
    }
    if let Some(pending) = read_pending() {
        if pending.version == manifest.version {
            return Ok(Some(pending));
        }
    }

    let bytes = download_capped(&client, &manifest.url, MAX_PACKAGE_BYTES).await?;
    if !signed_after(verify_signature(&bytes, &manifest.signature)?, built_unix()) {
        return Err(older_than_installed());
    }
    runs_here(&bytes)?;

    let dir = updates_dir();
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).map_err(save_error)?;
    let file = dir.join(format!("Boladao-{}.{PACKAGE_EXT}", manifest.version));
    write_atomic(&file, &bytes).map_err(save_error)?;
    drop(bytes);

    // Written after the package, so `pending.json` only ever names a complete file.
    let pending = PendingUpdate {
        version: manifest.version,
        notes: manifest.notes,
        file,
        signature: manifest.signature,
    };
    let json = serde_json::to_vec(&pending).map_err(save_error)?;
    write_atomic(&pending_path(), &json).map_err(save_error)?;
    Ok(Some(pending))
}

/// Replaces the running version with the pending update and, if asked, starts the new version.
/// A running `.exe`, AppImage or `.app` can be renamed (not deleted), so the current one becomes
/// `<target>.old` and is removed on the next start. Returns `Ok(true)` when the update was installed.
pub fn apply_pending(relaunch: bool) -> Result<bool, String> {
    // A local preview never replaces the executable it runs from.
    if cfg!(feature = "local-preview") {
        return Ok(false);
    }
    let Some(pending) = read_pending() else {
        return Ok(false);
    };
    let Some(target) = install_target() else {
        discard_pending();
        return Ok(false);
    };
    let installed = install_over(&target, &pending.file, &pending.signature);
    if installed.is_err() {
        discard_pending();
    }
    installed?;
    discard_pending();

    if relaunch {
        // The new version waits for this process to close; otherwise it would find the old one
        // still open and hand control back to it.
        let pid = std::process::id().to_string();
        #[cfg(not(target_os = "macos"))]
        let launched = std::process::Command::new(&target)
            .arg(crate::instance::WAIT_FOR_PID_ARG)
            .arg(pid)
            .current_dir(target.parent().map(Path::to_path_buf).unwrap_or_default())
            .spawn();
        #[cfg(target_os = "macos")]
        let launched = std::process::Command::new("/usr/bin/open")
            .arg("-n")
            .arg(&target)
            .arg("--args")
            .arg(crate::instance::WAIT_FOR_PID_ARG)
            .arg(pid)
            .spawn();
        launched.map_err(|e| {
            tr!(
                "Atualizado, mas não foi possível reabrir o Boladão: {e}",
                "Updated, but Boladão couldn't be reopened: {e}",
                "Actualizado, pero no se pudo volver a abrir Boladão: {e}"
            )
        })?;
    }
    Ok(true)
}

/// Verifies `update_file` (again: it sat on disk since the download) and installs the bytes that
/// were verified, never the file a second time, in place of `target`. The replaced version stays
/// as `<target>.old`. A package signed before this build is refused.
fn install_over(target: &Path, update_file: &Path, signature: &str) -> Result<(), String> {
    install_over_with(target, update_file, signature, built_unix(), runs_here)
}

/// `install_over` against the build time `built` (0 takes any signed time) and the package check
/// `fits`.
fn install_over_with(
    target: &Path,
    update_file: &Path,
    signature: &str,
    built: u64,
    fits: fn(&[u8]) -> Result<(), String>,
) -> Result<(), String> {
    let data = fs::read(update_file).map_err(|e| {
        tr!(
            "Não foi possível ler a atualização baixada: {e}",
            "Couldn't read the downloaded update: {e}",
            "No se pudo leer la actualización descargada: {e}"
        )
    })?;
    if !signed_after(verify_signature(&data, signature)?, built) {
        return Err(older_than_installed());
    }

    fits(&data)?;

    #[cfg(target_os = "macos")]
    {
        put_bundle_in_place(&data, target)
    }
    #[cfg(not(target_os = "macos"))]
    {
        put_in_place(&data, target)
    }
}

/// Unpacks the `.app` next to `target` (same disk, so the swap is a rename) and only then swaps it
/// in, keeping the replaced one as `<target>.old`. The Linux tests run it too.
#[cfg(any(target_os = "macos", all(test, unix)))]
fn put_bundle_in_place(data: &[u8], target: &Path) -> Result<(), String> {
    let swap_error = |e: std::io::Error| {
        tr!(
            "Não foi possível trocar o aplicativo: {e}",
            "Couldn't replace the app: {e}",
            "No se pudo reemplazar la aplicación: {e}"
        )
    };
    let parent = target.parent().ok_or_else(|| {
        tr!(
            "A pasta do aplicativo é desconhecida.",
            "The app's folder is unknown.",
            "La carpeta de la aplicación es desconocida."
        )
    })?;
    let staging = parent.join(".boladao-update");
    let _ = fs::remove_dir_all(&staging);
    fs::create_dir_all(&staging).map_err(swap_error)?;
    let unpacked = tar::Archive::new(flate2::read::GzDecoder::new(data)).unpack(&staging);
    // `tar` on macOS stores extended attributes in a `._<name>` file beside each entry, so a package
    // can also hold a `._Boladão.app` that is not the app: only a folder with its executables is.
    let new_app = unpacked.ok().and_then(|_| {
        fs::read_dir(&staging)
            .ok()?
            .flatten()
            .map(|e| e.path())
            .find(|p| {
                p.extension().is_some_and(|e| e == "app") && p.join("Contents/MacOS").is_dir()
            })
    });
    let Some(new_app) = new_app else {
        let _ = fs::remove_dir_all(&staging);
        return Err(tr!(
            "O pacote da atualização não tem o aplicativo.",
            "The update package doesn't contain the app.",
            "El paquete de la actualización no contiene la aplicación."
        ));
    };
    let old = old_path(target);
    let _ = fs::remove_dir_all(&old);
    if let Err(e) = fs::rename(target, &old) {
        let _ = fs::remove_dir_all(&staging);
        return Err(swap_error(e));
    }
    if let Err(e) = fs::rename(&new_app, target) {
        let _ = fs::rename(&old, target);
        let _ = fs::remove_dir_all(&staging);
        return Err(swap_error(e));
    }
    let _ = fs::remove_dir_all(&staging);
    Ok(())
}

/// Writes the new executable next to `target` (without the installer mark on Windows, with the
/// executable bit on Linux) and only then swaps it in, keeping the replaced one as
/// `<target>.old`. A failure at any point leaves a working executable at `target`.
///
/// Linux replaces the name in one atomic rename over it, so `target` is never missing: the
/// running AppImage keeps its own inode. Windows cannot rename over a running `.exe`, only rename
/// the running one away, so it takes two renames; in between the name is free for an instant,
/// which only matters to a launch at that very moment, and the next start finds the new one.
#[cfg(not(target_os = "macos"))]
fn put_in_place(data: &[u8], target: &Path) -> Result<(), String> {
    #[cfg(windows)]
    let (data, staged) = (
        data.strip_suffix(INSTALLER_MAGIC.as_slice())
            .unwrap_or(data),
        target.with_extension("exe.installing"),
    );
    #[cfg(not(windows))]
    let staged = {
        let mut name = target.file_name().unwrap_or_default().to_os_string();
        name.push(".new");
        target.with_file_name(name)
    };
    let swap_error = |e: std::io::Error| {
        tr!(
            "Não foi possível trocar o executável: {e}",
            "Couldn't replace the executable: {e}",
            "No se pudo reemplazar el ejecutable: {e}"
        )
    };

    let written = (|| {
        let mut file = File::create(&staged)?;
        file.write_all(data)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            file.set_permissions(fs::Permissions::from_mode(0o755))?;
        }
        file.sync_all()
    })();
    if let Err(e) = written {
        let _ = fs::remove_file(&staged);
        return Err(swap_error(e));
    }
    let old = old_path(target);
    let _ = fs::remove_file(&old);
    #[cfg(unix)]
    {
        // The replaced version only stays for diagnosis and cleanup: a hard link (a copy on a
        // file system without them), and never a reason to stop the update.
        if fs::hard_link(target, &old).is_err() {
            let _ = fs::copy(target, &old);
        }
        if let Err(e) = fs::rename(&staged, target) {
            let _ = fs::remove_file(&old);
            let _ = fs::remove_file(&staged);
            return Err(swap_error(e));
        }
    }
    #[cfg(not(unix))]
    {
        if let Err(e) = fs::rename(target, &old) {
            let _ = fs::remove_file(&staged);
            return Err(swap_error(e));
        }
        if let Err(e) = fs::rename(&staged, target) {
            let _ = fs::rename(&old, target);
            let _ = fs::remove_file(&staged);
            return Err(swap_error(e));
        }
    }
    Ok(())
}

/// Removes the previous version left behind by an update.
pub fn cleanup_previous_binary() {
    if let Some(target) = install_target() {
        let old = old_path(&target);
        if old.is_dir() {
            let _ = fs::remove_dir_all(&old);
        } else {
            let _ = fs::remove_file(&old);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Signature of the bytes "teste\n" made with the release private key (`tauri signer sign`).
    const SIGNED_TEST: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRhdXJpIHNlY3JldCBrZXkKUlVSSFlNWDBiajhBNUZ3RnJyN2ZMdVk3UmlWMVVld1BtVVJNR2tSSTlFYlVqVktabzVxeEdQMHpzTTk0SW5LWm1IVC9aUVJZSkFPSTJkdTY1MXhMS2poOElWdXN2RkpKWXd3PQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzk1MzQ1MDIzCWZpbGU6c2lndGVzdC5iaW4KWWdkQ0xaN2oyNjRrNlBjTTA5RFBwSDBmbkUraEtsbEZRaG8rb2lsa2N2U1NQUDdKOTJRZ04ya3NSb3ZPZld4TElxYlRLR1FNcVU0bzhaU0dNdFF6Qnc9PQo=";

    #[test]
    fn compares_release_versions() {
        assert!(is_newer("1.1.0", "1.0.0"));
        assert!(is_newer("v1.10.0", "1.9.9"));
        assert!(is_newer("2.0.0", "1.99.99"));
        assert!(!is_newer("1.1.0", "1.1.0"));
        assert!(!is_newer("1.0.9", "1.1.0"));
    }

    #[test]
    fn accepts_only_files_signed_by_the_release_key() {
        // Also proves that `PUBLIC_KEY` matches the key the build script signs with.
        assert!(verify_signature(b"teste\n", SIGNED_TEST).is_ok());
        assert!(verify_signature(b"teste adulterado\n", SIGNED_TEST).is_err());
        assert!(verify_signature(b"teste\n", "nao-e-base64").is_err());
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn swaps_the_executable_only_for_a_signed_update() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join(if cfg!(windows) {
            "Boladão.exe"
        } else {
            "Boladão.AppImage"
        });
        let update = dir.path().join(format!("Boladao-9.9.9.{PACKAGE_EXT}"));

        // Tampered download: nothing changes.
        fs::write(&target, b"versao antiga").unwrap();
        fs::write(&update, b"teste com virus\n").unwrap();
        assert!(install_over_with(&target, &update, SIGNED_TEST, 0, |_| Ok(())).is_err());
        assert_eq!(fs::read(&target).unwrap(), b"versao antiga");

        // Signed download: the new binary takes the place, the old one is kept as `.old`.
        fs::write(&update, b"teste\n").unwrap();
        install_over_with(&target, &update, SIGNED_TEST, 0, |_| Ok(())).unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"teste\n");
        assert_eq!(fs::read(old_path(&target)).unwrap(), b"versao antiga");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                fs::metadata(&target).unwrap().permissions().mode() & 0o111,
                0o111
            );
        }
    }

    fn signed_time(signature_b64: &str) -> Option<u64> {
        let text = base64::engine::general_purpose::STANDARD
            .decode(signature_b64)
            .ok()?;
        let signature = minisign_verify::Signature::decode(&String::from_utf8(text).ok()?).ok()?;
        trusted_timestamp(signature.trusted_comment())
    }

    /// Signature of the published 1.3.0 installer (`latest.json` of the v1.3.0 release).
    const SIGNED_1_3_0: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRhdXJpIHNlY3JldCBrZXkKUlVSSFlNWDBiajhBNUdkRHFDYXBNT3pHUlNDQllucytRZ2cvTTZNU3djRGZaWGFvb1Q3MUl1eXlHTEt3MkJubVNvbnlXR2VTQXVNbmxRSEs2NnZQNU5vV3RHZmozaTBnUEFRPQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzk1NDIxMzkxCWZpbGU6Qm9sYWRhby1JbnN0YWxhZG9yLmV4ZQpXNDUvSDlTanBVNEcweElwYk56akR2ak5yWFBCNTlvQ0FvTUNuODg0SXFTVFg3Sm9IZVNFTDJTaml4NVNIcUNvZVRKVmNjanRxaDlSQW9pSWpLVzVDUT09Cg==";

    #[test]
    fn this_build_knows_when_it_was_built() {
        // A missing or zero build time would switch the downgrade check off.
        assert!(built_unix() > 1_790_000_000, "{}", built_unix());
    }

    #[test]
    fn the_published_1_3_0_cannot_come_back_as_an_update() {
        // Its manifest may claim any version; the signed time gives it away.
        assert_eq!(signed_time(SIGNED_1_3_0), Some(1_795_421_391));
        assert!(!signed_after(1_795_421_391, built_unix()));
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn a_package_signed_before_this_build_is_refused() {
        // `SIGNED_TEST` was made at 1795345023.
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join(if cfg!(windows) {
            "Boladão.exe"
        } else {
            "Boladão.AppImage"
        });
        let update = dir.path().join(format!("Boladao-9.9.9.{PACKAGE_EXT}"));
        fs::write(&target, b"versao instalada").unwrap();
        fs::write(&update, b"teste\n").unwrap();
        let signed_at = 1_795_345_023;
        let install = |built| install_over_with(&target, &update, SIGNED_TEST, built, |_| Ok(()));
        assert!(install(signed_at + BUILD_CLOCK_MARGIN).is_err());
        assert_eq!(fs::read(&target).unwrap(), b"versao instalada");
        // Within the clock margin it still counts as newer than the build.
        install(signed_at + BUILD_CLOCK_MARGIN - 1).unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"teste\n");
    }

    #[test]
    fn release_urls_are_checked_after_normalizing_them() {
        let base = "https://github.com/aekasota/BOLADAO/releases/download/";
        assert!(release_url_ok(
            &format!("{base}v2.0.1/Boladao-Instalador.exe"),
            "2.0.1"
        ));
        assert!(release_url_ok(
            &format!("{base}v2.0.1/Boladao-Instalador.exe"),
            "v2.0.1"
        ));
        for url in [
            // The F11-4 cases: `..`, `%2e%2e` and `\` leave the repository once normalized.
            format!("{base}v9.9.9/../../../../../atacante/repo/releases/download/v1/Boladao-Instalador.exe"),
            format!("{base}%2e%2e/%2e%2e/%2e%2e/%2e%2e/atacante/repo/x.exe"),
            format!("{base}v9.9.9\\..\\..\\..\\..\\..\\atacante\\repo\\x.exe"),
            format!("{base}../../raw/main/x.exe"),
            // Another tag, scheme, host, port, user, query or folder depth.
            format!("{base}v2.0.0/Boladao-Instalador.exe"),
            "http://github.com/aekasota/BOLADAO/releases/download/v9.9.9/x.exe".to_string(),
            "https://github.com.evil/aekasota/BOLADAO/releases/download/v9.9.9/x.exe".to_string(),
            "https://github.com:8443/aekasota/BOLADAO/releases/download/v9.9.9/x.exe".to_string(),
            "https://u@github.com/aekasota/BOLADAO/releases/download/v9.9.9/x.exe".to_string(),
            format!("{base}v9.9.9/x.exe?y=1"),
            format!("{base}v9.9.9/a/x.exe"),
            format!("{base}v9.9.9/"),
        ] {
            assert!(!release_url_ok(&url, "9.9.9"), "{url}");
        }
    }

    #[test]
    fn installs_only_plain_release_versions() {
        // A pre-release would otherwise read as its release ("2.1.0-rc.1" as 2.1.0) and install.
        assert!(!is_newer("2.1.0-rc.1", "2.0.0"));
        assert!(!is_newer("2.1.0+build.7", "2.0.0"));
        assert!(!is_newer("2.1", "2.0.0"));
        assert!(!is_newer("2.1.0.1", "2.0.0"));
        // The version also names the downloaded file: nothing but digits and dots gets there.
        assert!(!is_newer("9.9.9/../../x", "2.0.0"));
        assert!(!is_newer("9..9", "2.0.0"));
        assert!(!is_newer("", "2.0.0"));
        assert!(is_newer("v2.0.1", "2.0.0"));
    }

    #[test]
    fn blocks_copies_that_cannot_replace_themselves() {
        let translocated =
            Path::new("/private/var/folders/x/T/AppTranslocation/0A1B/d/Boladão.app");
        assert_eq!(blocker_for(translocated, true), Some(Blocker::Translocated));
        let dmg = Path::new("/Volumes/Boladão/Boladão.app");
        assert_eq!(blocker_for(dmg, false), Some(Blocker::DiskImage));
        // An external drive that takes writes updates normally.
        assert_eq!(
            blocker_for(Path::new("/Volumes/HD/Apps/Boladão.app"), true),
            None
        );
        let opt = Path::new("/opt/Boladao.AppImage");
        assert_eq!(blocker_for(opt, false), Some(Blocker::ReadOnly));
        assert_eq!(
            blocker_for(Path::new("/home/u/Boladao.AppImage"), true),
            None
        );
        for blocker in [Blocker::Translocated, Blocker::DiskImage, Blocker::ReadOnly] {
            assert!(!blocker.message().is_empty());
        }
    }

    #[test]
    fn probes_whether_a_folder_takes_new_files() {
        let dir = tempfile::tempdir().unwrap();
        assert!(dir_is_writable(dir.path()));
        assert_eq!(
            fs::read_dir(dir.path()).unwrap().count(),
            0,
            "probe left behind"
        );
        assert!(!dir_is_writable(&dir.path().join("missing")));
    }

    #[test]
    fn a_development_copy_reports_no_blocker() {
        // The test binary sits in a writable target folder and outside any `.app` or AppImage.
        assert_eq!(update_blocker(), None);
    }

    #[test]
    fn writes_files_through_a_temporary_copy() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("pending.json");
        write_atomic(&path, b"{\"a\":1}").unwrap();
        write_atomic(&path, b"{\"a\":2}").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"{\"a\":2}");
        assert_eq!(
            fs::read_dir(dir.path()).unwrap().count(),
            1,
            "temporary left behind"
        );

        // When the temporary cannot be written, the previous content stays whole.
        fs::create_dir(dir.path().join("pending.json.tmp")).unwrap();
        assert!(write_atomic(&path, b"{\"a\":3}").is_err());
        assert_eq!(fs::read(&path).unwrap(), b"{\"a\":2}");
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn installs_the_bytes_it_was_given() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join(if cfg!(windows) {
            "Boladão.exe"
        } else {
            "Boladão.AppImage"
        });
        fs::write(&target, b"versao antiga").unwrap();
        put_in_place(b"versao nova", &target).unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"versao nova");
        assert_eq!(fs::read(old_path(&target)).unwrap(), b"versao antiga");
        // Only the new version and the kept one: no staging file left.
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
        #[cfg(windows)]
        {
            put_in_place(b"instalador\nBOLADAO_INSTALL!", &target).unwrap();
            assert_eq!(fs::read(&target).unwrap(), b"instalador\n");
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&target).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o755);
        }
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn a_failed_write_never_touches_the_running_copy() {
        let dir = tempfile::tempdir().unwrap();
        let (target, staged) = if cfg!(windows) {
            (
                dir.path().join("Boladão.exe"),
                dir.path().join("Boladão.exe.installing"),
            )
        } else {
            (
                dir.path().join("Boladão.AppImage"),
                dir.path().join("Boladão.AppImage.new"),
            )
        };
        fs::write(&target, b"versao antiga").unwrap();
        fs::create_dir(&staged).unwrap();
        assert!(put_in_place(b"versao nova", &target).is_err());
        assert_eq!(fs::read(&target).unwrap(), b"versao antiga");
        assert!(!old_path(&target).exists(), "the running copy was moved");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn the_new_appimage_takes_the_name_in_a_single_rename() {
        // The running copy is never moved away first: even where the previous version cannot be
        // kept as `.old`, the new one goes in by one rename over the old name.
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("Boladão.AppImage");
        fs::write(&target, b"versao antiga").unwrap();
        let old = old_path(&target);
        fs::create_dir(&old).unwrap();
        fs::write(old.join("ocupado"), b"").unwrap();
        put_in_place(b"versao nova", &target).unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"versao nova");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_package_of_another_architecture_never_goes_in() {
        // This very test executable is an ELF of the architecture being tested.
        let mut elf = fs::read(std::env::current_exe().unwrap()).unwrap();
        elf.truncate(64);
        assert!(runs_here(&elf).is_ok());
        let other: u16 = if cfg!(target_arch = "aarch64") {
            62
        } else {
            183
        };
        elf[18..20].copy_from_slice(&other.to_le_bytes());
        assert!(runs_here(&elf).is_err());
        // Another system's package, a cut one and a 32-bit or big-endian header.
        assert!(runs_here(b"MZ\x90\0").is_err());
        assert!(runs_here(b"\x7fELF\x02\x01").is_err());
        elf[18..20].copy_from_slice(&ELF_MACHINE.to_le_bytes());
        for (byte, value) in [(4, 1), (5, 2)] {
            let mut header = elf.clone();
            header[byte] = value;
            assert!(runs_here(&header).is_err());
        }

        // The signature alone is not enough: "teste\n", signed by the release key, is no AppImage.
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("Boladão.AppImage");
        let update = dir.path().join("Boladao-9.9.9.AppImage");
        fs::write(&target, b"versao antiga").unwrap();
        fs::write(&update, b"teste\n").unwrap();
        assert!(install_over_with(&target, &update, SIGNED_TEST, 0, runs_here).is_err());
        assert_eq!(fs::read(&target).unwrap(), b"versao antiga");
        assert!(!old_path(&target).exists());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn only_a_copy_running_from_the_appimage_replaces_it() {
        let dir = tempfile::tempdir().unwrap();
        let appimage = dir.path().join("Boladao.AppImage");
        fs::write(&appimage, b"AppImage").unwrap();
        let mounted = dir.path().join(".mount_Boladabc123");
        let inside = mounted.join("usr/bin/boladao");
        fs::create_dir_all(inside.parent().unwrap()).unwrap();
        fs::write(&inside, b"app").unwrap();
        assert_eq!(
            running_appimage(&inside, appimage.clone(), &mounted),
            Some(appimage.clone())
        );
        // A mount point reached through a link is still the same folder.
        let link = dir.path().join("link");
        std::os::unix::fs::symlink(&mounted, &link).unwrap();
        assert!(running_appimage(&inside, appimage.clone(), &link).is_some());

        // A `.deb` or `.rpm` started by a program that is an AppImage inherits its variables.
        let installed = dir.path().join("usr/bin/boladao");
        fs::create_dir_all(installed.parent().unwrap()).unwrap();
        fs::write(&installed, b"app").unwrap();
        assert_eq!(running_appimage(&installed, appimage, &mounted), None);
        // The AppImage was moved or deleted while open.
        let gone = dir.path().join("sumiu.AppImage");
        assert_eq!(running_appimage(&inside, gone, &mounted), None);
    }

    #[test]
    fn the_manifest_is_the_one_of_this_system_and_architecture() {
        let expected = match (std::env::consts::OS, std::env::consts::ARCH) {
            ("windows", _) => "latest.json",
            ("macos", _) => "latest-macos.json",
            ("linux", "x86_64") => "latest-linux-x86_64.json",
            ("linux", "aarch64") => "latest-linux-aarch64.json",
            other => panic!("no manifest for {other:?}"),
        };
        assert_eq!(MANIFEST_NAME, expected);
    }

    /// A macOS update package with these files (path and content), each with mode 755.
    #[cfg(unix)]
    fn bundle_package(files: &[(&str, &[u8])]) -> Vec<u8> {
        let gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        let mut tar = tar::Builder::new(gz);
        for (path, content) in files {
            let mut header = tar::Header::new_gnu();
            header.set_size(content.len() as u64);
            header.set_mode(0o755);
            tar.append_data(&mut header, path, *content).unwrap();
        }
        tar.into_inner().unwrap().finish().unwrap()
    }

    #[cfg(unix)]
    #[test]
    fn swaps_the_whole_app_bundle() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("Boladão.app");
        let exe = Path::new("Contents/MacOS/boladao");
        fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
        fs::write(app.join(exe), b"versao antiga").unwrap();
        // What an earlier update left behind does not stop this one.
        fs::create_dir_all(dir.path().join("Boladão.app.old/Contents")).unwrap();
        fs::create_dir_all(dir.path().join(".boladao-update/resto")).unwrap();

        // `._Boladão.app` holds the folder's extended attributes, as `tar` on macOS writes it.
        let package = bundle_package(&[
            ("._Boladão.app", b"AppleDouble"),
            ("Boladão.app/Contents/Info.plist", b"plist"),
            ("Boladão.app/Contents/MacOS/boladao", b"versao nova"),
        ]);
        put_bundle_in_place(&package, &app).unwrap();
        assert_eq!(fs::read(app.join(exe)).unwrap(), b"versao nova");
        let mode = fs::metadata(app.join(exe)).unwrap().permissions().mode();
        assert_eq!(mode & 0o111, 0o111);
        assert_eq!(
            fs::read(old_path(&app).join(exe)).unwrap(),
            b"versao antiga"
        );
        // Only the new app and the kept one: no staging folder left.
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
    }

    #[cfg(unix)]
    #[test]
    fn a_package_without_the_app_leaves_the_bundle_alone() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("Boladão.app");
        fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
        for package in [
            bundle_package(&[("._Boladão.app", b"AppleDouble")]),
            bundle_package(&[("leia-me.txt", b"x")]),
            b"isto nao e um tar.gz".to_vec(),
        ] {
            assert!(put_bundle_in_place(&package, &app).is_err());
            assert!(app.join("Contents/MacOS").is_dir());
            assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
        }
    }

    /// One-connection HTTP server on 127.0.0.1 that answers with `head` and then `body`, pausing
    /// `stall` before the body.
    fn serve_once(head: String, body: Vec<u8>, stall: Duration) -> String {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/pacote", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            let mut request = Vec::new();
            let mut byte = [0u8; 1];
            while !request.ends_with(b"\r\n\r\n") && socket.read(&mut byte).unwrap_or(0) == 1 {
                request.push(byte[0]);
            }
            let _ = socket.write_all(head.as_bytes());
            std::thread::sleep(stall);
            let _ = socket.write_all(&body);
        });
        url
    }

    #[tokio::test]
    async fn downloads_a_package_within_the_cap() {
        let url = serve_once(
            "HTTP/1.1 200 OK\r\nContent-Length: 6\r\nConnection: close\r\n\r\n".into(),
            b"pacote".to_vec(),
            Duration::ZERO,
        );
        let client = http_client(None, Duration::from_secs(5)).unwrap();
        assert_eq!(download_capped(&client, &url, 6).await.unwrap(), b"pacote");
    }

    #[tokio::test]
    async fn refuses_a_package_announced_above_the_cap() {
        let url = serve_once(
            "HTTP/1.1 200 OK\r\nContent-Length: 1000000\r\nConnection: close\r\n\r\n".into(),
            Vec::new(),
            Duration::ZERO,
        );
        let client = http_client(None, Duration::from_secs(5)).unwrap();
        assert!(download_capped(&client, &url, 1024).await.is_err());
    }

    #[tokio::test]
    async fn stops_reading_an_unannounced_body_at_the_cap() {
        let url = serve_once(
            "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n".into(),
            vec![b'x'; 4096],
            Duration::ZERO,
        );
        let client = http_client(None, Duration::from_secs(5)).unwrap();
        assert!(download_capped(&client, &url, 1024).await.is_err());
    }

    #[tokio::test]
    async fn reads_the_manifest_even_with_a_bom() {
        let body = "\u{feff}{\"version\":\"9.9.9\",\"url\":\"u\",\"signature\":\"s\"}";
        let url = serve_once(
            format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            ),
            body.as_bytes().to_vec(),
            Duration::ZERO,
        );
        let client = http_client(None, Duration::from_secs(5)).unwrap();
        let manifest = fetch_manifest(&client, &url).await.unwrap().unwrap();
        assert_eq!(manifest.version, "9.9.9");
    }

    #[tokio::test]
    async fn a_release_without_manifest_means_no_update() {
        let url = serve_once(
            "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".into(),
            Vec::new(),
            Duration::ZERO,
        );
        let client = http_client(None, Duration::from_secs(5)).unwrap();
        assert!(fetch_manifest(&client, &url).await.unwrap().is_none());
    }

    #[tokio::test]
    async fn a_manifest_above_64_kib_is_refused() {
        // Valid JSON, so only the size can refuse it; no Content-Length announces it.
        let body = format!(
            "{{\"version\":\"9.9.9\",\"url\":\"u\",\"signature\":\"{}\"}}",
            "x".repeat(70 * 1024)
        );
        let url = serve_once(
            "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n".into(),
            body.into_bytes(),
            Duration::ZERO,
        );
        let client = http_client(None, Duration::from_secs(5)).unwrap();
        assert!(fetch_manifest(&client, &url).await.is_err());
    }

    #[tokio::test]
    async fn gives_up_on_a_download_that_stops_sending() {
        let url = serve_once(
            "HTTP/1.1 200 OK\r\nContent-Length: 6\r\nConnection: close\r\n\r\n".into(),
            b"pacote".to_vec(),
            Duration::from_secs(3),
        );
        let client = http_client(None, Duration::from_millis(300)).unwrap();
        let started = std::time::Instant::now();
        assert!(download_capped(&client, &url, 6).await.is_err());
        assert!(started.elapsed() < Duration::from_secs(2));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn keeps_the_app_when_the_package_is_not_signed() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("Boladão.app");
        fs::create_dir_all(app.join("Contents")).unwrap();
        let update = dir.path().join("Boladao-9.9.9.app.tar.gz");
        fs::write(&update, b"pacote adulterado").unwrap();
        assert!(install_over_with(&app, &update, "nao-e-base64", 0, |_| Ok(())).is_err());
        assert!(app.join("Contents").is_dir());
    }
}
