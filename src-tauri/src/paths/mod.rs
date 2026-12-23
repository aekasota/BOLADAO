use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

pub const APP_NAME: &str = "Boladão";
pub const APP_SLUG: &str = "Boladao";
pub const TEMP_SUBDIR_NAME: &str = ".boladao-tmp";

/// Name of the app's own folders: `Boladao` on Windows and macOS, `boladao` on Linux (XDG habit).
#[cfg(target_os = "linux")]
const DATA_DIR_NAME: &str = "boladao";
#[cfg(not(target_os = "linux"))]
const DATA_DIR_NAME: &str = APP_SLUG;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CollisionPolicy {
    KeepBoth,
    Overwrite,
    Skip,
}

impl Default for CollisionPolicy {
    fn default() -> Self {
        Self::KeepBoth
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum TemplateToken {
    MediaType,
    Platform,
    Creator,
    PlaylistOrAlbum,
    PlaylistIndex,
    Title,
    TrackOrTitle,
    Id,
    Year,
    Month,
    Literal(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlatformPathRule {
    pub platform: String,
    pub enabled: bool,
    pub custom_root: Option<PathBuf>,
    pub template: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PathPreviewSample {
    pub media_type: String,
    pub platform: String,
    pub creator: String,
    pub playlist: Option<String>,
    pub index: Option<u32>,
    pub title: String,
    pub track: Option<String>,
    pub id: String,
    pub year: String,
    pub month: String,
    pub ext: String,
}

impl Default for PathPreviewSample {
    fn default() -> Self {
        Self {
            media_type: tr!("Vídeos", "Videos", "Videos"),
            platform: "YouTube".to_string(),
            creator: tr!("Canal Exemplo", "Example Channel", "Canal de ejemplo"),
            playlist: Some(tr!("Favoritos", "Favorites", "Favoritos")),
            index: Some(1),
            title: tr!("Vídeo de Teste", "Test Video", "Video de prueba"),
            track: Some(tr!("Faixa de Teste", "Test Track", "Pista de prueba")),
            id: "dQw4w9WgXcQ".to_string(),
            year: "2026".to_string(),
            month: "11".to_string(),
            ext: "mp4".to_string(),
        }
    }
}

/// settings.json and boladao.db: `%APPDATA%\Boladao`, `~/Library/Application Support/Boladao`
/// on macOS, `~/.config/boladao` on Linux.
pub fn app_config_dir() -> PathBuf {
    #[cfg(windows)]
    let base = env::var_os("APPDATA")
        .map(PathBuf::from)
        .or_else(|| {
            env::var_os("USERPROFILE").map(|p| PathBuf::from(p).join("AppData").join("Roaming"))
        })
        .unwrap_or_else(|| PathBuf::from("."));
    #[cfg(not(windows))]
    let base = dirs::config_dir().unwrap_or_else(|| user_home().join(".config"));
    let dir = base.join(if cfg!(feature = "local-preview") {
        "Boladao-Preview"
    } else {
        DATA_DIR_NAME
    });
    let _ = fs::create_dir_all(&dir);
    dir
}

/// Extracted engines, cookies, Whisper models and the media cache: `%LOCALAPPDATA%\Boladao`,
/// `~/Library/Application Support/Boladao` on macOS, `~/.local/share/boladao` on Linux.
pub fn app_local_dir() -> PathBuf {
    #[cfg(windows)]
    let base = env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .or_else(|| {
            env::var_os("USERPROFILE").map(|p| PathBuf::from(p).join("AppData").join("Local"))
        })
        .unwrap_or_else(|| PathBuf::from("."));
    #[cfg(not(windows))]
    let base = dirs::data_local_dir().unwrap_or_else(|| user_home().join(".local").join("share"));
    let dir = base.join(if cfg!(feature = "local-preview") {
        "Boladao-Preview"
    } else {
        DATA_DIR_NAME
    });
    let _ = fs::create_dir_all(&dir);
    dir
}

/// The user's home folder.
pub fn user_home() -> PathBuf {
    #[cfg(windows)]
    let home = env::var_os("USERPROFILE").map(PathBuf::from);
    #[cfg(not(windows))]
    let home = dirs::home_dir();
    home.unwrap_or_else(|| PathBuf::from("."))
}

/// Address of a file served by the app's own media protocol (thumbnails, waveforms,
/// spectrograms). WebView2 reaches custom protocols through `http://<name>.localhost`; WebKit on
/// Linux and macOS uses the scheme itself.
pub fn local_media_url(kind: &str, file_name: &str) -> String {
    #[cfg(windows)]
    let origin = "http://boladaomedia.localhost";
    #[cfg(not(windows))]
    let origin = "boladaomedia://localhost";
    format!("{origin}/{kind}/{file_name}")
}

#[cfg(windows)]
fn known_folder_path(rfid: &windows_sys::core::GUID) -> Option<PathBuf> {
    unsafe {
        use windows_sys::Win32::UI::Shell::SHGetKnownFolderPath;
        let mut raw_ptr: *mut u16 = std::ptr::null_mut();
        let hr = SHGetKnownFolderPath(rfid, 0, std::ptr::null_mut(), &mut raw_ptr);
        if hr != 0 || raw_ptr.is_null() {
            return None;
        }
        let mut len = 0usize;
        while *raw_ptr.add(len) != 0 {
            len += 1;
        }
        let slice = std::slice::from_raw_parts(raw_ptr, len);
        let s = String::from_utf16_lossy(slice);
        // Free CoTaskMem
        extern "system" {
            fn CoTaskMemFree(pv: *const std::ffi::c_void);
        }
        CoTaskMemFree(raw_ptr as *const _);
        Some(PathBuf::from(s))
    }
}

/// The system's Music folder (localized on Linux, through the XDG user folders) plus `Boladão`.
pub fn default_music_root() -> PathBuf {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::Shell::FOLDERID_Music;
        if let Some(music) = known_folder_path(&FOLDERID_Music) {
            return music.join(APP_NAME);
        }
    }
    #[cfg(not(windows))]
    if let Some(music) = dirs::audio_dir() {
        return music.join(APP_NAME);
    }
    user_home().join("Music").join(APP_NAME)
}

/// The system's Videos folder (Movies on macOS) plus `Boladão`.
pub fn default_video_root() -> PathBuf {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::Shell::FOLDERID_Videos;
        if let Some(videos) = known_folder_path(&FOLDERID_Videos) {
            return videos.join(APP_NAME);
        }
    }
    #[cfg(not(windows))]
    if let Some(videos) = dirs::video_dir() {
        return videos.join(APP_NAME);
    }
    let folder = if cfg!(target_os = "macos") {
        "Movies"
    } else {
        "Videos"
    };
    user_home().join(folder).join(APP_NAME)
}

pub fn desktop_dir() -> PathBuf {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::Shell::FOLDERID_Desktop;
        if let Some(desktop) = known_folder_path(&FOLDERID_Desktop) {
            return desktop;
        }
    }
    #[cfg(not(windows))]
    if let Some(desktop) = dirs::desktop_dir() {
        return desktop;
    }
    user_home().join("Desktop")
}

pub fn start_menu_programs_dir() -> PathBuf {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::Shell::FOLDERID_Programs;
        if let Some(progs) = known_folder_path(&FOLDERID_Programs) {
            return progs;
        }
    }
    env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
        .join("Microsoft")
        .join("Windows")
        .join("Start Menu")
        .join("Programs")
}

pub fn default_install_dir() -> PathBuf {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::Shell::FOLDERID_LocalAppData;
        if let Some(local) = known_folder_path(&FOLDERID_LocalAppData) {
            return local.join("Programs").join(APP_NAME);
        }
    }
    env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
        .join("Programs")
        .join(APP_NAME)
}

