use crate::args::CookieSource;
use crate::paths::app_local_dir;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccountAuthKind {
    EmbeddedCookies,
    ImportedCookiesFile,
    FirefoxBrowser,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConnectedAccount {
    pub platform_id: String,
    pub auth_kind: AccountAuthKind,
    pub connected_at: DateTime<Utc>,
    pub earliest_expiry_ts: Option<i64>,
    pub cookie_count: usize,
}

#[derive(Debug, Clone)]
pub struct NetscapeCookieEntry {
    pub domain: String,
    pub include_subdomains: bool,
    pub path: String,
    pub secure: bool,
    pub expires_unix: u64,
    pub http_only: bool,
    pub name: String,
    pub value: String,
}

pub fn cookies_dir() -> PathBuf {
    let dir = app_local_dir().join("cookies");
    let _ = private_dir(&dir);
    dir
}

pub fn webview_profiles_dir() -> PathBuf {
    let dir = app_local_dir().join("webview-profiles");
    let _ = private_dir(&dir);
    dir
}

/// Creates `dir` (and missing parents) readable only by this user on Linux and macOS, and
/// closes one left open (0755) by an older version. Session cookies live inside.
fn private_dir(dir: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)?;
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700))
    }
    #[cfg(not(unix))]
    fs::create_dir_all(dir)
}

// Session cookies work like passwords. On Windows they are stored as `<platform>.cookies`, encrypted
// with the Windows Data Protection API (DPAPI, bound to the current Windows user), so a copied folder
// or a backup of it is useless elsewhere. On macOS they go to the Keychain and on Linux to the
// Secret Service (GNOME Keyring, KWallet); a Linux without one keeps `<platform>.cookies` readable
// only by the user. yt-dlp only reads plaintext Netscape files, so a copy lives in `cookies/run/`
// strictly while a yt-dlp process runs (see `CookieLease`).
#[cfg(windows)]
const DPAPI_ENTROPY: &[u8] = b"Boladao/cookies/v1";

fn account_key(platform_id: &str) -> &str {
    if platform_id == "youtube_music" {
        "youtube"
    } else {
        platform_id
    }
}

/// The platforms with an account (the list of Settings → Accounts). Any other id is refused
/// before it becomes a file or folder name (F11-5).
const PLATFORMS: &[&str] = &[
    "youtube",
    "instagram",
    "tiktok",
    "twitter",
    "facebook",
    "twitch",
    "vimeo",
];
pub fn known_key(platform_id: &str) -> Result<&'static str, String> {
    let id = account_key(platform_id);
    PLATFORMS.iter().copied().find(|p| *p == id).ok_or_else(|| {
        tr!(
            "Plataforma desconhecida.",
            "Unknown platform.",
            "Plataforma desconocida."
        )
    })
}

fn platform_name(key: &str) -> &str {
    match key {
        "youtube" => "YouTube",
        "instagram" => "Instagram",
        "tiktok" => "TikTok",
        "twitter" => "X / Twitter",
        "facebook" => "Facebook",
        "twitch" => "Twitch",
        "vimeo" => "Vimeo",
        other => other,
    }
}
/// The sites whose cookies belong to each account.
fn platform_domains(key: &str) -> &'static [&'static str] {
    match key {
        "youtube" => &["youtube.com", "google.com", "youtu.be"],
        "instagram" => &["instagram.com"],
        "tiktok" => &["tiktok.com"],
        "twitter" => &["x.com", "twitter.com"],
        "facebook" => &["facebook.com"],
        "twitch" => &["twitch.tv"],
        "vimeo" => &["vimeo.com"],
        _ => &[],
    }
}
/// An imported `cookies.txt` keeps only the cookies of its platform: exporting every
/// cookie of a browser is common, and the bank's session has no place here (F11-6).
fn keep_platform(raw: &str, key: &str) -> String {
    let domains = platform_domains(key);
    let mut out = raw
        .lines()
        .filter(|line| {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') && !trimmed.starts_with("#HttpOnly_")
            {
                return true;
            }
            let host = trimmed
                .trim_start_matches("#HttpOnly_")
                .split('\t')
                .next()
                .unwrap_or("")
                .trim_start_matches('.')
                .to_ascii_lowercase();
            domains
                .iter()
                .any(|d| host == *d || host.ends_with(&format!(".{d}")))
        })
        .collect::<Vec<_>>()
        .join("\n");
    out.push('\n');
    out
}

fn store_file(dir: &Path, key: &str) -> PathBuf {
    dir.join(format!("{key}.cookies"))
}

/// Plaintext file written by v1.0.0, migrated to the encrypted store on startup or first use.
fn legacy_file(dir: &Path, key: &str) -> PathBuf {
    dir.join(format!("{key}.txt"))
}

fn run_dir(dir: &Path) -> PathBuf {
    dir.join("run")
}

/// Writes `contents` to `path` through a temporary file in `dir`. On Linux and macOS the file is
/// readable only by this user from the moment it exists.
fn write_private_file(dir: &Path, path: &Path, contents: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    private_dir(dir)?;
    let tmp = dir.join(format!(".{}.tmp", Uuid::new_v4().simple()));
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let written = options
        .open(&tmp)
        .and_then(|mut file| file.write_all(contents))
        .and_then(|_| fs::rename(&tmp, path));
    if written.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    written
}

