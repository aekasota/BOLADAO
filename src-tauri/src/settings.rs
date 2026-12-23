use crate::cookies::ConnectedAccount;
use crate::gamemode::GameModeOverride;
use crate::i18n::LanguageSetting;
use crate::limiter::BandwidthProfile;
use crate::paths::{
    app_config_dir, default_music_root, default_video_root, detect_legacy_yt2_music_folder,
    CollisionPolicy, PlatformPathRule,
};
use crate::spec::{DownloadSpec, Preset};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeId {
    Sangue,
    Papel,
    Acido,
    Cobalto,
    Breu,
    Nostalgia,
}

impl Default for ThemeId {
    fn default() -> Self {
        Self::Sangue
    }
}

impl ThemeId {
    /// The theme's `--bg`, painted by the window before the interface loads.
    pub fn background(self) -> [u8; 3] {
        match self {
            Self::Sangue => [0x0E, 0x0E, 0x10],
            Self::Papel => [0xF2, 0xEE, 0xE6],
            Self::Acido => [0x0D, 0x0E, 0x0B],
            Self::Cobalto => [0x0B, 0x0D, 0x16],
            Self::Breu => [0x00, 0x00, 0x00],
            Self::Nostalgia => [0xEC, 0xE9, 0xD8],
        }
    }
}

/// The theme saved in settings.json, read without creating a profile (installer windows).
pub fn saved_theme() -> Option<ThemeId> {
    #[derive(Deserialize)]
    struct Theme {
        theme: ThemeId,
        #[serde(default)]
        nostalgia: bool,
    }
    let raw = fs::read(settings_path()).ok()?;
    let saved = serde_json::from_slice::<Theme>(&raw).ok()?;
    Some(if saved.nostalgia {
        ThemeId::Nostalgia
    } else {
        saved.theme
    })
}

/// Versions without the Nostalgia theme reset the whole file when they meet a theme they do not
/// know. On disk it is Papel plus a mark those versions ignore.
const NOSTALGIA_MARK: &str = "nostalgia";

fn to_disk(settings: &AppSettings) -> serde_json::Result<Vec<u8>> {
    let mut json = serde_json::to_value(settings)?;
    if settings.theme == ThemeId::Nostalgia {
        json["theme"] = serde_json::to_value(ThemeId::Papel)?;
        json[NOSTALGIA_MARK] = true.into();
    }
    serde_json::to_vec_pretty(&json)
}

