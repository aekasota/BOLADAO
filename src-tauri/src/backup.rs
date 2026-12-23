use crate::{
    ipc::AppState,
    paths::app_config_dir,
    settings::{save_settings_to_disk, AppSettings},
    spec::Preset,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
};
use tauri::Manager;
use uuid::Uuid;
const MAX: usize = 2 * 1024 * 1024;
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Portable {
    version: u8,
    theme: crate::settings::ThemeId,
    reduce_motion: bool,
    #[serde(default)]
    intensity: Option<f32>,
    #[serde(default)]
    density: Option<f32>,
    #[serde(default)]
    speed_unit: Option<crate::settings::SpeedUnit>,
    #[serde(default)]
    language: Option<crate::i18n::LanguageSetting>,
    #[serde(default)]
    concurrency: Option<usize>,
    #[serde(default)]
    game_concurrency: Option<usize>,
    #[serde(default)]
    cache_mb: Option<u32>,
    #[serde(default)]
    bands: Option<Vec<crate::agenda::Band>>,
    custom_presets: Vec<Preset>,
}
fn portable(cfg: &AppSettings) -> Portable {
    let mut presets = cfg.custom_presets.clone();
    for p in &mut presets {
        p.spec.edits = None;
        p.spec.output_root = PathBuf::new();
        p.spec.output_template.clear();
        p.spec.extra_ytdlp_args.clear();
        p.spec.workshop.whisper = None;
    }
    Portable {
        version: 1,
        // A version without Nostalgia refuses a backup that names it.
        theme: match cfg.theme {
            crate::settings::ThemeId::Nostalgia => crate::settings::ThemeId::Papel,
            theme => theme,
        },
        reduce_motion: cfg.reduce_motion,
        intensity: Some(cfg.shader_intensity),
        density: Some(cfg.shader_stripe_density),
        speed_unit: Some(cfg.speed_unit),
        language: Some(cfg.language.clone()),
        concurrency: Some(cfg.global_concurrency),
        game_concurrency: Some(cfg.game_concurrency),
        cache_mb: cfg.cache_limit_mb,
        bands: Some(cfg.agenda.periods.clone()),
        custom_presets: presets,
    }
}
/// A backup made in Nostalgia says Papel (see `portable`), and the list of changes shows no other
/// theme: whoever restores one while in Nostalgia stays in it.
fn restored_theme(
    current: crate::settings::ThemeId,
    saved: crate::settings::ThemeId,
) -> crate::settings::ThemeId {
    use crate::settings::ThemeId::{Nostalgia, Papel};
    if current == Nostalgia && saved == Papel {
        Nostalgia
    } else {
        saved
    }
}
fn write(path: &Path, data: &Portable) -> Result<usize, String> {
    let bytes = serde_json::to_vec_pretty(data).map_err(|_| "JSON")?;
    if bytes.len() > MAX || data.custom_presets.len() > 200 {
        return Err("size".into());
    }
    // The save dialog already asked before replacing an existing file.
    crate::paths::replace_file(path, &bytes).map_err(|_| "write")?;
    Ok(data.custom_presets.len())
}
fn read(path: &Path) -> Result<(Portable, String), String> {
    if path.extension().and_then(|v| v.to_str()) != Some("json") {
        return Err("JSON".into());
    }
    let mut bytes = vec![];
    fs::File::open(path)
        .map_err(|_| "file")?
        .take((MAX + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|_| "file")?;
    if bytes.len() > MAX {
        return Err("size".into());
    }
    let data: Portable = serde_json::from_slice(&bytes).map_err(|_| "JSON")?;
    if data.bands.as_ref().is_some_and(|bands| {
        bands.len() > 24
            || bands.iter().any(|p| {
                p.start >= 1440
                    || p.end >= 1440
                    || p.start == p.end
                    || p.rate == 0
                    || p.rate > 10000000000
                    || p.days.len() > 7
                    || p.days.iter().any(|d| *d > 6)
            })
    }) {
        return Err("schedule".into());
    }
    if data.intensity.is_some_and(|v| !(0.1..=1.).contains(&v))
        || data.density.is_some_and(|v| !(0.7..=1.4).contains(&v))
    {
        return Err("settings".into());
    }
    if data.version != 1 || data.custom_presets.len() > 200 {
        return Err("version".into());
    }
    let mut names = std::collections::HashSet::new();
    for p in &data.custom_presets {
        let s = &p.spec;
        if p.name.trim().is_empty()
            || p.name.len() > 150
            || p.name.chars().any(char::is_control)
            || !names.insert(p.name.trim().to_lowercase())
            || p.builtin
            || !s.extra_ytdlp_args.is_empty()
            || s.workshop.whisper.is_some()
            || s.edits.is_some()
            || s.max_height.is_some_and(|h| !(1..=16384).contains(&h))
            || s.sample_rate_hz
                .is_some_and(|r| !(8000..=384000).contains(&r))
            || s.custom_vcodec
                .iter()
                .chain(&s.audio_language)
                .chain(&s.subtitle_langs)
                .chain(&s.sponsorblock_categories)
                .any(|v| {
                    v.len() > 64
                        || v.chars()
                            .any(|c| !c.is_ascii_alphanumeric() && !"._+-".contains(c))
                })
        {
            return Err("preset".into());
        }
    }
    Ok((data, hex::encode(Sha256::digest(bytes))))
}
/// Copies of the settings taken before an import that stay in `backups/`.
const IMPORT_BACKUPS: usize = 5;

/// Keeps the `keep` newest `before-<date>-<id>.json` copies. The name starts with the date, so
/// the order of the names is the order of the copies. Nothing else in the folder is touched.
fn prune_import_backups(folder: &Path, keep: usize) {
    let mut copies: Vec<PathBuf> = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("before-") && n.ends_with(".json"))
        })
        .collect();
    copies.sort();
    let excess = copies.len().saturating_sub(keep);
    for old in copies.iter().take(excess) {
        let _ = fs::remove_file(old);
    }
}