fn save_error(e: std::io::Error) -> String {
    tr!(
        "Erro ao salvar os cookies: {e}",
        "Error saving cookies: {e}",
        "Error al guardar las cookies: {e}"
    )
}

#[cfg(windows)]
fn save_store_in(dir: &Path, key: &str, plaintext: &str) -> Result<(), String> {
    let blob = dpapi_protect(plaintext.as_bytes())?;
    write_private_file(dir, &store_file(dir, key), &blob).map_err(save_error)?;
    let _ = fs::remove_file(legacy_file(dir, key));
    Ok(())
}

#[cfg(windows)]
fn load_store_in(dir: &Path, key: &str) -> Option<String> {
    if let Ok(blob) = fs::read(store_file(dir, key)) {
        return dpapi_unprotect(&blob)
            .ok()
            .and_then(|plain| String::from_utf8(plain).ok());
    }
    let legacy = fs::read_to_string(legacy_file(dir, key)).ok()?;
    let _ = save_store_in(dir, key, &legacy);
    Some(legacy)
}

#[cfg(windows)]
fn forget_store(dir: &Path, key: &str) {
    let _ = fs::remove_file(store_file(dir, key));
}

#[cfg(all(not(windows), not(test)))]
const KEYCHAIN_SERVICE: &str = "br.boladao.desktop.cookies";

/// The account's item in the system keychain. Tests never touch the real one.
#[cfg(all(not(windows), not(test)))]
fn keychain_entry(key: &str) -> Option<keyring::Entry> {
    keyring::Entry::new(KEYCHAIN_SERVICE, key).ok()
}

#[cfg(all(not(windows), test))]
fn keychain_entry(_key: &str) -> Option<keyring::Entry> {
    None
}

#[cfg(not(windows))]
fn save_store_in(dir: &Path, key: &str, plaintext: &str) -> Result<(), String> {
    if keychain_entry(key).is_some_and(|entry| entry.set_password(plaintext).is_ok()) {
        let _ = fs::remove_file(store_file(dir, key));
    } else {
        write_private_file(dir, &store_file(dir, key), plaintext.as_bytes()).map_err(save_error)?;
    }
    let _ = fs::remove_file(legacy_file(dir, key));
    Ok(())
}

#[cfg(not(windows))]
fn load_store_in(dir: &Path, key: &str) -> Option<String> {
    if let Some(secret) = keychain_entry(key).and_then(|entry| entry.get_password().ok()) {
        return Some(secret);
    }
    if let Ok(saved) = fs::read_to_string(store_file(dir, key)) {
        return Some(saved);
    }
    let legacy = fs::read_to_string(legacy_file(dir, key)).ok()?;
    let _ = save_store_in(dir, key, &legacy);
    Some(legacy)
}

#[cfg(not(windows))]
fn forget_store(dir: &Path, key: &str) {
    if let Some(entry) = keychain_entry(key) {
        let _ = entry.delete_credential();
    }
    let _ = fs::remove_file(store_file(dir, key));
}

fn migrate_legacy_in(dir: &Path) {
    // Plaintext copies only exist while yt-dlp runs; leftovers mean the app was killed mid-run.
    let _ = fs::remove_dir_all(run_dir(dir));
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().map(|ext| ext == "txt").unwrap_or(false) {
            let key = path
                .file_stem()
                .and_then(|s| s.to_str())
                .map(str::to_string);
            if let (Some(key), Ok(raw)) = (key, fs::read_to_string(&path)) {
                if save_store_in(dir, &key, &raw).is_ok() {
                    let _ = fs::remove_file(&path);
                }
            }
        }
    }
}

/// Encrypts cookie files left in plaintext by v1.0.0 and removes stray plaintext copies.
pub fn secure_cookie_store() {
    migrate_legacy_in(&cookies_dir());
}

/// Plaintext cookie file handed to yt-dlp for a single run. Keep it alive until the process exits:
/// dropping it encrypts the cookies yt-dlp refreshed back into the store and deletes the copy.
pub struct CookieLease {
    dir: PathBuf,
    key: String,
    path: PathBuf,
    original: String,
}