/// Checks for legacy `yt2` `config.json` next to the `.exe` or in `%USERPROFILE%\Documents\h\yt2\config.json`.
pub fn detect_legacy_yt2_music_folder() -> Option<(PathBuf, PathBuf)> {
    let mut candidates = Vec::new();
    if let Ok(exe) = env::current_exe() {
        if let Some(parent) = exe.parent() {
            candidates.push(parent.join("config.json"));
        }
    }
    if let Some(profile) = env::var_os("USERPROFILE") {
        candidates.push(
            PathBuf::from(profile)
                .join("Documents")
                .join("h")
                .join("yt2")
                .join("config.json"),
        );
    }

    #[derive(Deserialize)]
    struct LegacyYt2Config {
        destination_folder: Option<String>,
    }

    for cfg_path in candidates {
        if cfg_path.is_file() {
            if let Ok(raw) = fs::read_to_string(&cfg_path) {
                let clean_raw = raw.trim_start_matches('\u{feff}');
                if let Ok(parsed) = serde_json::from_str::<LegacyYt2Config>(clean_raw) {
                    if let Some(dest) = parsed.destination_folder {
                        let trimmed = dest.trim();
                        if !trimmed.is_empty() {
                            return Some((PathBuf::from(trimmed), cfg_path));
                        }
                    }
                }
            }
        }
    }
    None
}

/// Free bytes the user can write on the volume holding `target_dir` (`GetDiskFreeSpaceExW` on
/// Windows, `statvfs` elsewhere).
pub fn free_disk_bytes(target_dir: &Path) -> Option<u64> {
    // Walk up until we find an existing ancestor or drive root
    let mut probe = target_dir.to_path_buf();
    while !probe.exists() {
        if let Some(parent) = probe.parent() {
            if parent == probe {
                break;
            }
            probe = parent.to_path_buf();
        } else {
            break;
        }
    }
    if !probe.exists() {
        probe = env::current_dir().ok()?;
    }

    #[cfg(windows)]
    unsafe {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;

        let wide: Vec<u16> = probe
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let mut free_available: u64 = 0;
        let mut total_bytes: u64 = 0;
        let mut total_free: u64 = 0;
        let ok = GetDiskFreeSpaceExW(
            wide.as_ptr(),
            &mut free_available,
            &mut total_bytes,
            &mut total_free,
        );
        if ok != 0 {
            return Some(free_available);
        }
        None
    }

    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        let path = std::ffi::CString::new(probe.as_os_str().as_bytes()).ok()?;
        let mut stats = std::mem::MaybeUninit::<libc::statvfs>::uninit();
        // SAFETY: `path` is a valid C string and `statvfs` fills `stats` when it returns 0.
        if unsafe { libc::statvfs(path.as_ptr(), stats.as_mut_ptr()) } != 0 {
            return None;
        }
        // SAFETY: initialized by the successful call above.
        let stats = unsafe { stats.assume_init() };
        (stats.f_bavail as u64).checked_mul(stats.f_frsize as u64)
    }
}

pub fn extract_drive_label(path: &Path) -> String {
    let s = path.to_string_lossy();
    if s.len() >= 2 && s.as_bytes()[1] == b':' {
        s[..2].to_uppercase()
    } else {
        path.display().to_string()
    }
}