fn profile_hash(data: &Portable) -> Result<String, String> {
    Ok(hex::encode(Sha256::digest(
        serde_json::to_vec(data).map_err(|_| "JSON")?,
    )))
}
fn matching<'a>(local: &'a [Preset], incoming: &Preset) -> Option<&'a Preset> {
    let name = incoming.name.trim().to_lowercase();
    let mut matches = local.iter().filter(|p| {
        !p.builtin && p.spec.mode == incoming.spec.mode && p.name.trim().to_lowercase() == name
    });
    let first = matches.next()?;
    if matches.next().is_some() {
        None
    } else {
        Some(first)
    }
}

fn changes(current: &Portable, incoming: &Portable) -> Vec<serde_json::Value> {
    use serde_json::json;
    let left = json!(current);
    let right = json!(incoming);
    let mut changes = Vec::new();
    for field in [
        "theme",
        "reduce_motion",
        "intensity",
        "density",
        "speed_unit",
        "language",
        "concurrency",
        "game_concurrency",
        "cache_mb",
        "bands",
    ] {
        if !right[field].is_null() && left[field] != right[field] {
            changes.push(json!({"key":field,"before":left[field],"after":right[field],
                "replace":matches!(field,"language"|"concurrency"|"game_concurrency"|"cache_mb"|"bands")}));
        }
    }
    for p in &incoming.custom_presets {
        let prior = current
            .custom_presets
            .iter()
            .find(|old| old.name.trim().to_lowercase() == p.name.trim().to_lowercase());
        let mut cleaned = p.spec.clone();
        cleaned.output_root.clear();
        cleaned.output_template.clear();
        if prior.is_none_or(|old| json!(old.spec) != json!(cleaned)) {
            let previous = prior.map(|p| json!(p.spec)).unwrap_or_default();
            let next = json!(cleaned);
            let different = next
                .as_object()
                .into_iter()
                .flat_map(|m| m.keys())
                .filter(|k| previous[*k] != next[*k])
                .map(|k| json!({"field":k,"before":previous[k],"after":next[k]}))
                .collect::<Vec<_>>();
            changes.push(json!({"key":"preset","name":p.name,"before":prior.map(|p|p.spec.format_badge()),"after":cleaned.format_badge(),"replace":prior.is_some(),"details":different}));
        }
    }
    for p in &current.custom_presets {
        if !incoming
            .custom_presets
            .iter()
            .any(|new| new.name.trim().to_lowercase() == p.name.trim().to_lowercase())
        {
            changes.push(json!({"key":"preset","name":p.name,"before":p.spec.format_badge(),"after":null,"replace":true}));
        }
    }
    changes
}
/// The file was picked by the person, maybe on a network drive or a slow USB stick: reading and
/// writing it runs on a worker, never on the thread that runs the command.
#[tauri::command]
pub async fn inspect_backup(
    app: tauri::AppHandle,
    path: PathBuf,
) -> Result<serde_json::Value, String> {
    tokio::task::spawn_blocking(move || inspect(&app.state::<AppState>(), &path))
        .await
        .map_err(|_| "worker")?
}