fn from_disk(raw: &[u8]) -> serde_json::Result<AppSettings> {
    let mut parsed = serde_json::from_slice::<AppSettings>(raw)?;
    let json = serde_json::from_slice::<serde_json::Value>(raw)?;
    if json[NOSTALGIA_MARK] == serde_json::Value::Bool(true) {
        parsed.theme = ThemeId::Nostalgia;
    }
    Ok(parsed)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpeedUnit {
    BytesPerSec,
    BitsPerSec,
}

impl Default for SpeedUnit {
    fn default() -> Self {
        Self::BytesPerSec
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub upload_file_mib: Option<u32>,
    pub upload_batch_mib: Option<u32>,
    pub upload_reserve_mib: Option<u32>,
    pub receive_folder: Option<std::path::PathBuf>,
    pub upload_session_gib: Option<u32>,
    /// Downloads asked from a phone wait for the PC's approval. Off by default (also for a
    /// file from before 2.0.0): they go straight into the queue, so the phone works away
    /// from the computer. Like the other phone settings, it stays on this computer: the
    /// portable copy neither carries nor changes it.
    pub phone_downloads_review: bool,
    pub cache_limit_mb: Option<u32>,
    pub agenda: crate::agenda::Agenda,
    // Folders & Organization
    pub music_root: PathBuf,
    pub video_root: PathBuf,
    pub audio_template: String,
    pub video_template: String,
    pub playlist_audio_template: String,
    pub playlist_video_template: String,
    pub platform_rules: Vec<PlatformPathRule>,
    pub recent_folders: Vec<PathBuf>,
    pub favorite_folders: Vec<PathBuf>,
    pub collision_policy: CollisionPolicy,
    pub migrated_from_yt2: Option<PathBuf>,
    pub migration_banner_dismissed: bool,

    // Network & Queue
    pub global_concurrency: usize,
    pub host_concurrency: BTreeMap<String, usize>,
    pub bandwidth_profile: BandwidthProfile,
    pub custom_limit_bps: u64,
    pub light_limit_bps: u64,
    pub peak_7d_bps: u64,
    /// Highest speed of each day (`YYYY-MM-DD`), kept for 7 days to compute `peak_7d_bps`.
    pub daily_peaks: BTreeMap<String, u64>,
    pub speed_unit: SpeedUnit,
    pub tray_notice_shown: bool,

    // Game Mode
    pub game_mode_auto: bool,
    pub game_mode_override: GameModeOverride,
    pub game_exe_list: Vec<String>,
    pub game_bandwidth_profile: BandwidthProfile,
    pub game_custom_limit_bps: u64,
    pub game_concurrency: usize,
    pub game_pause_workshop: bool,

    // Accounts
    pub accounts: BTreeMap<String, ConnectedAccount>,

    // Defaults & Presets
    pub custom_presets: Vec<Preset>,
    pub last_spec_by_platform: BTreeMap<String, DownloadSpec>,

    // Appearance
    pub theme: ThemeId,
    /// Interface language: follows Windows by default.
    pub language: LanguageSetting,
    #[serde(default = "default_shader_intensity")]
    pub shader_intensity: f32,
    pub shader_outside_intensity: f32,
    pub shader_stripe_density: f32,
    pub reduce_motion: bool,
    /// Frames per second of the animated background: `None` draws on every refresh of the
    /// display; 60 and 30 are caps. Any other value, or a file from before 2.0.0, is `None`.
    #[serde(default, deserialize_with = "background_fps")]
    pub background_fps: Option<u32>,
    /// Christmas theme, on by default. The interface ignores it once the season ends.
    #[serde(default = "default_true")]
    pub christmas_theme: bool,

    // Components & Advanced
    pub ytdlp_channel: String, // "stable" | "nightly"
    pub last_ytdlp_check: Option<DateTime<Utc>>,
    pub global_extra_ytdlp_args: Vec<String>,
    pub log_level: String,
}

impl Default for AppSettings {
    fn default() -> Self {
        let mut host_conc = BTreeMap::new();
        host_conc.insert("youtube".to_string(), 2);
        host_conc.insert("youtube_music".to_string(), 2);
        host_conc.insert("instagram".to_string(), 1);
        host_conc.insert("tiktok".to_string(), 1);

        Self {
            cache_limit_mb: None,
            receive_folder: None,
            upload_session_gib: None,
            phone_downloads_review: false,
            upload_file_mib: None,
            upload_batch_mib: None,
            upload_reserve_mib: None,
            agenda: Default::default(),
            music_root: default_music_root(),
            video_root: default_video_root(),
            audio_template: "{artista}\\{album}\\{faixa}".to_string(),
            video_template: "{plataforma}\\{canal}\\{titulo} [{id}]".to_string(),
            playlist_audio_template: "{artista}\\{playlist}\\{nn} - {faixa}".to_string(),
            playlist_video_template: "{plataforma}\\{canal}\\{playlist}\\{nn} - {titulo}"
                .to_string(),
            platform_rules: vec![PlatformPathRule {
                platform: "instagram".to_string(),
                enabled: false,
                custom_root: None,
                template: "Instagram\\{canal}\\{titulo} [{id}]".to_string(),
            }],
            recent_folders: Vec::new(),
            favorite_folders: Vec::new(),
            collision_policy: CollisionPolicy::KeepBoth,
            migrated_from_yt2: None,
            migration_banner_dismissed: false,

            global_concurrency: 3,
            host_concurrency: host_conc,
            bandwidth_profile: BandwidthProfile::Unlimited,
            custom_limit_bps: 5 * 1024 * 1024,
            light_limit_bps: 2 * 1024 * 1024,
            peak_7d_bps: 0,
            daily_peaks: BTreeMap::new(),
            speed_unit: SpeedUnit::BytesPerSec,
            tray_notice_shown: false,

            game_mode_auto: true,
            game_mode_override: GameModeOverride::Auto,
            game_exe_list: vec![
                "cs2.exe".to_string(),
                "valorant-win64-shipping.exe".to_string(),
                "league of legends.exe".to_string(),
                "dota2.exe".to_string(),
                "eldenring.exe".to_string(),
            ],
            game_bandwidth_profile: BandwidthProfile::Light,
            game_custom_limit_bps: 2 * 1024 * 1024,
            game_concurrency: 1,
            game_pause_workshop: false,

            accounts: BTreeMap::new(),
            custom_presets: Vec::new(),
            last_spec_by_platform: BTreeMap::new(),

            theme: ThemeId::Sangue,
            language: LanguageSetting::Auto,
            shader_intensity: 1.0,
            shader_outside_intensity: 1.0,
            shader_stripe_density: 1.0,
            reduce_motion: false,
            background_fps: None,
            christmas_theme: true,

            ytdlp_channel: "stable".to_string(),
            last_ytdlp_check: None,
            global_extra_ytdlp_args: Vec::new(),
            log_level: "info".to_string(),
        }
    }
}

pub fn settings_path() -> PathBuf {
    app_config_dir().join("settings.json")
}

fn default_shader_intensity() -> f32 {
    1.0
}

fn default_true() -> bool {
    true
}

/// Reads any JSON value, so an odd one (text, 144, -1) never makes the whole file invalid: only
/// 60 and 30 are caps, everything else follows the display.
fn background_fps<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<u32>, D::Error> {
    let value = serde_json::Value::deserialize(d)?;
    Ok(value
        .as_f64()
        .and_then(|fps| [60, 30].into_iter().find(|&cap| f64::from(cap) == fps)))
}

static WRITE_BLOCKED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn read_or_preserve(path: &Path) -> std::io::Result<Option<AppSettings>> {
    use std::io::Write;
    let raw = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    if let Ok(mut parsed) = from_disk(&raw) {
        parsed.global_concurrency = parsed.global_concurrency.clamp(1, 6);
        return Ok(Some(parsed));
    }
    let backup = path.with_extension(format!("invalid-{}.bak", uuid::Uuid::new_v4()));
    let mut file = fs::File::create_new(backup)?;
    file.write_all(&raw)?;
    file.sync_all()?;
    Ok(None)
}

pub fn load_or_init_settings() -> AppSettings {
    match read_or_preserve(&settings_path()) {
        Ok(Some(parsed)) => return parsed,
        // The installer creates the profile before the app first runs.
        Ok(None) => crate::ipc::startup::mark_fresh_profile(&app_config_dir()),
        Err(_) => WRITE_BLOCKED.store(true, std::sync::atomic::Ordering::Release),
    }
    let mut fresh = AppSettings::default();
    localize_default_templates(&mut fresh, crate::i18n::current());
    if cfg!(feature = "local-preview") {
        fresh.music_root = crate::paths::app_local_dir().join("Music");
        fresh.video_root = crate::paths::app_local_dir().join("Videos");
    } else if let Some((legacy_music, _src_cfg)) = detect_legacy_yt2_music_folder() {
        fresh.music_root = legacy_music.clone();
        fresh.migrated_from_yt2 = Some(legacy_music);
    }
    let _ = save_settings_to_disk(&fresh);
    fresh
}

/// On a fresh install, the default templates use the tokens of the interface language. Templates
/// in any language keep working (see `paths::canonical_template`).
fn localize_default_templates(cfg: &mut AppSettings, lang: crate::i18n::Lang) {
    use crate::i18n::Lang;
    let (audio, video, playlist_audio, playlist_video) = match lang {
        Lang::Pt => return,
        Lang::En => (
            "{artist}\\{album}\\{track}",
            "{platform}\\{channel}\\{title} [{id}]",
            "{artist}\\{playlist}\\{nn} - {track}",
            "{platform}\\{channel}\\{playlist}\\{nn} - {title}",
        ),
        Lang::Es => (
            "{artista}\\{album}\\{pista}",
            "{plataforma}\\{canal}\\{titulo} [{id}]",
            "{artista}\\{playlist}\\{nn} - {pista}",
            "{plataforma}\\{canal}\\{playlist}\\{nn} - {titulo}",
        ),
    };
    cfg.audio_template = audio.to_string();
    cfg.video_template = video.to_string();
    cfg.playlist_audio_template = playlist_audio.to_string();
    cfg.playlist_video_template = playlist_video.to_string();
}

pub fn save_settings_to_disk(settings: &AppSettings) -> Result<(), String> {
    if WRITE_BLOCKED.load(std::sync::atomic::Ordering::Acquire) {
        return Err(tr!(
            "Não foi possível preservar settings.json. Verifique as permissões e reinicie.",
            "Couldn't preserve settings.json. Check permissions and restart.",
            "No se pudo conservar settings.json. Revisa los permisos y reinicia."
        ));
    }
    write_settings_file(&settings_path(), settings)
}

/// Writes next to the target and renames over it. `fs::rename` replaces the old file in one step,
/// so if the app dies midway the previous settings stay in place.
fn write_settings_file(path: &Path, settings: &AppSettings) -> Result<(), String> {
    use std::io::Write;
    let tmp = path.with_extension(format!("{}.tmp", uuid::Uuid::new_v4()));
    let json = to_disk(settings).map_err(|e| e.to_string())?;
    let mut file = fs::File::create_new(&tmp).map_err(|e| e.to_string())?;
    let result = file.write_all(&json).and_then(|_| file.sync_all());
    drop(file);
    result.and_then(|_| fs::rename(&tmp, path)).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        tr!(
            "Erro ao salvar o settings.json: {e}",
            "Error saving settings.json: {e}",
            "Error al guardar settings.json: {e}"
        )
    })
}