/// Sanitizes a single Windows path segment (removes forbidden characters, trailing dots/spaces,
/// and prefixes reserved DOS device names such as `CON`, `NUL`, `COM1`, `LPT1`).
pub fn sanitize_windows_component(raw: &str) -> String {
    let mut cleaned = String::with_capacity(raw.len());
    for ch in raw.chars() {
        let invalid =
            matches!(ch, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') || (ch as u32) < 32;
        if invalid {
            cleaned.push('_');
        } else {
            cleaned.push(ch);
        }
    }
    let trimmed = cleaned.trim_matches(|c: char| c == ' ' || c == '.');
    let candidate = if trimmed.is_empty() { "_" } else { trimmed };

    let stem = candidate
        .split('.')
        .next()
        .unwrap_or(candidate)
        .trim()
        .to_ascii_uppercase();

    // Devices of every Windows still supported, Windows 10's superscript ports and console
    // buffers included (F11-10).
    let is_reserved = matches!(
        stem.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "CONIN$"
            | "CONOUT$"
            | "COM0"
            | "COM¹"
            | "COM²"
            | "COM³"
            | "LPT0"
            | "LPT¹"
            | "LPT²"
            | "LPT³"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    );

    if is_reserved {
        format!("_{candidate}")
    } else {
        candidate.to_string()
    }
}

/// Longest text the app puts in a file name, in the unit the disk counts: UTF-16 on Windows,
/// bytes on Linux and macOS, where a name holds 255 and each letter takes up to 4. The rest is
/// for the id, the number, the extension and the suffixes of a download in progress
/// (`.f137.mp4.part-Frag12.part`).
pub(crate) const NAME_TEXT_MAX: usize = 180;

/// The longest start of `text` that takes at most `max` units of a file name.
pub(crate) fn clip_name(text: &str, max: usize) -> &str {
    let mut used = 0;
    let cut = text.char_indices().find(|(_, c)| {
        used += if cfg!(windows) {
            c.len_utf16()
        } else {
            c.len_utf8()
        };
        used > max
    });
    cut.map_or(text, |(at, _)| &text[..at])
}

/// How yt-dlp writes a text field (`%(title)s`). On Linux and macOS it is cut at
/// `NAME_TEXT_MAX` bytes: `--trim-filenames` counts characters, and 80 of the "bold" letters
/// many titles use, or of emoji, are 320 bytes, which no disk there takes.
const TEXT_FIELD: &str = if cfg!(windows) { "s" } else { ".180B" };

/// Converts a user-friendly template string with `{placeholders}` into a valid `yt-dlp` `--output` template
/// with robust field fallbacks (`%(artist,creator,uploader,channel|Desconhecido)s`, etc.).
///
/// Supported placeholders:
/// Template tokens in English and Spanish, mapped to the original Portuguese ones, so a template
/// keeps working whatever language it was written in.
const TOKEN_ALIASES: &[(&str, &str)] = &[
    ("{type}", "{tipo}"),
    ("{platform}", "{plataforma}"),
    ("{channel}", "{canal}"),
    ("{artist}", "{artista}"),
    ("{álbum}", "{album}"),
    ("{title}", "{titulo}"),
    ("{título}", "{titulo}"),
    ("{track}", "{faixa}"),
    ("{pista}", "{faixa}"),
    ("{year}", "{ano}"),
    ("{año}", "{ano}"),
    ("{month}", "{mes}"),
];

/// Normalizes separators (`\` and `/` both become the system's own) and rewrites English and
/// Spanish tokens to the canonical ones.
pub fn canonical_template(template: &str) -> String {
    let mut out = template.replace(['/', '\\'], std::path::MAIN_SEPARATOR_STR);
    for (alias, canonical) in TOKEN_ALIASES {
        out = out.replace(alias, canonical);
    }
    out
}

/// yt-dlp field for the title, with the "untitled" fallback of the interface language.
pub fn untitled_template() -> String {
    format!(
        "%(title|{}){TEXT_FIELD}",
        tr!("Sem título", "Untitled", "Sin título")
    )
}

/// `{tipo}`, `{plataforma}`, `{canal}`, `{artista}`, `{playlist}`, `{album}`,
/// `{nn}`, `{titulo}`, `{faixa}`, `{id}`, `{ano}`, `{mes}`
pub fn compile_ytdlp_output_template(template: &str) -> String {
    let normalized = canonical_template(template);
    // Fallbacks for metadata the site does not provide, in the interface language.
    let kind = format!("%(boladao_kind|{})s", tr!("Mídia", "Media", "Medios"));
    let channel = format!(
        "%(channel,uploader,creator,artist|{}){TEXT_FIELD}",
        tr!("Canal", "Channel", "Canal")
    );
    let artist = format!(
        "%(artist,creator,uploader,channel|{}){TEXT_FIELD}",
        tr!("Artista", "Artist", "Artista")
    );
    let loose = format!(
        "%(playlist_title,album|{}){TEXT_FIELD}",
        tr!("Avulsos", "Loose", "Sueltos")
    );
    let title = untitled_template();
    let track = format!(
        "%(track,title|{}){TEXT_FIELD}",
        tr!("Faixa", "Track", "Pista")
    );
    let album = format!("%(album,playlist_title|Singles){TEXT_FIELD}");
    let replacements: &[(&str, &str)] = &[
        ("{tipo}", &kind),
        ("{plataforma}", "%(extractor_key|Web)s"),
        ("{canal}", &channel),
        ("{artista}", &artist),
        ("{playlist}", &loose),
        ("{album}", &album),
        ("{nn}", "%(playlist_index|01)02d"),
        ("{titulo}", &title),
        ("{faixa}", &track),
        ("{id}", "%(id)s"),
        ("{ano}", "%(upload_date>%Y,release_year|2026)s"),
        ("{mes}", "%(upload_date>%m|01)s"),
    ];

    let mut out = normalized;
    for (token, ytdlp_expr) in replacements {
        out = out.replace(token, ytdlp_expr);
    }
    // Strip leading slashes so `--paths home:<root>` stays authoritative
    let out = out
        .trim_start_matches(std::path::MAIN_SEPARATOR)
        .to_string();
    if out.ends_with(".%(ext)s") {
        out
    } else {
        format!("{out}.%(ext)s")
    }
}

/// Computes a safe `--trim-filenames` value considering root path depth and Windows MAX_PATH (259 chars).
/// Linux and macOS have no such path limit: there each text field is also cut by bytes
/// (`TEXT_FIELD`).
pub fn compute_safe_trim_length(root_dir: &Path, template: &str) -> usize {
    if cfg!(not(windows)) {
        return 80;
    }
    let root_len = root_dir.to_string_lossy().chars().count();
    let depth = template
        .matches('\\')
        .count()
        .saturating_add(template.matches('/').count());
    // Leave comfortable headroom inside classic 259-char Win32 limit for `.part` / `.ytdl` / `(2)` suffixes
    let available = 235usize.saturating_sub(root_len + depth * 12);
    available.clamp(40, 180)
}

/// Renders a live human-readable preview of the final resolved path for the UI.
pub fn preview_output_path(root_dir: &Path, template: &str, sample: &PathPreviewSample) -> PathBuf {
    let playlist_val = sample
        .playlist
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("Singles");
    let track_val = sample
        .track
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(&sample.title);
    let idx_str = format!("{:02}", sample.index.unwrap_or(1));

    let mut map = HashMap::new();
    map.insert("{tipo}", sample.media_type.as_str());
    map.insert("{plataforma}", sample.platform.as_str());
    map.insert("{canal}", sample.creator.as_str());
    map.insert("{artista}", sample.creator.as_str());
    map.insert("{playlist}", playlist_val);
    map.insert("{album}", playlist_val);
    map.insert("{nn}", idx_str.as_str());
    map.insert("{titulo}", sample.title.as_str());
    map.insert("{faixa}", track_val);
    map.insert("{id}", sample.id.as_str());
    map.insert("{ano}", sample.ano_or_default());
    map.insert("{mes}", sample.mes_or_default());

    let mut rendered = canonical_template(template);
    for (k, v) in map {
        rendered = rendered.replace(k, v);
    }

    let trim_limit = compute_safe_trim_length(root_dir, template);
    let mut final_path = root_dir.to_path_buf();
    let segments: Vec<&str> = rendered
        .split(std::path::MAIN_SEPARATOR)
        .filter(|s| !s.trim().is_empty())
        .collect();

    for (i, seg) in segments.iter().enumerate() {
        let mut clean = sanitize_windows_component(seg);
        if clean.chars().count() > trim_limit {
            clean = clean.chars().take(trim_limit).collect();
        }
        if cfg!(not(windows)) {
            clean.truncate(clip_name(&clean, NAME_TEXT_MAX).len());
        }
        if i + 1 == segments.len() {
            let ext = sample.ext.trim_start_matches('.');
            final_path.push(format!("{clean}.{ext}"));
        } else {
            final_path.push(clean);
        }
    }
    final_path
}

impl PathPreviewSample {
    fn ano_or_default(&self) -> &str {
        if self.year.is_empty() {
            "2026"
        } else {
            &self.year
        }
    }
    fn mes_or_default(&self) -> &str {
        if self.month.is_empty() {
            "01"
        } else {
            &self.month
        }
    }
}

/// Moves every file a "Keep both" job left in its own folder into `root`, keeping the
/// subfolders, and returns each file's old and new path. When any of them would land on an
/// existing file, the whole set takes the first free ` (n)`, so a video and its subtitles keep
/// matching names (`clip (2).mp4`, `clip (2).pt.srt`).
pub fn deliver_keeping_both(
    staging: &Path,
    root: &Path,
    primary_stem: &str,
) -> std::io::Result<Vec<(PathBuf, PathBuf)>> {
    let mut staged = Vec::new();
    collect_files(staging, &mut staged)?;
    let targets: Vec<(PathBuf, PathBuf)> = staged
        .into_iter()
        .filter_map(|from| {
            let to = root.join(from.strip_prefix(staging).ok()?);
            Some((from, to))
        })
        .collect();

    use std::io::{Error, ErrorKind};
    if targets.is_empty() {
        return Err(Error::new(ErrorKind::NotFound, "empty staging"));
    }
    for (_, to) in &targets {
        if let Some(parent) = to.parent() {
            fs::create_dir_all(parent)?;
        }
    }
    let mut moved = Vec::with_capacity(targets.len());
    'reserve: for n in 1..=10000 {
        for (from, to) in &targets {
            let dest = if n == 1 {
                to.clone()
            } else {
                numbered(to, n, primary_stem)
            };
            // A link reserves the name atomically. On volumes without links,
            // use exclusive creation, keeping the entire staging group until success.
            let result = publish_exclusive(from, &dest);
            if let Err(e) = result {
                for (_, reserved) in moved.drain(..) {
                    let _ = fs::remove_file(reserved);
                }
                if e.kind() == ErrorKind::AlreadyExists && n < 10000 {
                    continue 'reserve;
                }
                return Err(e);
            }
            moved.push((from.clone(), dest));
        }
        break;
    }
    for (from, _) in &moved {
        let _ = fs::remove_file(from);
        for dir in from
            .ancestors()
            .skip(1)
            .take_while(|d| d.starts_with(staging))
        {
            if fs::remove_dir(dir).is_err() {
                break;
            }
        }
    }
    Ok(moved)
}