fn inspect(state: &AppState, path: &Path) -> Result<serde_json::Value, String> {
    let (data, hash) = read(path)?;
    let cfg = state.settings.read();
    let names: Vec<_> = data
        .custom_presets
        .iter()
        .map(|p| p.name.as_str())
        .collect();
    let repeated = names
        .iter()
        .filter(|n| {
            cfg.custom_presets
                .iter()
                .any(|p| p.name.trim().to_lowercase() == n.trim().to_lowercase())
        })
        .count();
    let current = portable(&cfg);
    let compatible = data
        .custom_presets
        .iter()
        .filter_map(|v| matching(&current.custom_presets, v).map(|p| p.name.clone()))
        .collect::<Vec<_>>();
    Ok(
        serde_json::json!({"baseline":profile_hash(&current)?,"compatible":compatible,"changes":changes(&current,&data),"hash":hash,"names":names,"theme":data.theme,"motion":data.reduce_motion,"repeated":repeated,"existing":cfg.custom_presets.len()}),
    )
}
#[tauri::command]
pub async fn portable_settings(
    app: tauri::AppHandle,
    path: PathBuf,
    import: bool,
    expected: Option<String>,
    replace: Option<bool>,
    baseline: Option<String>,
    preserve_links: Option<bool>,
) -> Result<usize, String> {
    tokio::task::spawn_blocking(move || {
        let state = app.state::<AppState>();
        portable_file(
            &app,
            &state,
            path,
            import,
            expected,
            replace,
            baseline,
            preserve_links,
        )
    })
    .await
    .map_err(|_| "worker")?
}