#[cfg(test)]
mod save_tests {
    use super::*;

    #[test]
    fn preserves_invalid_bytes_before_reset() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        fs::write(&path, [255, 0, 2]).unwrap();
        assert!(read_or_preserve(&path).unwrap().is_none());
        write_settings_file(&path, &AppSettings::default()).unwrap();
        assert!(fs::read_dir(dir.path())
            .unwrap()
            .flatten()
            .any(|e| fs::read(e.path()).unwrap() == [255, 0, 2]));
        assert!(read_or_preserve(dir.path()).is_err());
    }

    #[test]
    fn nostalgia_is_saved_so_that_versions_without_it_keep_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let cfg = AppSettings {
            theme: ThemeId::Nostalgia,
            global_concurrency: 5,
            ..AppSettings::default()
        };
        write_settings_file(&path, &cfg).unwrap();
        let json: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(json["theme"], "papel");
        let back = read_or_preserve(&path).unwrap().unwrap();
        assert_eq!(back.theme, ThemeId::Nostalgia);
        assert_eq!(back.global_concurrency, 5);

        // Another theme chosen later leaves no mark behind.
        write_settings_file(&path, &AppSettings::default()).unwrap();
        let back = read_or_preserve(&path).unwrap().unwrap();
        assert_eq!(back.theme, ThemeId::Sangue);
    }

    #[test]
    fn saving_replaces_the_previous_file_and_leaves_no_temporary() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let mut cfg = AppSettings::default();
        write_settings_file(&path, &cfg).unwrap();
        cfg.global_concurrency = 5;
        write_settings_file(&path, &cfg).unwrap();

        let saved: AppSettings = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(saved.global_concurrency, 5);
        assert!(!path.with_extension("json.tmp").exists());
    }

    #[test]
    fn settings_saved_by_older_versions_still_load() {
        // 1.1.0 and earlier saved `monitor_clipboard_background`, an option that never worked.
        let mut json = serde_json::to_value(AppSettings::default()).unwrap();
        json["monitor_clipboard_background"] = serde_json::Value::Bool(true);
        json["global_concurrency"] = 4.into();
        let loaded: AppSettings = serde_json::from_value(json).unwrap();
        assert_eq!(loaded.global_concurrency, 4);
    }

    #[test]
    fn the_window_opens_in_the_saved_theme_colour() {
        // Same values as `--bg` in src/theme/tokens.css (and the WCAG table below).
        for (theme, hex) in [
            (ThemeId::Sangue, "0E0E10"),
            (ThemeId::Papel, "F2EEE6"),
            (ThemeId::Acido, "0D0E0B"),
            (ThemeId::Cobalto, "0B0D16"),
            (ThemeId::Breu, "000000"),
            (ThemeId::Nostalgia, "ECE9D8"),
        ] {
            let [r, g, b] = theme.background();
            assert_eq!(format!("{r:02X}{g:02X}{b:02X}"), hex, "{theme:?}");
        }
    }

    /// settings.json as 1.3.0 wrote it: every field of that version, none of the newer ones.
    const SETTINGS_1_3_0: &str = r#"{
  "music_root": "C:\\Users\\Ana\\Music\\Boladão",
  "video_root": "C:\\Users\\Ana\\Videos\\Boladão",
  "audio_template": "{artista}\\{album}\\{faixa}",
  "video_template": "{plataforma}\\{canal}\\{titulo} [{id}]",
  "playlist_audio_template": "{artista}\\{playlist}\\{nn} - {faixa}",
  "playlist_video_template": "{plataforma}\\{canal}\\{playlist}\\{nn} - {titulo}",
  "platform_rules": [
    {"platform": "instagram", "enabled": false, "custom_root": null, "template": "Instagram\\{canal}\\{titulo} [{id}]"}
  ],
  "recent_folders": [],
  "favorite_folders": [],
  "collision_policy": "keep_both",
  "migrated_from_yt2": null,
  "migration_banner_dismissed": false,
  "global_concurrency": 4,
  "host_concurrency": {"instagram": 1, "tiktok": 1, "youtube": 2, "youtube_music": 2},
  "bandwidth_profile": "unlimited",
  "custom_limit_bps": 5242880,
  "light_limit_bps": 2097152,
  "peak_7d_bps": 0,
  "daily_peaks": {},
  "speed_unit": "bytes_per_sec",
  "tray_notice_shown": true,
  "game_mode_auto": true,
  "game_mode_override": "auto",
  "game_exe_list": ["cs2.exe"],
  "game_bandwidth_profile": "light",
  "game_custom_limit_bps": 2097152,
  "game_concurrency": 1,
  "game_pause_workshop": false,
  "accounts": {},
  "custom_presets": [],
  "last_spec_by_platform": {},
  "theme": "cobalto",
  "language": "auto",
  "shader_intensity": 0.8,
  "shader_outside_intensity": 1.0,
  "shader_stripe_density": 1.2,
  "reduce_motion": false,
  "ytdlp_channel": "stable",
  "last_ytdlp_check": null,
  "global_extra_ytdlp_args": [],
  "log_level": "info"
}"#;

    #[test]
    fn settings_from_1_3_0_draw_the_background_at_the_display_rate() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        fs::write(&path, SETTINGS_1_3_0).unwrap();
        let loaded = read_or_preserve(&path)
            .unwrap()
            .expect("1.3.0 settings load");
        assert_eq!(loaded.background_fps, None);
        // The rest of the file is kept, not replaced by the defaults.
        assert_eq!(loaded.theme, ThemeId::Cobalto);
        assert_eq!(loaded.global_concurrency, 4);
        assert_eq!(loaded.shader_stripe_density, 1.2);
        assert_eq!(
            fs::read_dir(dir.path()).unwrap().count(),
            1,
            "no backup made"
        );
    }

    #[test]
    fn phone_downloads_go_straight_in_unless_the_pc_reviews_them() {
        assert!(!AppSettings::default().phone_downloads_review);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        fs::write(&path, SETTINGS_1_3_0).unwrap();
        let loaded = read_or_preserve(&path)
            .unwrap()
            .expect("1.3.0 settings load");
        assert!(!loaded.phone_downloads_review, "1.3.0 had no review switch");
        // Saved as a key, never left out: save_settings only takes keys it finds.
        let mut cfg = AppSettings::default();
        let saved = serde_json::to_value(&cfg).unwrap();
        assert_eq!(saved["phone_downloads_review"], false);
        cfg.phone_downloads_review = true;
        let back: AppSettings =
            serde_json::from_value(serde_json::to_value(&cfg).unwrap()).unwrap();
        assert!(back.phone_downloads_review);
    }

    #[test]
    fn background_frame_rate_is_the_display_60_or_30() {
        let fps = |raw: &str| {
            let json = format!("{{\"theme\":\"breu\",\"background_fps\":{raw}}}");
            let cfg: AppSettings = serde_json::from_str(&json).expect(&json);
            // An odd value never costs the rest of the file.
            assert_eq!(cfg.theme, ThemeId::Breu, "{raw}");
            cfg.background_fps
        };
        assert_eq!(fps("60"), Some(60));
        assert_eq!(fps("30"), Some(30));
        assert_eq!(fps("60.0"), Some(60));
        for odd in [
            "null", "144", "120", "45", "15", "0", "-30", "60.5", "\"60\"", "true", "[60]", "{}",
        ] {
            assert_eq!(fps(odd), None, "{odd}");
        }
        assert_eq!(AppSettings::default().background_fps, None);
        // Saved as a number or null, never left out: save_settings only takes keys it finds.
        let mut cfg = AppSettings::default();
        let saved = serde_json::to_value(&cfg).unwrap();
        assert_eq!(saved.get("background_fps"), Some(&serde_json::Value::Null));
        cfg.background_fps = Some(30);
        let saved = serde_json::to_value(&cfg).unwrap();
        assert_eq!(saved["background_fps"], 30);
        let back: AppSettings = serde_json::from_value(saved).unwrap();
        assert_eq!(back.background_fps, Some(30));
    }

    #[test]
    fn christmas_theme_starts_on_and_keeps_the_owner_choice() {
        assert!(AppSettings::default().christmas_theme);
        // Settings saved before the field existed turn it on.
        let mut json = serde_json::to_value(AppSettings::default()).unwrap();
        json.as_object_mut().unwrap().remove("christmas_theme");
        let loaded: AppSettings = serde_json::from_value(json).unwrap();
        assert!(loaded.christmas_theme);
        let off: AppSettings = serde_json::from_str("{\"christmas_theme\":false}").unwrap();
        assert!(!off.christmas_theme);
    }
}