/// `clip.pt.srt` -> `clip (2).pt.srt` for files named after the main one (`clip`); any other file
/// takes the number before its extension (`01 - Intro.mp4` -> `01 - Intro (2).mp4`).
fn numbered(path: &Path, n: u32, primary_stem: &str) -> PathBuf {
    let name = path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let renamed = match name.strip_prefix(primary_stem) {
        Some(rest) if !primary_stem.is_empty() && (rest.is_empty() || rest.starts_with('.')) => {
            format!("{primary_stem} ({n}){rest}")
        }
        _ => match name.rsplit_once('.') {
            Some((stem, ext)) if !stem.is_empty() => format!("{stem} ({n}).{ext}"),
            _ => format!("{name} ({n})"),
        },
    };
    path.with_file_name(renamed)
}

/// Whether `a` and `b` are the same file. The disk may spell a name its own way (another case on
/// Windows; on a Mac's HFS+ disk, "ã" as "a" plus a combining tilde), so text alone is not enough.
pub(crate) fn same_path(a: &Path, b: &Path) -> bool {
    a == b
        || cfg!(windows) && a.as_os_str().eq_ignore_ascii_case(b.as_os_str())
        || crate::studio::same_file(a, b)
}

fn collect_files(dir: &Path, out: &mut Vec<PathBuf>) -> std::io::Result<()> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    for entry in entries {
        let path = entry?.path();
        let kind = fs::symlink_metadata(&path)?.file_type();
        if !kind.is_dir() && !kind.is_file() {
            return Err(std::io::ErrorKind::InvalidData.into());
        }
        if kind.is_dir() {
            collect_files(&path, out)?;
        } else {
            out.push(path);
        }
    }
    Ok(())
}