#[allow(clippy::too_many_arguments)]
fn portable_file(
    app: &tauri::AppHandle,
    state: &AppState,
    path: PathBuf,
    import: bool,
    expected: Option<String>,
    replace: Option<bool>,
    baseline: Option<String>,
    preserve_links: Option<bool>,
) -> Result<usize, String> {
    if path.extension().and_then(|v| v.to_str()) != Some("json") {
        return Err("JSON".into());
    }
    if !import {
        return write(&path, &portable(&state.settings.read()));
    }
    let (data, hash) = read(&path)?;
    if expected.as_ref() != Some(&hash) {
        return Err("changed".into());
    }
    let mut cfg = state.settings.write();
    if let Some(expected) = baseline {
        if profile_hash(&portable(&cfg))? != expected {
            return Err("profile_changed".into());
        }
    }
    let mut next = cfg.clone();
    next.theme = restored_theme(cfg.theme, data.theme);
    next.reduce_motion = data.reduce_motion;
    if let Some(v) = data.intensity {
        next.shader_intensity = v;
    }
    if let Some(v) = data.density {
        next.shader_stripe_density = v;
    }
    if let Some(v) = data.speed_unit {
        next.speed_unit = v;
    }
    if replace == Some(true) {
        if let Some(v) = data.language {
            next.language = v
        }
        if let Some(v) = data.concurrency {
            next.global_concurrency = v.clamp(1, 6)
        }
        if let Some(v) = data.game_concurrency {
            next.game_concurrency = v.clamp(1, 6)
        }
        if let Some(v) = data.cache_mb {
            next.cache_limit_mb = Some(v.clamp(10, 100000))
        }
        if let Some(v) = data.bands {
            next.agenda.periods = v
        }
        next.custom_presets.clear()
    }
    let mut added = 0;
    for mut p in data.custom_presets {
        if next
            .custom_presets
            .iter()
            .any(|x| x.name.trim().to_lowercase() == p.name.trim().to_lowercase())
        {
            continue;
        }
        // A portable identifier is never trusted. Keep a local identifier only
        // when the user requests it and the name and media kind match uniquely.
        p.id = matching(&cfg.custom_presets, &p)
            .filter(|_| replace == Some(true) && preserve_links == Some(true))
            .map(|local| local.id.clone())
            .unwrap_or_else(|| format!("custom-{}", Uuid::new_v4()));
        let audio = p.spec.mode == crate::classify::MediaMode::Audio;
        p.spec.output_root = if audio {
            cfg.music_root.clone()
        } else {
            cfg.video_root.clone()
        };
        p.spec.output_template = if audio {
            cfg.audio_template.clone()
        } else {
            cfg.video_template.clone()
        };
        next.custom_presets.push(p);
        added += 1;
    }
    if next.custom_presets.len() > 200 {
        return Err("size".into());
    }
    let folder = app_config_dir().join("backups");
    fs::create_dir_all(&folder).map_err(|_| "backup")?;
    write(
        &folder.join(format!(
            "before-{}-{}.json",
            chrono::Utc::now().format("%Y%m%d-%H%M%S"),
            Uuid::new_v4()
        )),
        &portable(&cfg),
    )?;
    prune_import_backups(&folder, IMPORT_BACKUPS);
    save_settings_to_disk(&next)?;
    let before = std::mem::replace(&mut *cfg, next.clone());
    drop(cfg);
    // Replacing can change the language: native texts and the tray follow at once. Only
    // settings.json changes; the databases and their connections stay as they are.
    crate::ipc::settings_applied(app, &before, &next);
    state.queue.wake_scheduler();
    Ok(added)
}
#[test]
fn replacing_presets_only_links_unambiguous_local_matches() {
    let cfg = AppSettings::default();
    let mut p = crate::spec::builtin_presets(&cfg.music_root, &cfg.video_root).remove(0);
    p.builtin = false;
    p.id = "custom-local".into();
    let mut before = portable(&cfg);
    before.custom_presets.push(p.clone());
    let mut after = portable(&cfg);
    p.id = "foreign-id".into();
    p.name = format!(" {} ", p.name.to_uppercase());
    after.custom_presets.push(p.clone());
    assert_eq!(
        matching(&before.custom_presets, &p).unwrap().id,
        "custom-local"
    );
    before.custom_presets.push(p.clone());
    assert!(matching(&before.custom_presets, &p).is_none());
    after.concurrency = Some(5);
    before.concurrency = Some(2);
    assert!(changes(&before, &after)
        .iter()
        .any(|v| v["key"] == "concurrency" && v["replace"] == true));
    assert_ne!(
        profile_hash(&before).unwrap(),
        profile_hash(&after).unwrap()
    );
}
#[test]
fn only_the_latest_import_backups_stay() {
    let dir = tempfile::tempdir().unwrap();
    for second in 0..8 {
        let name = format!("before-20261222-0000{second:02}-{}.json", Uuid::new_v4());
        fs::write(dir.path().join(name), b"{}").unwrap();
    }
    // What the start-up backup and the person keep there is never touched.
    fs::create_dir(dir.path().join("pre-2.0.0-20261221T120000")).unwrap();
    fs::write(dir.path().join("notas.json"), b"{}").unwrap();
    prune_import_backups(dir.path(), 5);
    let mut left: Vec<String> = fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    left.sort();
    let imports: Vec<_> = left.iter().filter(|n| n.starts_with("before-")).collect();
    assert_eq!(imports.len(), 5, "{left:?}");
    assert!(imports[0].starts_with("before-20261222-000003"), "{left:?}");
    assert!(left.contains(&"notas.json".to_string()));
    assert!(left.contains(&"pre-2.0.0-20261221T120000".to_string()));
}