#[cfg(test)]
mod wcag_tests {
    /// Parses `#RRGGBB` and computes WCAG 2.1 relative luminance.
    fn luminance(hex: &str) -> f64 {
        let h = hex.trim_start_matches('#');
        let r = u8::from_str_radix(&h[0..2], 16).unwrap() as f64 / 255.0;
        let g = u8::from_str_radix(&h[2..4], 16).unwrap() as f64 / 255.0;
        let b = u8::from_str_radix(&h[4..6], 16).unwrap() as f64 / 255.0;
        let ch = |c: f64| {
            if c <= 0.03928 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * ch(r) + 0.7152 * ch(g) + 0.0722 * ch(b)
    }

    fn contrast_ratio(fg: &str, bg: &str) -> f64 {
        let l1 = luminance(fg);
        let l2 = luminance(bg);
        let (bright, dark) = if l1 > l2 { (l1, l2) } else { (l2, l1) };
        (bright + 0.05) / (dark + 0.05)
    }

    #[derive(Debug)]
    struct ThemePalette {
        name: &'static str,
        bg: &'static str,
        surface_1: &'static str,
        surface_2: &'static str,
        text: &'static str,
        text_2: &'static str,
        text_3: &'static str,
        accent_btn: &'static str,
        on_accent: &'static str,
        accent_text: &'static str,
        warn: &'static str,
    }

    /// Verifies that ALL text/background pairs across ALL 6 themes
    /// (`Sangue`, `Papel`, `Ácido`, `Cobalto`, `Breu`, `Nostalgia`) achieve WCAG AA contrast >= 4.5:1.
    /// This table mirrors `src/theme/tokens.css` by hand: update both when a theme changes.
    #[test]
    fn all_themes_satisfy_wcag_aa_4_5_contrast() {
        let themes = [
            ThemePalette {
                name: "Sangue",
                bg: "#0E0E10",
                surface_1: "#17171A",
                surface_2: "#1F1F23",
                text: "#F2EEE6",
                text_2: "#A8A39C",
                text_3: "#948F89",
                accent_btn: "#FA023E",
                on_accent: "#0E0E10",
                accent_text: "#FF5C7A",
                warn: "#FFB547",
            },
            ThemePalette {
                name: "Papel",
                bg: "#F2EEE6",
                surface_1: "#EAE4D8",
                surface_2: "#DFD8CA",
                text: "#161616",
                text_2: "#3D3A36",
                text_3: "#54504A",
                accent_btn: "#C80032",
                on_accent: "#F9F6F0",
                accent_text: "#B0002B",
                warn: "#8A4B00",
            },
            ThemePalette {
                name: "Ácido",
                bg: "#0D0E0B",
                surface_1: "#151712",
                surface_2: "#1D2019",
                text: "#F2F4EA",
                text_2: "#ABB0A0",
                text_3: "#919786",
                accent_btn: "#C6FF00",
                on_accent: "#121212",
                accent_text: "#C6FF00",
                warn: "#FFB547",
            },
            ThemePalette {
                name: "Cobalto",
                bg: "#0B0D16",
                surface_1: "#121624",
                surface_2: "#1A2033",
                text: "#EDF0FA",
                text_2: "#A3ACC4",
                text_3: "#8B95B0",
                accent_btn: "#5B78FF",
                on_accent: "#0B0D16",
                accent_text: "#7B93FF",
                warn: "#FFB547",
            },
            ThemePalette {
                name: "Breu",
                bg: "#000000",
                surface_1: "#0A0A0A",
                surface_2: "#141414",
                text: "#F2EEE6",
                text_2: "#A8A39C",
                text_3: "#948F89",
                accent_btn: "#F2EEE6",
                on_accent: "#000000",
                accent_text: "#F2EEE6",
                warn: "#FFB547",
            },
            ThemePalette {
                name: "Nostalgia",
                bg: "#ECE9D8",
                surface_1: "#ECE9D8",
                surface_2: "#FFFFFF",
                text: "#000000",
                text_2: "#333333",
                text_3: "#55534A",
                accent_btn: "#316AC5",
                on_accent: "#FFFFFF",
                accent_text: "#003399",
                warn: "#8A4B00",
            },
        ];

        for t in themes {
            for (bg_label, bg) in [
                ("bg", t.bg),
                ("surface-1", t.surface_1),
                ("surface-2", t.surface_2),
            ] {
                for (fg_label, fg) in [
                    ("text", t.text),
                    ("text-2", t.text_2),
                    ("text-3", t.text_3),
                    ("accent-text", t.accent_text),
                    ("warn", t.warn),
                ] {
                    let ratio = contrast_ratio(fg, bg);
                    assert!(
                        ratio >= 4.5,
                        "Tema {} falhou WCAG AA em {fg_label} ({fg}) sobre {bg_label} ({bg}): {ratio:.2}:1 < 4.5:1",
                        t.name
                    );
                }
            }
            let btn_ratio = contrast_ratio(t.on_accent, t.accent_btn);
            assert!(
                btn_ratio >= 4.5,
                "Tema {} falhou WCAG AA no botão primário ({} sobre {}): {btn_ratio:.2}:1 < 4.5:1",
                t.name,
                t.on_accent,
                t.accent_btn
            );
        }
    }
}