/// Whether `path` was created before `moment` (false when it is missing). A disk that keeps no
/// creation time (an NTFS one mounted by ntfs-3g, some network ones) answers by the last change,
/// which some round down by up to 2 s: a file the app has just written is never older than that.
pub fn created_before(path: &Path, moment: std::time::SystemTime) -> bool {
    let Ok(meta) = fs::metadata(path) else {
        return false;
    };
    match (meta.created(), meta.modified()) {
        (Ok(created), _) => created < moment,
        (_, Ok(changed)) => changed + std::time::Duration::from_secs(2) < moment,
        _ => false,
    }
}

/// Never infer ownership of leftover downloads from the queue alone.
pub fn cleanup_stale_temp_dirs(roots: &[PathBuf]) {
    for root in roots {
        let tmp = root.join(TEMP_SUBDIR_NAME);
        if tmp.is_dir() {
            let _ = fs::remove_dir(&tmp);
        }
    }
}

/// Program that opens files and links with the user's default app: `open` on macOS,
/// `xdg-open` on Linux.
#[cfg(unix)]
const OPENER: &str = if cfg!(target_os = "macos") {
    "/usr/bin/open"
} else {
    "xdg-open"
};

/// A program of the system, without what an AppImage puts in the environment.
#[cfg(unix)]
pub(crate) fn system_command(program: &str) -> std::process::Command {
    #[allow(unused_mut)]
    let mut cmd = std::process::Command::new(program);
    #[cfg(target_os = "linux")]
    for (name, value) in crate::winproc::appimage_leftovers() {
        match value {
            Some(value) => cmd.env(name, value),
            None => cmd.env_remove(name),
        };
    }
    cmd
}

/// Starts `program` without waiting for it; a thread reaps it so it never lingers as a zombie.
#[cfg(unix)]
fn spawn_detached(program: &str, args: &[&std::ffi::OsStr]) -> std::io::Result<()> {
    use std::process::Stdio;
    let mut child = system_command(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

/// Opens a file with the default OS handler (`ShellExecute`, `open`, `xdg-open`).
pub fn open_file_default(path: &Path) -> Result<(), String> {
    if !path.is_file() {
        return Err(tr!(
            "Arquivo não encontrado no disco.",
            "File not found on disk.",
            "Archivo no encontrado en el disco."
        ));
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::UI::{
            Shell::{ShellExecuteW, SE_ERR_NOASSOC},
            WindowsAndMessaging::SW_SHOWNORMAL,
        };
        let absolute = std::path::absolute(path).map_err(|e| e.to_string())?;
        let wide: Vec<_> = dunce::simplified(&absolute)
            .as_os_str()
            .encode_wide()
            .chain(Some(0))
            .collect();
        let _com = ShellApartment::enter()?;
        // Hand the path directly to the registered app, including packaged Windows
        // players. No command line or URL parsing of spaces, #, % or Unicode.
        let result = unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                std::ptr::null(),
                wide.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                SW_SHOWNORMAL,
            ) as isize
        };
        if result > 32 {
            Ok(())
        } else if result == SE_ERR_NOASSOC as isize {
            Err(tr!(
                "Escolha um aplicativo padrão para esse formato no Windows.",
                "Choose a default Windows app for this format.",
                "Elige una aplicación predeterminada en Windows para este formato."
            ))
        } else {
            Err(tr!(
                "O Windows não conseguiu abrir o arquivo (código {result}).",
                "Windows couldn't open the file (code {result}).",
                "Windows no pudo abrir el archivo (código {result})."
            ))
        }
    }
    #[cfg(unix)]
    {
        // An absolute path starts with `/`, so `open` and `xdg-open` never take it for an option.
        std::path::absolute(path)
            .and_then(|path| spawn_detached(OPENER, &[path.as_os_str()]))
            .map_err(|e| {
                tr!(
                    "Falha ao abrir arquivo: {e}",
                    "Couldn't open the file: {e}",
                    "No se pudo abrir el archivo: {e}"
                )
            })
    }
}

/// Opens an `https://` link in the default browser.
pub fn open_url_default(url: &str) -> Result<(), String> {
    if !url.starts_with("https://") {
        return Err(tr!("Link inválido.", "Invalid link.", "Enlace no válido."));
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        std::process::Command::new("rundll32.exe")
            .arg("url.dll,FileProtocolHandler")
            .arg(url)
            .creation_flags(crate::winproc::CREATE_NO_WINDOW_FLAG)
            .spawn()
            .map_err(|e| {
                tr!(
                    "Falha ao abrir o navegador: {e}",
                    "Couldn't open the browser: {e}",
                    "No se pudo abrir el navegador: {e}"
                )
            })?;
        Ok(())
    }
    #[cfg(unix)]
    {
        spawn_detached(OPENER, &[std::ffi::OsStr::new(url)]).map_err(|e| {
            tr!(
                "Falha ao abrir o navegador: {e}",
                "Couldn't open the browser: {e}",
                "No se pudo abrir el navegador: {e}"
            )
        })
    }
}

#[cfg(windows)]
fn explorer_target(path: &Path) -> Option<(PathBuf, bool)> {
    if path.as_os_str().is_empty() {
        return None;
    }
    let absolute = std::path::absolute(path).ok()?;
    let path = dunce::simplified(&absolute);
    if path.is_file() {
        Some((path.to_owned(), true))
    } else if path.is_dir() {
        Some((path.to_owned(), false))
    } else {
        path.parent()
            .filter(|p| p.is_dir())
            .map(|p| (p.to_owned(), false))
    }
}

#[cfg(windows)]
struct ShellApartment(bool);

#[cfg(windows)]
impl ShellApartment {
    fn enter() -> Result<Self, String> {
        use windows_sys::Win32::{
            Foundation::RPC_E_CHANGED_MODE,
            System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED},
        };
        // RPC_E_CHANGED_MODE means this thread already belongs to another apartment.
        let hr = unsafe { CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32) };
        if hr < 0 && hr != RPC_E_CHANGED_MODE {
            return Err(std::io::Error::from_raw_os_error(hr).to_string());
        }
        Ok(Self(hr >= 0))
    }
}