#[test]
fn exporting_over_an_existing_file_replaces_it() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("ajustes.json");
    fs::write(&path, b"old").unwrap();
    let cfg = AppSettings::default();
    write(&path, &portable(&cfg)).unwrap();
    let saved: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(saved["version"], 1);
    assert_eq!(
        fs::read_dir(dir.path()).unwrap().count(),
        1,
        "no temporary left"
    );
}

#[test]
fn the_background_frame_rate_stays_on_this_computer() {
    // It follows this display and this GPU: the copy neither carries it nor sees it change, so an
    // import keeps the local choice and a change of it never blocks one (`profile_changed`).
    let mut cfg = AppSettings::default();
    let display = portable(&cfg);
    cfg.background_fps = Some(30);
    let capped = portable(&cfg);
    let json = serde_json::to_value(&capped).unwrap();
    assert!(json.as_object().unwrap().keys().all(|k| !k.contains("fps")));
    assert_eq!(
        profile_hash(&display).unwrap(),
        profile_hash(&capped).unwrap()
    );
    assert!(changes(&display, &capped).is_empty());
}

#[test]
fn the_phone_download_review_stays_on_this_computer() {
    // Like the other phone settings (`upload_*`, the receive folder): the copy neither
    // carries it nor sees it change, so an import keeps the local choice.
    let mut cfg = AppSettings::default();
    let direct = portable(&cfg);
    cfg.phone_downloads_review = true;
    let reviewed = portable(&cfg);
    let json = serde_json::to_value(&reviewed).unwrap();
    assert!(json
        .as_object()
        .unwrap()
        .keys()
        .all(|k| !k.contains("phone") && !k.contains("upload")));
    assert_eq!(
        profile_hash(&direct).unwrap(),
        profile_hash(&reviewed).unwrap()
    );
    assert!(changes(&direct, &reviewed).is_empty());
}

#[test]
fn portable_guardrails() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("test.json");
    let data = portable(&AppSettings::default());
    write(&p, &data).unwrap();
    // The save dialog asked before replacing: a second export replaces the first.
    write(&p, &data).unwrap();
    let (_, hash) = read(&p).unwrap();
    assert_eq!(hash.len(), 64);
    let mut v = serde_json::to_value(data).unwrap();
    v["version"] = 2.into();
    fs::write(&p, v.to_string()).unwrap();
    assert!(read(&p).is_err());
    v["version"] = 1.into();
    v["accounts"] = true.into();
    fs::write(&p, v.to_string()).unwrap();
    assert!(read(&p).is_err());
    fs::write(&p, vec![0; MAX + 1]).unwrap();
    assert!(read(&p).is_err());
}

#[test]
fn restoring_a_backup_keeps_nostalgia() {
    use crate::settings::ThemeId::{Nostalgia, Papel, Sangue};
    let cfg = AppSettings {
        theme: Nostalgia,
        ..Default::default()
    };
    let saved = portable(&cfg);
    assert_eq!(saved.theme, Papel);
    assert_eq!(restored_theme(Nostalgia, saved.theme), Nostalgia);
    assert_eq!(restored_theme(Nostalgia, Sangue), Sangue);
    assert_eq!(restored_theme(Sangue, Papel), Papel);
}