impl CookieLease {
    fn open_in(dir: &Path, key: &str) -> Option<Self> {
        let plaintext = load_store_in(dir, key)?;
        let run = run_dir(dir);
        let path = run.join(format!("{key}-{}.txt", Uuid::new_v4().simple()));
        write_private_file(&run, &path, plaintext.as_bytes()).ok()?;
        Some(Self {
            dir: dir.to_path_buf(),
            key: key.to_string(),
            path,
            original: plaintext,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

/// Runs that end together take turns to merge their cookies into the store.
static LEASE_MERGE: parking_lot::Mutex<()> = parking_lot::Mutex::new(());

impl Drop for CookieLease {
    fn drop(&mut self) {
        // yt-dlp dumps its cookie jar back into this file on exit. A run killed mid-write can leave
        // a truncated file, so only a file that still holds cookies replaces the stored ones.
        if let Ok(updated) = fs::read_to_string(&self.path) {
            if updated != self.original && netscape_cookie_stats(&updated, &self.key).0 > 0 {
                let _turn = LEASE_MERGE.lock();
                let current = load_store_in(&self.dir, &self.key);
                // Only what this run changed goes in, so another run's rotation survives.
                let merged = match current {
                    Some(current) if current != self.original => {
                        merge_jar(&current, &self.original, &updated)
                    }
                    _ => updated,
                };
                let _ = save_store_in(&self.dir, &self.key, &merged);
            }
        }
        let _ = fs::remove_file(&self.path);
    }
}

/// A Netscape line keyed by (domain, path, name).
fn jar_lines(raw: &str) -> Vec<((String, String, String), &str)> {
    raw.lines()
        .filter_map(|line| {
            let cols = line.trim_end_matches('\r').split('\t').collect::<Vec<_>>();
            if cols.len() < 7 || line.starts_with('#') && !line.starts_with("#HttpOnly_") {
                return None;
            }
            let domain = cols[0]
                .trim_start_matches("#HttpOnly_")
                .to_ascii_lowercase();
            Some(((domain, cols[2].to_owned(), cols[5].to_owned()), line))
        })
        .collect()
}
/// Applies to `current` what one run changed between `original` and `updated`: new and
/// rotated cookies replace theirs, cookies the site removed go away, the rest stays.
fn merge_jar(current: &str, original: &str, updated: &str) -> String {
    let before = jar_lines(original).into_iter().collect::<BTreeMap<_, _>>();
    let after = jar_lines(updated);
    let after_keys = after
        .iter()
        .map(|(k, _)| k)
        .collect::<std::collections::HashSet<_>>();
    let changed = after
        .iter()
        .filter(|(k, line)| before.get(k) != Some(line))
        .cloned()
        .collect::<BTreeMap<_, _>>();
    let mut out = String::from(
        "# Netscape HTTP Cookie File\n# https://curl.se/docs/http-cookies.html\n# Generated by Boladao\n\n",
    );
    let mut written = std::collections::HashSet::new();
    for (key, line) in jar_lines(current) {
        if before.contains_key(&key) && !after_keys.contains(&key) {
            continue;
        }
        out.push_str(changed.get(&key).copied().unwrap_or(line));
        out.push('\n');
        written.insert(key);
    }
    for (key, line) in &changed {
        if !written.contains(key) {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

/// Decides how yt-dlp receives cookies for a platform. When a file is needed, the returned lease
/// must outlive the yt-dlp process that reads it.
pub fn prepare_cookie_source(
    platform_id: &str,
    accounts: &BTreeMap<String, ConnectedAccount>,
) -> (CookieSource, Option<CookieLease>) {
    let Ok(key) = known_key(platform_id) else {
        return (CookieSource::None, None);
    };
    match accounts.get(key).map(|acc| acc.auth_kind) {
        Some(AccountAuthKind::FirefoxBrowser) => (CookieSource::FirefoxBrowser, None),
        Some(AccountAuthKind::EmbeddedCookies | AccountAuthKind::ImportedCookiesFile) => {
            match CookieLease::open_in(&cookies_dir(), key) {
                Some(lease) => (CookieSource::File(lease.path().to_path_buf()), Some(lease)),
                None => (CookieSource::None, None),
            }
        }
        None => (CookieSource::None, None),
    }
}

/// Counts valid Netscape cookie lines and tells when the sign-in they hold expires.
pub fn netscape_cookie_stats(raw: &str, platform_id: &str) -> (usize, Option<i64>) {
    let mut cookies = vec![];
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || (trimmed.starts_with('#') && !trimmed.starts_with("#HttpOnly_")) {
            continue;
        }
        let cols: Vec<&str> = trimmed.split('\t').collect();
        if cols.len() >= 7 {
            let expires = cols[4].parse::<i64>().unwrap_or(0);
            cookies.push((cols[5], expires, trimmed.starts_with("#HttpOnly_")));
        }
    }
    (cookies.len(), session_expiry(platform_id, &cookies))
}

/// The cookies that keep each platform signed in.
fn login_cookies(platform_id: &str) -> &'static [&'static str] {
    match account_key(platform_id) {
        "youtube" => &[
            "SID",
            "HSID",
            "SSID",
            "APISID",
            "SAPISID",
            "__Secure-1PSID",
            "__Secure-3PSID",
            "__Secure-1PAPISID",
            "__Secure-3PAPISID",
            "LOGIN_INFO",
        ],
        "instagram" => &["sessionid", "ds_user_id"],
        "tiktok" => &["sessionid", "sessionid_ss", "sid_tt", "sid_guard"],
        "twitter" => &["auth_token", "ct0"],
        "facebook" => &["c_user", "xs"],
        "twitch" => &["auth-token"],
        "vimeo" => &["vimeo"],
        _ => &[],
    }
}

/// When the sign-in stops working: the first of its login cookies to expire. A short-lived
/// telemetry cookie never counts. Without known login cookies, the longest-lived HttpOnly
/// cookie (or any cookie) decides. Session cookies carry no date: `None`.
fn session_expiry(platform_id: &str, cookies: &[(&str, i64, bool)]) -> Option<i64> {
    let dated = || cookies.iter().filter(|(_, at, _)| *at > 0);
    let login = login_cookies(platform_id);
    dated()
        .filter(|(name, _, _)| login.contains(name))
        .map(|(_, at, _)| *at)
        .min()
        .or_else(|| {
            dated()
                .filter(|(_, _, http_only)| *http_only)
                .map(|(_, at, _)| *at)
                .max()
        })
        .or_else(|| dated().map(|(_, at, _)| *at).max())
}

/// Cookies read from the login window, page by page (`host` is the page each list came
/// from). The webview gives the domain without its leading dot, so the scope is inferred:
/// a cookie of a parent domain was set for subdomains; one of the page's own host is
/// host-only, and `__Host-` cookies always are. A cookie seen from two pages is kept once.
fn harvest_entries(
    pages: Vec<(&str, Vec<tauri::webview::cookie::Cookie<'static>>)>,
) -> Vec<NetscapeCookieEntry> {
    let mut entries: Vec<NetscapeCookieEntry> = Vec::new();
    for (host, cookies) in pages {
        for c in cookies {
            let domain = c.domain().unwrap_or("").trim().to_ascii_lowercase();
            if domain.is_empty() {
                continue;
            }
            let include_subdomains =
                !c.name().starts_with("__Host-") && !domain.eq_ignore_ascii_case(host);
            let entry = NetscapeCookieEntry {
                include_subdomains,
                path: c.path().unwrap_or("/").to_string(),
                secure: c.secure().unwrap_or(true),
                expires_unix: c
                    .expires_datetime()
                    .map(|dt| dt.unix_timestamp().max(0) as u64)
                    .unwrap_or(0),
                http_only: c.http_only().unwrap_or(false),
                name: c.name().to_string(),
                value: c.value().to_string(),
                domain,
            };
            if !entries
                .iter()
                .any(|e| e.domain == entry.domain && e.path == entry.path && e.name == entry.name)
            {
                entries.push(entry);
            }
        }
    }
    entries
}

#[cfg(windows)]
fn dpapi_protect(plain: &[u8]) -> Result<Vec<u8>, String> {
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{
        CryptProtectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };
    unsafe {
        let input = CRYPT_INTEGER_BLOB {
            cbData: plain.len() as u32,
            pbData: plain.as_ptr() as *mut u8,
        };
        let entropy = CRYPT_INTEGER_BLOB {
            cbData: DPAPI_ENTROPY.len() as u32,
            pbData: DPAPI_ENTROPY.as_ptr() as *mut u8,
        };
        let mut out = CRYPT_INTEGER_BLOB {
            cbData: 0,
            pbData: std::ptr::null_mut(),
        };
        let ok = CryptProtectData(
            &input,
            std::ptr::null(),
            &entropy,
            std::ptr::null(),
            std::ptr::null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out,
        );
        if ok == 0 {
            let err = std::io::Error::last_os_error();
            return Err(tr!(
                "O Windows não conseguiu criptografar os cookies: {err}",
                "Windows couldn't encrypt the cookies: {err}",
                "Windows no pudo cifrar las cookies: {err}"
            ));
        }
        let blob = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        LocalFree(out.pbData as _);
        Ok(blob)
    }
}

#[cfg(windows)]
fn dpapi_unprotect(blob: &[u8]) -> Result<Vec<u8>, String> {
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{
        CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };
    unsafe {
        let input = CRYPT_INTEGER_BLOB {
            cbData: blob.len() as u32,
            pbData: blob.as_ptr() as *mut u8,
        };
        let entropy = CRYPT_INTEGER_BLOB {
            cbData: DPAPI_ENTROPY.len() as u32,
            pbData: DPAPI_ENTROPY.as_ptr() as *mut u8,
        };
        let mut out = CRYPT_INTEGER_BLOB {
            cbData: 0,
            pbData: std::ptr::null_mut(),
        };
        let ok = CryptUnprotectData(
            &input,
            std::ptr::null_mut(),
            &entropy,
            std::ptr::null(),
            std::ptr::null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out,
        );
        if ok == 0 {
            let err = std::io::Error::last_os_error();
            return Err(tr!(
                "O Windows não conseguiu abrir os cookies salvos: {err}",
                "Windows couldn't open the saved cookies: {err}",
                "Windows no pudo abrir las cookies guardadas: {err}"
            ));
        }
        let plain = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        // Wipe the plaintext the OS handed back before releasing it.
        std::ptr::write_bytes(out.pbData, 0, out.cbData as usize);
        LocalFree(out.pbData as _);
        Ok(plain)
    }
}

/// Formats cookies strictly following the Netscape `cookies.txt` specification expected by `yt-dlp`.
pub fn format_netscape_cookies_txt(entries: &[NetscapeCookieEntry]) -> String {
    let mut out = String::from(
        "# Netscape HTTP Cookie File\n# https://curl.se/docs/http-cookies.html\n# Generated by Boladao\n\n",
    );
    for c in entries {
        // Tabs and line breaks would add lines to the jar (F11-11).
        let clean_dom = c.domain.replace(['\t', '\r', '\n'], "");
        let raw_dom = clean_dom.trim();
        if raw_dom.is_empty() || c.name.trim().is_empty() {
            continue;
        }
        let (domain, include_sub) = if c.include_subdomains || raw_dom.starts_with('.') {
            let dotted = if raw_dom.starts_with('.') {
                raw_dom.to_string()
            } else {
                format!(".{raw_dom}")
            };
            (dotted, "TRUE")
        } else {
            (raw_dom.to_string(), "FALSE")
        };

        let prefix = if c.http_only { "#HttpOnly_" } else { "" };
        let clean_path = c.path.replace(['\t', '\r', '\n'], "");
        let path = if clean_path.is_empty() {
            "/"
        } else {
            clean_path.as_str()
        };
        let secure = if c.secure { "TRUE" } else { "FALSE" };
        // Sanitize tabs/newlines so file structure cannot be broken
        let clean_name = c.name.replace(['\t', '\r', '\n'], "");
        let clean_val = c.value.replace(['\t', '\r', '\n'], "");

        out.push_str(&format!(
            "{prefix}{domain}\t{include_sub}\t{path}\t{secure}\t{}\t{clean_name}\t{clean_val}\n",
            c.expires_unix
        ));
    }
    out
}

pub fn platform_login_urls(platform_id: &str) -> (&'static str, &'static [&'static str]) {
    match platform_id {
        "instagram" => (
            "https://www.instagram.com/accounts/login/",
            &["https://www.instagram.com/"],
        ),
        "tiktok" => (
            "https://www.tiktok.com/login",
            &["https://www.tiktok.com/"],
        ),
        "twitter" => (
            "https://x.com/i/flow/login",
            &["https://x.com/", "https://twitter.com/"],
        ),
        "facebook" => (
            "https://www.facebook.com/login",
            &["https://www.facebook.com/"],
        ),
        "twitch" => (
            "https://www.twitch.tv/login",
            &["https://www.twitch.tv/"],
        ),
        "vimeo" => (
            "https://vimeo.com/log_in",
            &["https://vimeo.com/"],
        ),
        "youtube" | "youtube_music" => (
            "https://accounts.google.com/ServiceLogin?service=youtube&continue=https://www.youtube.com/",
            &["https://www.youtube.com/", "https://music.youtube.com/"],
        ),
        _ => ("https://www.youtube.com/", &["https://www.youtube.com/"]),
    }
}

/// Opens an isolated login window with its own browsing data and ZERO IPC capabilities: a
/// separate `data_directory` on Windows and Linux, a private (non-persistent) session on macOS,
/// where WebKit has no data folders.
pub fn open_isolated_login_window(app: &AppHandle, platform_id: &str) -> Result<String, String> {
    let key = known_key(platform_id)?;
    let label = format!("login-{key}");
    if let Some(existing) = app.get_webview_window(&label) {
        let _ = existing.set_focus();
        return Ok(label);
    }

    let (login_url, _) = platform_login_urls(key);
    let parsed_url: url::Url = login_url
        .parse()
        .map_err(|e: url::ParseError| e.to_string())?;
    let profile_dir = webview_profiles_dir().join(key);
    let _ = private_dir(&profile_dir);

    let ua = if key == "youtube" {
        "Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:133.0) Gecko/20100101 Firefox/133.0"
    } else {
        "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36"
    };

    let display_name = platform_name(key);

    let builder = WebviewWindowBuilder::new(app, &label, WebviewUrl::External(parsed_url))
        .title(tr!(
            "Entre em {display_name} e depois clique em “Concluir login” no Boladão",
            "Sign in to {display_name}, then click “Finish sign-in” in Boladão",
            "Inicia sesión en {display_name} y después haz clic en “Finalizar inicio de sesión” en Boladão"
        ))
        .inner_size(520.0, 680.0)
        .center()
        .background_color(tauri::window::Color(14, 14, 16, 255))
        .user_agent(ua);
    #[cfg(not(target_os = "macos"))]
    let builder = builder.data_directory(profile_dir);
    #[cfg(target_os = "macos")]
    let builder = {
        let _ = profile_dir;
        builder.incognito(true)
    };
    builder.build().map_err(|e| {
        tr!(
            "Não foi possível abrir janela de login: {e}",
            "Couldn't open the sign-in window: {e}",
            "No se pudo abrir la ventana de inicio de sesión: {e}"
        )
    })?;

    Ok(label)
}

/// Reads cookies from the open isolated login window (`cookies_for_url` on Tauri 2.12+, outside any webview callback),
/// writes Netscape `cookies.txt`, and closes the login window.
pub fn harvest_login_window_cookies(
    app: &AppHandle,
    platform_id: &str,
) -> Result<ConnectedAccount, String> {
    let key = known_key(platform_id)?;
    let label = format!("login-{key}");
    let win = app.get_webview_window(&label).ok_or_else(|| {
        tr!(
            "A janela de login não está aberta. Clique em “Entrar” primeiro.",
            "The sign-in window isn't open. Click “Sign in” first.",
            "La ventana de inicio de sesión no está abierta. Haz clic en “Iniciar sesión” primero."
        )
    })?;

    let (_, target_urls) = platform_login_urls(key);
    let mut pages = Vec::new();
    for raw_u in target_urls {
        let parsed: url::Url = raw_u.parse().map_err(|e: url::ParseError| e.to_string())?;
        let host = parsed.host_str().unwrap_or_default().to_owned();
        let cookies = win.cookies_for_url(parsed).map_err(|e| {
            tr!(
                "Falha ao ler os cookies da janela: {e}",
                "Couldn't read the cookies from the window: {e}",
                "No se pudieron leer las cookies de la ventana: {e}"
            )
        })?;
        pages.push((host, cookies));
    }
    let entries = harvest_entries(
        pages
            .iter()
            .map(|(host, cookies)| (host.as_str(), cookies.clone()))
            .collect(),
    );
    let dated = entries
        .iter()
        .map(|e| (e.name.as_str(), e.expires_unix as i64, e.http_only))
        .collect::<Vec<_>>();
    let earliest_exp = session_expiry(key, &dated);

    if entries.is_empty() {
        return Err(tr!("Nenhum cookie encontrado ainda. Conclua o login na janela aberta antes de confirmar.", "No cookies found yet. Finish signing in on the open window before confirming.", "Todavía no hay cookies. Termina de iniciar sesión en la ventana abierta antes de confirmar."));
    }

    let formatted = format_netscape_cookies_txt(&entries);
    save_store_in(&cookies_dir(), key, &formatted)?;
    let _ = win.close();

    Ok(ConnectedAccount {
        platform_id: key.to_string(),
        auth_kind: AccountAuthKind::EmbeddedCookies,
        connected_at: Utc::now(),
        earliest_expiry_ts: earliest_exp,
        cookie_count: entries.len(),
    })
}

/// Imports an existing Netscape `cookies.txt` file chosen by the user.
pub fn import_cookies_txt_file(
    platform_id: &str,
    src_path: &Path,
) -> Result<ConnectedAccount, String> {
    let key = known_key(platform_id)?;
    let raw = fs::read_to_string(src_path).map_err(|e| {
        tr!(
            "Não foi possível ler o arquivo de cookies: {e}",
            "Couldn't read the cookies file: {e}",
            "No se pudo leer el archivo de cookies: {e}"
        )
    })?;

    if netscape_cookie_stats(&raw, key).0 == 0 {
        return Err(tr!(
            "Esse arquivo não parece ser um cookies.txt no formato Netscape.",
            "This file doesn't look like a cookies.txt in Netscape format.",
            "Este archivo no parece un cookies.txt en formato Netscape."
        ));
    }
    let raw = keep_platform(&raw, key);
    let (count, earliest_exp) = netscape_cookie_stats(&raw, key);
    if count == 0 {
        let name = platform_name(key);
        return Err(tr!(
            "Esse arquivo não tem cookies de {name}.",
            "This file has no {name} cookies.",
            "Este archivo no tiene cookies de {name}."
        ));
    }

    save_store_in(&cookies_dir(), key, &raw)?;

    Ok(ConnectedAccount {
        platform_id: key.to_string(),
        auth_kind: AccountAuthKind::ImportedCookiesFile,
        connected_at: Utc::now(),
        earliest_expiry_ts: earliest_exp,
        cookie_count: count,
    })
}

pub fn logout_account(app: Option<&AppHandle>, platform_id: &str) {
    // An unknown id never becomes a path to delete.
    let Ok(key) = known_key(platform_id) else {
        return;
    };
    if let Some(h) = app {
        if let Some(win) = h.get_webview_window(&format!("login-{key}")) {
            let _ = win.close();
        }
    }
    let dir = cookies_dir();
    forget_store(&dir, key);
    let _ = fs::remove_file(legacy_file(&dir, key));
    let _ = fs::remove_dir_all(webview_profiles_dir().join(key));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_valid_netscape_cookies_txt_format() {
        let sample = vec![
            NetscapeCookieEntry {
                domain: ".youtube.com".to_string(),
                include_subdomains: true,
                path: "/".to_string(),
                secure: true,
                expires_unix: 1893456000,
                http_only: true,
                name: "LOGIN_INFO".to_string(),
                value: "AFmmF2swRQIh".to_string(),
            },
            NetscapeCookieEntry {
                domain: "instagram.com".to_string(),
                include_subdomains: false,
                path: "/accounts".to_string(),
                secure: false,
                expires_unix: 0,
                http_only: false,
                name: "csrftoken".to_string(),
                value: "xyz\tclean".to_string(),
            },
        ];

        let txt = format_netscape_cookies_txt(&sample);
        assert!(txt.starts_with("# Netscape HTTP Cookie File\n"));
        let lines: Vec<&str> = txt.lines().collect();
        assert_eq!(
            lines[4],
            "#HttpOnly_.youtube.com\tTRUE\t/\tTRUE\t1893456000\tLOGIN_INFO\tAFmmF2swRQIh"
        );
        assert_eq!(
            lines[5],
            "instagram.com\tFALSE\t/accounts\tFALSE\t0\tcsrftoken\txyzclean"
        );
    }

    const SAMPLE: &str = "# Netscape HTTP Cookie File\n.instagram.com\tTRUE\t/\tTRUE\t1893456000\tsessionid\tSEGREDO-DA-SESSAO\n";

    #[cfg(windows)]
    #[test]
    fn cookies_are_encrypted_at_rest_and_migrated_from_plaintext() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(legacy_file(dir.path(), "instagram"), SAMPLE).unwrap();
        fs::create_dir_all(run_dir(dir.path())).unwrap();
        fs::write(run_dir(dir.path()).join("sobra.txt"), SAMPLE).unwrap();

        migrate_legacy_in(dir.path());

        assert!(
            !legacy_file(dir.path(), "instagram").exists(),
            "o .txt em texto puro precisa sumir"
        );
        assert!(
            !run_dir(dir.path()).exists(),
            "cópias de execução antigas precisam sumir"
        );
        let blob = fs::read(store_file(dir.path(), "instagram")).unwrap();
        assert!(
            !String::from_utf8_lossy(&blob).contains("SEGREDO-DA-SESSAO"),
            "o cookie não pode aparecer no arquivo guardado"
        );
        assert_eq!(
            load_store_in(dir.path(), "instagram").as_deref(),
            Some(SAMPLE)
        );
    }

    /// Without a keychain (the tests never use the real one), the saved cookies and the copy
    /// handed to yt-dlp are readable only by the user.
    #[cfg(unix)]
    #[test]
    fn cookie_files_are_private_without_a_keychain() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        save_store_in(dir.path(), "instagram", SAMPLE).unwrap();
        let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&store_file(dir.path(), "instagram")), 0o600);
        let lease = CookieLease::open_in(dir.path(), "instagram").unwrap();
        assert_eq!(mode(lease.path()), 0o600);
        assert_eq!(
            load_store_in(dir.path(), "instagram").as_deref(),
            Some(SAMPLE)
        );
    }

    #[test]
    fn lease_keeps_refreshed_cookies_and_deletes_the_plaintext_copy() {
        let dir = tempfile::tempdir().unwrap();
        save_store_in(dir.path(), "youtube", SAMPLE).unwrap();

        // yt-dlp refreshed the session: the new jar replaces the stored one.
        let refreshed = format!("{SAMPLE}.youtube.com\tTRUE\t/\tTRUE\t1893456000\tPSIDTS\tnovo\n");
        let lease = CookieLease::open_in(dir.path(), "youtube").unwrap();
        let copy = lease.path().to_path_buf();
        assert_eq!(fs::read_to_string(&copy).unwrap(), SAMPLE);
        fs::write(&copy, &refreshed).unwrap();
        drop(lease);
        assert!(
            !copy.exists(),
            "a cópia em texto puro só existe enquanto o yt-dlp roda"
        );
        assert_eq!(
            load_store_in(dir.path(), "youtube").as_deref(),
            Some(refreshed.as_str())
        );

        // A run killed mid-write leaves a truncated file: the stored cookies must survive.
        let lease = CookieLease::open_in(dir.path(), "youtube").unwrap();
        fs::write(lease.path(), "").unwrap();
        drop(lease);
        assert_eq!(
            load_store_in(dir.path(), "youtube").as_deref(),
            Some(refreshed.as_str())
        );
    }

    #[test]
    fn only_known_platforms_become_file_names() {
        assert_eq!(known_key("youtube"), Ok("youtube"));
        assert_eq!(known_key("youtube_music"), Ok("youtube"));
        for id in [
            "vimeo",
            "twitch",
            "facebook",
            "twitter",
            "tiktok",
            "instagram",
        ] {
            assert_eq!(known_key(id), Ok(id));
        }
        for bad in [
            "..\\..\\x",
            "../x",
            "",
            "youtube/../x",
            "YOUTUBE",
            "dailymotion",
        ] {
            assert!(known_key(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn an_imported_jar_keeps_only_the_platform_domains() {
        let raw = "# Netscape HTTP Cookie File\n.youtube.com\tTRUE\t/\tTRUE\t1900000000\tSID\ta\n#HttpOnly_accounts.google.com\tFALSE\t/\tTRUE\t1900000000\tLSID\tb\n.banco.example\tTRUE\t/\tTRUE\t1900000000\tSID\tbanco\nnotyoutube.com\tFALSE\t/\tTRUE\t0\tx\ty\n";
        let kept = keep_platform(raw, "youtube");
        assert!(kept.contains("\tSID\ta") && kept.contains("\tLSID\tb"));
        assert!(
            !kept.contains("banco") && !kept.contains("notyoutube"),
            "{kept}"
        );
        assert_eq!(netscape_cookie_stats(&kept, "youtube").0, 2);
        assert_eq!(
            netscape_cookie_stats(&keep_platform(raw, "vimeo"), "vimeo").0,
            0
        );
    }

    #[test]
    fn domains_and_paths_cannot_add_lines() {
        let entry = |domain: &str, path: &str| NetscapeCookieEntry {
            domain: domain.into(),
            include_subdomains: false,
            path: path.into(),
            secure: true,
            expires_unix: 0,
            http_only: false,
            name: "a".into(),
            value: "1".into(),
        };
        let txt = format_netscape_cookies_txt(&[
            entry(
                "www.youtube.com",
                "/\n.evil.example\tTRUE\t/\tTRUE\t0\tSID\troubado",
            ),
            entry(
                "www.youtube.com\n.evil.example\tTRUE\t/\tTRUE\t0\tSID\troubado",
                "/",
            ),
        ]);
        assert!(!txt.contains("\n.evil.example"), "{txt}");
        assert_eq!(netscape_cookie_stats(&txt, "youtube").0, 2, "{txt}");
    }

    #[test]
    fn two_runs_that_end_together_keep_both_refreshed_cookies() {
        let line = |name: &str, value: &str| {
            format!(".youtube.com\tTRUE\t/\tTRUE\t1893456000\t{name}\t{value}\n")
        };
        let base = format!(
            "# Netscape HTTP Cookie File\n{}{}{}",
            line("A", "1"),
            line("B", "1"),
            line("C", "1")
        );
        let dir = tempfile::tempdir().unwrap();
        save_store_in(dir.path(), "youtube", &base).unwrap();
        let first = CookieLease::open_in(dir.path(), "youtube").unwrap();
        let second = CookieLease::open_in(dir.path(), "youtube").unwrap();
        // Each run rotates a different cookie; the second one also drops C.
        let one = base.replace(&line("A", "1"), &line("A", "2"));
        let two = base
            .replace(&line("B", "1"), &line("B", "2"))
            .replace(&line("C", "1"), "");
        fs::write(first.path(), &one).unwrap();
        fs::write(second.path(), &two).unwrap();
        drop(first);
        drop(second);
        let saved = load_store_in(dir.path(), "youtube").unwrap();
        assert!(saved.contains(&line("A", "2")), "{saved}");
        assert!(saved.contains(&line("B", "2")), "{saved}");
        assert!(!saved.contains("\tC\t"), "{saved}");
        assert_eq!(netscape_cookie_stats(&saved, "youtube").0, 2);
    }

    #[test]
    fn host_only_cookies_stay_on_their_host() {
        use tauri::webview::cookie::Cookie;
        let c = |name: &'static str, domain: &'static str| {
            Cookie::build((name, "v"))
                .domain(domain)
                .path("/")
                .secure(true)
                .build()
        };
        let entries = harvest_entries(vec![
            (
                "www.youtube.com",
                vec![
                    c("SID", ".youtube.com"),
                    c("VISITOR_INFO1_LIVE", "www.youtube.com"),
                    c("__Host-GAPS", "www.youtube.com"),
                ],
            ),
            ("music.youtube.com", vec![c("SID", ".youtube.com")]),
        ]);
        let scope = |name: &str| {
            entries
                .iter()
                .find(|e| e.name == name)
                .map(|e| (e.domain.clone(), e.include_subdomains))
        };
        assert_eq!(scope("SID"), Some(("youtube.com".into(), true)));
        assert_eq!(
            scope("VISITOR_INFO1_LIVE"),
            Some(("www.youtube.com".into(), false))
        );
        assert_eq!(
            scope("__Host-GAPS"),
            Some(("www.youtube.com".into(), false))
        );
        assert_eq!(
            entries.iter().filter(|e| e.name == "SID").count(),
            1,
            "a cookie seen from two pages is kept once"
        );
        let txt = format_netscape_cookies_txt(&entries);
        assert!(txt.contains("\nwww.youtube.com\tFALSE\t/\tTRUE\t0\t__Host-GAPS\tv\n"));
        assert!(txt.contains("\n.youtube.com\tTRUE\t/\tTRUE\t0\tSID\tv\n"));
    }

    #[test]
    fn the_account_lasts_as_long_as_its_login_cookies() {
        let now = 1_800_000_000i64;
        let youtube = [
            ("GPS", now + 1800, false),
            ("PREF", now + 63_072_000, false),
            ("SAPISID", now + 31_536_000, false),
            ("__Secure-3PSID", now + 31_000_000, true),
        ];
        assert_eq!(session_expiry("youtube", &youtube), Some(now + 31_000_000));
        // Unknown platform: the longest-lived HttpOnly cookie, never a telemetry one.
        let other = [
            ("tracker", now + 600, false),
            ("sess", now + 2_592_000, true),
        ];
        assert_eq!(session_expiry("dailymotion", &other), Some(now + 2_592_000));
        assert_eq!(session_expiry("youtube", &[("SID", 0, true)]), None);
        let raw = "# Netscape HTTP Cookie File\n.youtube.com\tTRUE\t/\tTRUE\t1800001800\tGPS\t1\n#HttpOnly_.youtube.com\tTRUE\t/\tTRUE\t1831000000\t__Secure-3PSID\tx\n";
        assert_eq!(netscape_cookie_stats(raw, "youtube"), (2, Some(1831000000)));
    }

    #[cfg(unix)]
    #[test]
    fn cookie_folders_are_private() {
        use std::os::unix::fs::PermissionsExt;
        let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
        let dir = tempfile::tempdir().unwrap();
        let nested = dir.path().join("cookies").join("run");
        private_dir(&nested).unwrap();
        assert_eq!(mode(&dir.path().join("cookies")), 0o700);
        assert_eq!(mode(&nested), 0o700);
        let old = dir.path().join("antiga");
        fs::create_dir(&old).unwrap();
        fs::set_permissions(&old, fs::Permissions::from_mode(0o755)).unwrap();
        private_dir(&old).unwrap();
        assert_eq!(
            mode(&old),
            0o700,
            "a folder from an older version is closed too"
        );
        let lease_dir = dir.path().join("store");
        save_store_in(&lease_dir, "instagram", SAMPLE).unwrap();
        let lease = CookieLease::open_in(&lease_dir, "instagram").unwrap();
        assert_eq!(mode(&run_dir(&lease_dir)), 0o700);
        drop(lease);
    }
}