#[cfg(windows)]
impl Drop for ShellApartment {
    fn drop(&mut self) {
        if self.0 {
            // Balance both S_OK and S_FALSE on the calling thread.
            unsafe { windows_sys::Win32::System::Com::CoUninitialize() };
        }
    }
}

#[cfg(windows)]
fn select_in_shell(path: &Path) -> bool {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::{
        System::Com::CoTaskMemFree,
        UI::Shell::{SHOpenFolderAndSelectItems, SHParseDisplayName},
    };
    let wide: Vec<_> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    // Explorer parses a quoted "/select,path with spaces" as one invalid switch.
    // Give the Shell an absolute item identifier instead of a command line.
    let Ok(_com) = ShellApartment::enter() else {
        return false;
    };
    unsafe {
        let mut item = std::ptr::null_mut();
        let parsed = SHParseDisplayName(
            wide.as_ptr(),
            std::ptr::null_mut(),
            &mut item,
            0,
            std::ptr::null_mut(),
        );
        let shown = parsed >= 0
            && !item.is_null()
            && SHOpenFolderAndSelectItems(item, 0, std::ptr::null(), 0) >= 0;
        CoTaskMemFree(item.cast());
        shown
    }
}

/// Shows the file selected in the system's file manager: native Shell selection on
/// Windows, Finder (`open -R`) on macOS, and on Linux the file manager's `ShowItems` (GNOME
/// Files, Dolphin, Nemo...), falling back to opening the folder.
pub fn reveal_in_explorer(path: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let missing = || {
            tr!(
                "Pasta ou arquivo não encontrado.",
                "Folder or file not found.",
                "Carpeta o archivo no encontrado."
            )
        };
        let (target, select) = explorer_target(path).ok_or_else(missing)?;
        if select && select_in_shell(&target) {
            return Ok(());
        }
        let folder = if select {
            target.parent().ok_or_else(missing)?
        } else {
            &target
        };
        std::process::Command::new("explorer.exe")
            .arg(folder)
            .creation_flags(crate::winproc::CREATE_NO_WINDOW_FLAG)
            .spawn()
            .map_err(|e| {
                tr!(
                    "Falha ao abrir pasta: {e}",
                    "Couldn't open the folder: {e}",
                    "No se pudo abrir la carpeta: {e}"
                )
            })?;
        Ok(())
    }
    #[cfg(unix)]
    {
        let fail = |e: std::io::Error| {
            tr!(
                "Falha ao abrir pasta: {e}",
                "Couldn't open the folder: {e}",
                "No se pudo abrir la carpeta: {e}"
            )
        };
        // An absolute path starts with `/`, so `open` and `xdg-open` never take it for an option.
        let absolute = std::path::absolute(path).map_err(&fail)?;
        let path = absolute.as_path();
        if !path.exists() {
            let parent = path.parent().filter(|p| p.exists()).ok_or_else(|| {
                tr!(
                    "Pasta ou arquivo não encontrado.",
                    "Folder or file not found.",
                    "Carpeta o archivo no encontrado."
                )
            })?;
            return spawn_detached(OPENER, &[parent.as_os_str()]).map_err(fail);
        }
        if path.is_dir() {
            return spawn_detached(OPENER, &[path.as_os_str()]).map_err(fail);
        }
        #[cfg(target_os = "macos")]
        {
            spawn_detached(OPENER, &[std::ffi::OsStr::new("-R"), path.as_os_str()]).map_err(fail)
        }
        #[cfg(not(target_os = "macos"))]
        {
            let shown = url::Url::from_file_path(path).ok().is_some_and(|uri| {
                system_command("dbus-send")
                    .args([
                        "--session",
                        "--print-reply",
                        "--dest=org.freedesktop.FileManager1",
                        "--type=method_call",
                        "/org/freedesktop/FileManager1",
                        "org.freedesktop.FileManager1.ShowItems",
                    ])
                    // dbus-send splits array items on commas.
                    .arg(format!("array:string:{}", uri.as_str().replace(',', "%2C")))
                    .arg("string:")
                    .output()
                    .is_ok_and(|out| out.status.success())
            });
            if shown {
                return Ok(());
            }
            let folder = path.parent().unwrap_or(path);
            spawn_detached(OPENER, &[folder.as_os_str()]).map_err(fail)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_file_rejects_directories_and_missing_files_before_launch() {
        let root = tempfile::tempdir().unwrap();
        assert!(open_file_default(root.path()).is_err());
        assert!(open_file_default(&root.path().join("Áudio, #1 ausente.mp3")).is_err());
    }

    /// Also worth running inside a real AppImage's environment: there, without this, `env` and
    /// `dbus-send` do not even start on a system newer than the AppImage's libraries.
    #[cfg(target_os = "linux")]
    #[test]
    fn programs_of_the_system_start_without_the_appimage_folders() {
        let out = system_command("env").output().unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        if let Some(dir) = env::var_os("APPDIR") {
            let shown = String::from_utf8_lossy(&out.stdout).into_owned();
            let inside = format!("{}/", dir.to_string_lossy());
            assert!(!shown.contains(&inside), "{shown}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn explorer_selects_files_and_opens_directories_in_place() {
        let root = tempfile::tempdir().unwrap();
        // The temp folder may be given by its short name (`RUNNER~1`); Explorer gets the long one.
        let long = dunce::canonicalize(root.path()).unwrap();
        let dir = long.join("Coleção de vídeos, 2026");
        fs::create_dir(&dir).unwrap();
        for name in ["Áudio, teste 01.mp3", "Vídeo (HD) [1].mp4"] {
            let file = dir.join(name);
            fs::write(&file, b"test").unwrap();
            let extended = file.canonicalize().unwrap();
            assert_eq!(explorer_target(&extended), Some((file, true)));
        }
        assert_eq!(explorer_target(&dir), Some((dir.clone(), false)));
        assert_eq!(
            explorer_target(&dir.join("moved.mp3")),
            Some((dir.clone(), false))
        );
        assert_eq!(explorer_target(&dir.join("gone/file.mp4")), None);
        assert_eq!(explorer_target(Path::new("")), None);
    }

    #[test]
    fn sanitizes_windows_reserved_and_illegal_names() {
        assert_eq!(sanitize_windows_component("CON"), "_CON");
        assert_eq!(sanitize_windows_component("nul.txt"), "_nul.txt");
        assert_eq!(sanitize_windows_component("lpt1"), "_lpt1");
        assert_eq!(
            sanitize_windows_component("AC/DC: Live? *2026*... "),
            "AC_DC_ Live_ _2026_"
        );
        assert_eq!(sanitize_windows_component("...   "), "_");
    }

    #[test]
    fn compiles_templates_to_ytdlp_output_spec() {
        // Templates written with either slash compile with the system's own separator.
        let sep = std::path::MAIN_SEPARATOR_STR;
        // `~`: how a text field ends, with its limit in bytes outside Windows.
        let written = |t: &str| t.replace('\\', sep).replace('~', TEXT_FIELD);
        let audio = compile_ytdlp_output_template("{artista}\\{album}\\{faixa}");
        assert_eq!(
            audio,
            written("%(artist,creator,uploader,channel|Artista)~\\%(album,playlist_title|Singles)~\\%(track,title|Faixa)~.%(ext)s")
        );

        let video = compile_ytdlp_output_template("{plataforma}/{canal}/{titulo} [{id}]");
        assert_eq!(
            video,
            written("%(extractor_key|Web)s\\%(channel,uploader,creator,artist|Canal)~\\%(title|Sem título)~ [%(id)s].%(ext)s")
        );
    }

    #[cfg(unix)]
    #[test]
    fn previews_keep_every_name_within_255_bytes() {
        for letter in ["長", "𝗩"] {
            let sample = PathPreviewSample {
                title: letter.repeat(200),
                creator: "CON".to_string(),
                ext: "mp4".to_string(),
                ..Default::default()
            };
            let preview = preview_output_path(
                Path::new("/home/ana/Vídeos/Boladão"),
                "{canal}\\{titulo}",
                &sample,
            );
            assert_eq!(preview.parent().unwrap().file_name().unwrap(), "_CON");
            let name = preview.file_name().unwrap().to_string_lossy();
            assert!(name.len() <= 255, "nome com {} bytes", name.len());
            assert!(name.starts_with(letter));
        }
    }

    #[test]
    fn a_name_is_cut_between_letters_in_the_units_of_the_disk() {
        assert_eq!(clip_name("Vídeo", 180), "Vídeo");
        assert_eq!(clip_name("", 3), "");
        let bold = "𝗩".repeat(100);
        // 4 bytes, or 2 UTF-16 units, each.
        let fit = if cfg!(windows) { 90 } else { 45 };
        assert_eq!(clip_name(&bold, 181).chars().count(), fit);
        // A name with the longest text and the longest suffixes is still one the disk takes.
        let dir = tempfile::tempdir().unwrap();
        for letter in ["a", "ã", "長", "𝗩"] {
            let text = letter.repeat(255);
            let name = format!(
                "01 - {} (2) [dQw4w9WgXcQ].f137.mp4.part-Frag12.part",
                clip_name(&text, NAME_TEXT_MAX)
            );
            fs::write(dir.path().join(&name), b"x").unwrap();
        }
    }

    #[cfg(windows)]
    #[test]
    fn previews_and_trims_deep_windows_paths() {
        let deep_root = PathBuf::from(
            r"C:\Users\leonardo\Documents\BibliotecaGiganteDeMidiasPessoais\Colecao2026\SubpastaExtraLonga",
        );
        let sample = PathPreviewSample {
            title: "A".repeat(240),
            creator: "CON".to_string(),
            ext: "mp4".to_string(),
            ..Default::default()
        };
        let preview = preview_output_path(&deep_root, "{canal}\\{titulo}", &sample);
        let full = preview.to_string_lossy();
        assert!(full.contains("\\_CON\\"));
        assert!(
            full.chars().count() < 260,
            "Path exceeded MAX_PATH: len={}",
            full.chars().count()
        );
    }

    #[test]
    fn keep_both_numbers_the_whole_new_download_and_leaves_the_old_files_alone() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("Música");
        let staging = root.join(TEMP_SUBDIR_NAME).join("1a2b3c4d");
        let dir = root.join("Artista");
        let staged_dir = staging.join("Artista");
        fs::create_dir_all(&dir).unwrap();
        fs::create_dir_all(&staged_dir).unwrap();
        fs::write(dir.join("Faixa.mp3"), "old").unwrap();
        // An older second copy left its subtitles, so " (2)" is taken for this set.
        fs::write(dir.join("Faixa (2).pt.srt"), "old subs").unwrap();
        fs::write(staged_dir.join("Faixa.mp3"), "new").unwrap();
        fs::write(staged_dir.join("Faixa.pt.srt"), "new subs").unwrap();

        let moved = deliver_keeping_both(&staging, &root, "Faixa").unwrap();

        assert_eq!(fs::read_to_string(dir.join("Faixa.mp3")).unwrap(), "old");
        assert_eq!(
            fs::read_to_string(dir.join("Faixa (2).pt.srt")).unwrap(),
            "old subs"
        );
        assert_eq!(
            fs::read_to_string(dir.join("Faixa (3).mp3")).unwrap(),
            "new"
        );
        // The subtitles take the same number, so players still pair them with the audio.
        assert_eq!(
            fs::read_to_string(dir.join("Faixa (3).pt.srt")).unwrap(),
            "new subs"
        );
        assert!(moved.contains(&(staged_dir.join("Faixa.mp3"), dir.join("Faixa (3).mp3"))));
        assert!(!staging.exists());
    }

    #[test]
    fn simultaneous_delivery_never_overwrites() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        std::thread::scope(|scope| {
            for i in 0..6u8 {
                scope.spawn(move || {
                    let staging = root.join(i.to_string());
                    fs::create_dir(&staging).unwrap();
                    for name in ["clip.mp4", "clip.pt.srt"] {
                        fs::write(staging.join(name), [i]).unwrap();
                    }
                    deliver_keeping_both(&staging, root, "clip").unwrap();
                });
            }
        });
        for n in 1..=6 {
            let name = if n == 1 {
                "clip".into()
            } else {
                format!("clip ({n})")
            };
            assert_eq!(
                fs::read(root.join(format!("{name}.mp4"))).unwrap(),
                fs::read(root.join(format!("{name}.pt.srt"))).unwrap()
            );
        }
    }

    #[test]
    fn keep_both_keeps_the_names_when_nothing_is_in_the_way() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().to_path_buf();
        let staging = root.join(TEMP_SUBDIR_NAME).join("1a2b3c4d");
        fs::create_dir_all(&staging).unwrap();
        fs::write(staging.join("clip.mp4"), "video").unwrap();
        fs::write(staging.join("01 - Intro.mp4"), "chapter").unwrap();
        fs::write(root.join("clip (2).mp4"), "unrelated").unwrap();

        let moved = deliver_keeping_both(&staging, &root, "clip").unwrap();

        assert_eq!(moved.len(), 2);
        assert_eq!(fs::read_to_string(root.join("clip.mp4")).unwrap(), "video");
        assert_eq!(
            fs::read_to_string(root.join("01 - Intro.mp4")).unwrap(),
            "chapter"
        );
        assert_eq!(
            fs::read_to_string(root.join("clip (2).mp4")).unwrap(),
            "unrelated"
        );
    }

    #[test]
    fn device_names_of_older_windows_get_the_prefix_too() {
        // Windows 10 still opens these as devices; Windows 11 only as ordinary names.
        for name in [
            "COM¹",
            "COM²",
            "COM³",
            "LPT¹",
            "LPT²",
            "LPT³",
            "COM0",
            "LPT0",
            "CONIN$",
            "CONOUT$",
            "conin$.txt",
            "COM².mp3",
        ] {
            assert_eq!(
                sanitize_windows_component(name),
                format!("_{name}"),
                "{name}"
            );
        }
        assert_eq!(sanitize_windows_component("COMPRA²"), "COMPRA²");
        assert_eq!(sanitize_windows_component("CONINHO"), "CONINHO");
    }

    #[test]
    fn the_untitled_fallback_has_no_leading_space() {
        assert!(
            !untitled_template().contains("| "),
            "{}",
            untitled_template()
        );
        assert!(!compile_ytdlp_output_template("{titulo}").contains("| "));
    }

    #[test]
    fn tells_files_created_before_a_moment() {
        use std::time::{Duration, SystemTime};
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("a.mp3");
        fs::write(&file, "x").unwrap();
        let now = SystemTime::now();

        assert!(created_before(&file, now + Duration::from_secs(60)));
        assert!(!created_before(&file, now - Duration::from_secs(3600)));
        assert!(!created_before(
            &tmp.path().join("missing.mp3"),
            now + Duration::from_secs(60)
        ));
    }
}

/// The mark a profile leaves in each job folder it creates (F10-3): a destination two profiles
/// share never loses one profile's downloads when the other opens.
pub const OWNER_FILE: &str = ".perfil";

/// Short identity of the profile whose data lives in `profile_dir`.
pub fn profile_tag_for(profile_dir: &Path) -> String {
    use sha2::{Digest, Sha256};
    let key = profile_dir.to_string_lossy().to_lowercase();
    hex::encode(Sha256::digest(key.as_bytes()))
        .chars()
        .take(16)
        .collect()
}

/// Marks `job_dir` as this profile's, creating it if needed.
pub(crate) fn mark_owner(job_dir: &Path, tag: &str) -> std::io::Result<()> {
    fs::create_dir_all(job_dir)?;
    let mark = job_dir.join(OWNER_FILE);
    if fs::read_to_string(&mark).ok().as_deref() == Some(tag) {
        return Ok(());
    }
    fs::write(mark, tag)
}

/// The profile mark of `job_dir`, if it has one.
pub(crate) fn owner_of(job_dir: &Path) -> Option<String> {
    fs::read_to_string(job_dir.join(OWNER_FILE))
        .ok()
        .map(|t| t.trim().to_owned())
}

/// Every file under `dir` (none when it is missing); links are not followed.
pub(crate) fn walk_files(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut pending = vec![dir.to_path_buf()];
    while let Some(next) = pending.pop() {
        let Ok(entries) = fs::read_dir(&next) else {
            continue;
        };
        for entry in entries.flatten() {
            match entry.file_type() {
                Ok(t) if t.is_dir() => pending.push(entry.path()),
                Ok(t) if t.is_file() => found.push(entry.path()),
                _ => {}
            }
        }
    }
    found
}

/// Writes `bytes` beside `path` and renames over it: an existing file is replaced in one step
/// and a failed write leaves the old one in place.
pub(crate) fn replace_file(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let name = path
        .file_name()
        .ok_or(std::io::ErrorKind::InvalidInput)?
        .to_string_lossy();
    let tmp = path.with_file_name(format!(".{name}.{}.tmp", uuid::Uuid::new_v4().simple()));
    let written = fs::File::create_new(&tmp).and_then(|mut file| {
        file.write_all(bytes)?;
        file.sync_all()
    });
    let result = written.and_then(|_| fs::rename(&tmp, path));
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

pub(crate) fn publish_exclusive(from: &Path, dest: &Path) -> std::io::Result<()> {
    use std::io::ErrorKind;
    match fs::hard_link(from, &dest) {
        Err(e) if e.kind() != ErrorKind::AlreadyExists => {
            fs::File::create_new(&dest).and_then(|mut out| {
                let result = fs::File::open(from)
                    .and_then(|mut src| std::io::copy(&mut src, &mut out))
                    .and_then(|_| out.sync_all());
                if result.is_err() {
                    drop(out);
                    let _ = fs::remove_file(&dest);
                }
                result
            })
        }
        result => result,
    }
}

pub(crate) mod publication;
