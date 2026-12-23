//! Public choices are never deserialized as desktop settings, command lines or file paths.
use super::*;
use crate::{
    bins::FfmpegCapabilities, classify::MediaMode, probe::ProbeResult, settings::AppSettings,
    spec::*, studio::Edits,
};
use std::collections::{BTreeMap, HashSet};

#[derive(Default, Clone, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Options {
    pub(super) destination: String,
    now: bool,
    at: Option<i64>,
    name: String,
    names: BTreeMap<u32, String>,
    pub(super) artwork: Option<Uuid>,
    tags: BTreeMap<String, String>,
    bits: Option<WavBitDepth>,
    hz: Option<u32>,
    language: Option<String>,
    metadata: Option<bool>,
    square: Option<bool>,
    parse: Option<bool>,
    clean: Option<bool>,
    subtitles: Option<SubtitleMode>,
    subtitle: Option<String>,
    automatic: bool,
    chapters: Option<bool>,
    split: bool,
    sponsor: Option<SponsorBlockAction>,
    categories: Vec<String>,
    precise: bool,
    cuts: Vec<[f64; 2]>,
    cut_names: Vec<String>,
    join: bool,
    loudness: Option<f32>,
    trim: bool,
    speed: Option<f32>,
    pitch: Option<f32>,
    channels: Option<u8>,
    fade_in: Option<f32>,
    fade_out: Option<f32>,
    limit: Option<u64>,
    scale: Option<u32>,
    fps: Option<u32>,
    burn: bool,
    codec: Option<String>,
    quality: Option<ReencodeQuality>,
    gpu: bool,
    mute: bool,
    gif: bool,
    frame: Option<f64>,
    speech: bool,
    live: Option<LiveDownloadMode>,
    number: Option<bool>,
    concat: bool,
}

fn phone_context(caps: &FfmpegCapabilities) -> EnqueueContext<'_> {
    EnqueueContext {
        origin: Origin::Phone,
        capabilities: caps,
    }
}
/// The phone format a desktop spec corresponds to.
fn phone_format(s: &DownloadSpec) -> String {
    if s.mode == MediaMode::Audio {
        match s.audio_format {
            AudioFormat::Mp3 if s.mp3_quality == Mp3Quality::Cbr320 => "320".to_owned(),
            other => serde_json::to_value(other)
                .ok()
                .and_then(|v| v.as_str().map(str::to_owned))
                .unwrap_or_else(|| "original".to_owned()),
        }
    } else {
        match s.video_profile {
            VideoProfile::Compatible => "mp4",
            VideoProfile::MaxQuality => "mkv",
            VideoProfile::Custom => match s.custom_container {
                VideoContainer::Mp4 => "custom_mp4",
                VideoContainer::Mkv => "custom_mkv",
                other => other.as_str(),
            },
        }
        .to_owned()
    }
}
/// The desktop's folder rule (`rootFor` in `settingsStore.ts`): an enabled rule for the
/// platform with its own folder, otherwise the folder of the mode in Settings.
fn root_for(cfg: &AppSettings, audio: bool, platform: &str) -> PathBuf {
    cfg.platform_rules
        .iter()
        .find(|r| r.enabled && r.platform == platform)
        .and_then(|r| r.custom_root.clone())
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| {
            if audio {
                cfg.music_root.clone()
            } else {
                cfg.video_root.clone()
            }
        })
}
fn desktop_presets(cfg: &AppSettings) -> impl Iterator<Item = Preset> + '_ {
    builtin_presets(&cfg.music_root, &cfg.video_root)
        .into_iter()
        .chain(cfg.custom_presets.iter().cloned())
        .filter(|p| !p.name.contains(['/', '\\']))
        .take(60)
}
/// Every desktop preset, with the reason it can't run on this PC instead of hiding it.
pub(super) fn presets(cfg: &AppSettings, caps: &FfmpegCapabilities) -> Vec<Value> {
    desktop_presets(cfg).map(|p|{
            let unavailable = normalize_for_enqueue(p.spec.clone(), phone_context(caps)).err().map(|i| i.code);
            let format = phone_format(&p.spec);
            let s=p.spec;
            let ws=s.workshop;
            json!({"id":p.id,"name":p.name,"format":format,"height":s.max_height,"unavailable":unavailable,
                "extras":!s.extra_ytdlp_args.is_empty(),"options":{
                "speech":ws.whisper.is_some(),
                "bits":s.wav_bit_depth,"hz":s.sample_rate_hz,"metadata":s.embed_metadata,"square":s.embed_square_cover,"parse":s.parse_artist_title,"clean":s.clean_music_title,
                "subtitles":s.subtitle_mode,"automatic":s.include_auto_subs,"chapters":s.embed_chapters,"split":s.split_chapters,
                "sponsor":s.sponsorblock_action,"categories":s.sponsorblock_categories,"precise":s.force_keyframes_at_cuts,"number":s.playlist_numbering,
                "loudness":ws.loudnorm_lufs,"speed":ws.speed_factor,"trim":ws.trim_silence,"pitch":ws.pitch_semitones,"channels":ws.channels,
                "fade_in":ws.fade_in_s,"fade_out":ws.fade_out_s,"scale":ws.scale_height,"fps":ws.target_fps,"burn":ws.burn_subtitles,
                "mute":ws.mute,"gif":ws.make_gif.is_some(),"frame":ws.extract_frame_at_s,
                "codec":ws.video_reencode.as_ref().map(|r|&r.codec),"quality":ws.video_reencode.as_ref().map(|r|r.quality),"gpu":ws.video_reencode.as_ref().is_some_and(|r|r.prefer_gpu),
                "limit":ws.target_bytes.or_else(||ws.target_size_mb.map(|v|(v*1048576.) as u64)),
                "cuts":s.section_end_s.map(|end|vec![[s.section_start_s.unwrap_or(0.),end]]).unwrap_or_default()
            }})
        }).collect()
}

fn valid_text(t: &str) -> bool {
    t.chars().count() <= 160 && !t.chars().any(char::is_control)
}
fn batch_name(o: &Options, position: u32, title: &str) -> String {
    let literal = o.names.get(&position).filter(|v| !v.trim().is_empty());
    let expanded = literal.cloned().unwrap_or_else(|| {
        o.name
            .replace("{n}", &format!("{position:02}"))
            .replace("{title}", title)
    });
    if expanded.trim().is_empty() {
        return String::new();
    }
    crate::paths::sanitize_windows_component(&expanded)
        .chars()
        .take(120)
        .collect()
}
#[test]
fn names_follow_source_position_and_exceptions_stay_literal() {
    let o = Options {
        name: "Disco {n} - {title}".into(),
        names: BTreeMap::from([(2, "Outro {n}".into())]),
        ..Default::default()
    };
    assert_eq!(batch_name(&o, 2, "ABC"), "Outro {n}");
    assert_eq!(batch_name(&o, 7, "Faixa"), "Disco 07 - Faixa");
    assert!(!batch_name(&o, 7, "A/B").contains('/'));
}
/// The phone's name and tags over the edits a desktop preset may already carry.
fn edits(o: &Options, base: Option<&Edits>) -> Result<Edits, ApiError> {
    if !valid_text(&o.name) || o.name.contains(['/', '\\', ':']) {
        return Err(INVALID);
    }
    let mut e = base.cloned().unwrap_or_default();
    e.join_cuts.clear();
    if !o.name.trim().is_empty() {
        e.name = crate::paths::sanitize_windows_component(&o.name)
            .chars()
            .take(120)
            .collect();
    }
    for (key, value) in &o.tags {
        if !valid_text(value) {
            return Err(INVALID);
        }
        let field = match key.as_str() {
            "title" => &mut e.title,
            "artist" => &mut e.artist,
            "album" => &mut e.album,
            "album_artist" => &mut e.album_artist,
            "date" => &mut e.year,
            "track" => &mut e.track,
            "genre" => &mut e.genre,
            _ => return Err(INVALID),
        };
        if value.is_empty() {
            e.clear_tags.push(key.clone())
        } else {
            *field = value.clone()
        }
    }
    Ok(e)
}
/// Maps the phone's choices onto a spec. Values, filters and combinations are checked by the
/// same gate as the desktop; only what belongs to the phone's own form is checked here.
fn apply(s: &mut DownloadSpec, o: &Options, c: &FfmpegCapabilities) -> Result<(), ApiError> {
    let audio = s.mode == MediaMode::Audio;
    // 32-bit float is a WAV option, as on the desktop.
    if o.bits == Some(WavBitDepth::F32) && !(audio && s.audio_format == AudioFormat::Wav)
        || o.codec.is_some() && o.limit.is_some()
        || o.mute
            && (o.channels.is_some()
                || o.fade_in.is_some()
                || o.fade_out.is_some()
                || o.loudness.is_some()
                || o.pitch.is_some())
        || o.cuts.len() > 32
        || !o.cut_names.is_empty() && (o.join || o.cut_names.len() != o.cuts.len())
        || o.cut_names
            .iter()
            .any(|t| !valid_text(t) || t.contains(['/', '\\', ':']))
        || o.join && o.cuts.len() < 2
        || [o.subtitle.as_ref(), o.language.as_ref()]
            .into_iter()
            .flatten()
            .any(|t| {
                t.len() > 24
                    || t.is_empty()
                    || !t
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
            })
    {
        return Err(INVALID);
    }
    if audio && matches!(s.audio_format, AudioFormat::Wav | AudioFormat::Aiff) {
        s.wav_bit_depth = o.bits.unwrap_or(s.wav_bit_depth);
        s.sample_rate_hz = o.hz.or(s.sample_rate_hz);
    }
    s.audio_language = o.language.clone().or(s.audio_language.take());
    s.embed_metadata = o.metadata.unwrap_or(s.embed_metadata);
    s.embed_square_cover = o.square.unwrap_or(s.embed_square_cover);
    s.parse_artist_title = o.parse.unwrap_or(s.parse_artist_title);
    s.clean_music_title = o.clean.unwrap_or(s.clean_music_title);
    s.embed_chapters = o.chapters.unwrap_or(s.embed_chapters);
    s.split_chapters = o.split;
    s.playlist_numbering = o.number.unwrap_or(true);
    s.force_keyframes_at_cuts = o.precise;
    s.subtitle_mode = o.subtitles.unwrap_or(SubtitleMode::Off);
    if let Some(lang) = &o.subtitle {
        s.subtitle_langs = vec![lang.clone()]
    }
    s.include_auto_subs = o.automatic;
    s.sponsorblock_action = o.sponsor.unwrap_or(SponsorBlockAction::Off);
    if !o.categories.is_empty() {
        s.sponsorblock_categories = o.categories.clone()
    }
    if !o.cuts.is_empty() && (o.split || s.sponsorblock_action != SponsorBlockAction::Off)
        || o.join
            && (s.subtitle_mode != SubtitleMode::Off
                || o.burn
                || audio && s.audio_format == AudioFormat::Original
                || !audio && s.video_profile == VideoProfile::Custom)
    {
        return Err(INVALID);
    }
    let ws = &mut s.workshop;
    // A preset's own model and language stay when the phone asks for a transcription.
    ws.whisper = if o.speech {
        ws.whisper.take().or(Some(WhisperSpec {
            model: "base".into(),
            language: "auto".into(),
        }))
    } else {
        None
    };
    ws.speed_factor = o.speed;
    ws.pitch_semitones = o.pitch;
    ws.trim_silence = audio && o.trim;
    ws.fade_in_s = o.fade_in;
    ws.fade_out_s = o.fade_out;
    ws.loudnorm_lufs = o.loudness;
    ws.channels = o.channels;
    if !audio {
        ws.mute = o.mute;
        ws.video_reencode = o.codec.as_ref().map(|codec| VideoReencodeSpec {
            codec: codec.clone(),
            quality: o.quality.unwrap_or_default(),
            prefer_gpu: o.gpu,
        });
        ws.extract_frame_at_s = o.frame;
        ws.make_gif = o.gif.then_some(GifSpec {
            fps: 15,
            width: 480,
        });
        ws.target_bytes = o.limit;
        ws.scale_height = o.scale;
        ws.target_fps = o.fps;
        ws.burn_subtitles = o.burn;
    }
    *s = normalize_for_enqueue(std::mem::take(s), phone_context(c)).map_err(|_| INVALID)?;
    Ok(())
}

pub(super) fn compile(
    order: &Order,
    device: Uuid,
    sources: Vec<ProbeResult>,
    cfg: &AppSettings,
    caps: &FfmpegCapabilities,
) -> Result<Vec<(Uuid, EnqueueRequest)>, ApiError> {
    let o = &order.options;
    let mut formats = vec![order.format.clone()];
    formats.extend(order.additional.clone());
    let now = chrono::Utc::now().timestamp();
    if !matches!(o.destination.as_str(), "" | "phone" | "both" | "computer")
        || o.at
            .is_some_and(|v| v <= now || v > now + 31536000 || o.now)
        || formats.len() > 4
        || formats.iter().collect::<HashSet<_>>().len() != formats.len()
        || order.height.is_some_and(|h| !(144..=8640).contains(&h))
        || o.names.len() > 100
        || o.names
            .values()
            .any(|v| !valid_text(v) || v.contains(['/', '\\', ':']))
        || order.entries.len() > 100
        || order.entries.iter().collect::<HashSet<_>>().len() != order.entries.len()
        || o.concat && (sources.len() != 1 || !order.entries.is_empty() || !o.cuts.is_empty())
    {
        return Err(INVALID);
    }
    // A desktop preset is the base of the main format, with everything the phone can't see.
    let preset = match &order.preset {
        Some(id) => {
            let p = desktop_presets(cfg).find(|p| &p.id == id).ok_or(INVALID)?;
            if phone_format(&p.spec) != order.format {
                return Err(INVALID);
            }
            Some(p)
        }
        None => None,
    };
    let mut requests = Vec::new();
    let group_id = Uuid::new_v4();
    let mut seen = HashSet::new();
    for (ordinal, source) in sources.iter().enumerate() {
        // (url, title, artist, duration, index, live, waits for a premiere)
        let mut tracks = Vec::new();
        if o.concat {
            // "Join into one file": the whole collection in a single job, as on the desktop.
            if !source.is_playlist {
                return Err(INVALID);
            }
            tracks.push((
                &source.url,
                &source.title,
                &source.channel_or_artist,
                None,
                None,
                false,
                false,
            ));
        } else if source.is_playlist {
            if order.entries.is_empty() || sources.len() != 1 {
                return Err(INVALID);
            }
            for index in &order.entries {
                let item = source
                    .entries
                    .iter()
                    .find(|e| e.index == *index)
                    .ok_or(INVALID)?;
                tracks.push((
                    &item.url,
                    &item.title,
                    item.uploader.as_ref().unwrap_or(&source.channel_or_artist),
                    item.duration_s,
                    Some(item.index),
                    item.is_live || item.is_premiere,
                    item.is_premiere,
                ));
            }
        } else {
            if !order.entries.is_empty() {
                return Err(INVALID);
            }
            tracks.push((
                &source.url,
                &source.title,
                &source.channel_or_artist,
                source.duration_s,
                None,
                source.is_live || source.is_upcoming,
                source.is_upcoming,
            ));
        }
        for (url, title, artist, duration, index, live, upcoming) in tracks {
            if !supported(url) || !seen.insert(url.clone()) {
                return Err(INVALID);
            }
            if live && (!o.cuts.is_empty() || o.limit.is_some()) {
                return Err(INVALID);
            }
            if o.language
                .as_ref()
                .is_some_and(|v| !source.audio_languages.contains(v))
                || o.cuts.iter().any(|[a, b]| {
                    *a < 0. || *b - *a < 0.01 || duration.is_none_or(|d| *b > d + 0.001)
                })
            {
                return Err(INVALID);
            }
            for (k, format) in formats.iter().enumerate() {
                let from_preset = preset.as_ref().filter(|_| k == 0);
                let mut base = match from_preset {
                    Some(p) => {
                        let mut s = p.spec.clone();
                        if order.height.is_some() && s.mode == MediaMode::Video {
                            s.max_height = order.height;
                        }
                        s
                    }
                    None => selection(format, order.height)?,
                };
                let audio = base.mode == MediaMode::Audio;
                if !audio
                    && !source.is_playlist
                    && source.video_resolutions.is_empty()
                    && source.best_audio_acodec.is_some()
                {
                    return Err(INVALID);
                }
                apply(&mut base, o, caps)?;
                if live {
                    // "Default" starts now, or waits for a premiere, as on the desktop.
                    base.live_mode = o.live.unwrap_or(if upcoming {
                        LiveDownloadMode::WaitForPremiere
                    } else {
                        LiveDownloadMode::FromNow
                    });
                }
                let collection = index.is_some() || o.concat;
                base.concat_playlist = o.concat;
                // Numbering belongs to collection items, as on the desktop.
                base.playlist_numbering &= index.is_some();
                // The folder is the desktop's (`rootFor`): the platform rule, or Settings for the
                // mode. The preset's saved folder never decides it; its name template does.
                base.output_root = root_for(cfg, audio, &source.classification.platform_id);
                base.output_template = match (from_preset, audio, collection) {
                    (Some(p), _, false) => &p.spec.output_template,
                    (_, true, true) => &cfg.playlist_audio_template,
                    (None, true, false) => &cfg.audio_template,
                    (_, false, true) => &cfg.playlist_video_template,
                    (None, false, false) => &cfg.video_template,
                }
                .clone();
                base.use_download_archive = false;
                let delivery = (o.destination != "computer").then_some(Delivery {
                    device,
                    temporary: o.destination != "both",
                    remote: true,
                });
                let count = if o.join { 1 } else { o.cuts.len().max(1) };
                for n in 0..count {
                    let mut spec = base.clone();
                    let mut e = edits(o, from_preset.and_then(|p| p.spec.edits.as_ref()))?;
                    if source.is_playlist || sources.len() > 1 {
                        let k = index.unwrap_or(ordinal as u32 + 1);
                        e.name = batch_name(o, k, title);
                    }
                    if let Some(id) = o.artwork {
                        if !matches!(
                            format.as_str(),
                            "mp3" | "320" | "m4a" | "alac" | "flac" | "mp4" | "custom_mp4"
                        ) {
                            return Err(INVALID);
                        }
                        e.cover = Some(artwork_path(device, id));
                        spec.embed_square_cover = false;
                    }
                    let mut seconds = if live { None } else { duration };
                    if o.join {
                        seconds = Some(o.cuts.iter().map(|[a, b]| b - a).sum());
                        if e.name.is_empty() {
                            e.name = crate::paths::sanitize_windows_component(title)
                                .chars()
                                .take(110)
                                .collect()
                        }
                        e.join_cuts = o.cuts.clone();
                    } else if let Some([a, b]) = o.cuts.get(n) {
                        spec.section_start_s = Some(*a);
                        spec.section_end_s = Some(*b);
                        seconds = Some(b - a);
                        if let Some(label) = o.cut_names.get(n).filter(|t| !t.trim().is_empty()) {
                            e.name = crate::paths::sanitize_windows_component(label)
                                .chars()
                                .take(112)
                                .collect();
                        }
                        if count > 1 {
                            e.name = format!(
                                "{:02} - {}",
                                n + 1,
                                if e.name.is_empty() {
                                    crate::paths::sanitize_windows_component(title)
                                } else {
                                    e.name
                                }
                            )
                            .chars()
                            .take(120)
                            .collect()
                        }
                    }
                    if !audio && (o.gif || o.frame.is_some()) {
                        let duration = seconds.ok_or(INVALID)? / o.speed.unwrap_or(1.) as f64;
                        if o.gif && duration > crate::output::GIF_MAX_SECONDS
                            || o.frame.is_some_and(|t| t >= duration)
                        {
                            return Err(INVALID);
                        }
                    }
                    spec.edits = (!e.name.is_empty() || e.active() || o.join).then_some(e);
                    // The same gate as the desktop, now with the sections and edits in place.
                    let spec =
                        normalize_for_enqueue(spec, phone_context(caps)).map_err(|_| INVALID)?;
                    let estimated_bytes = if index.is_some() {
                        None
                    } else if audio {
                        source.best_audio_bytes
                    } else {
                        source
                            .video_resolutions
                            .iter()
                            .filter(|v| spec.max_height.is_none_or(|h| v.height <= h))
                            .max_by_key(|v| v.height)
                            .and_then(|v| v.estimated_total_bytes)
                    };
                    let req = EnqueueRequest {
                        at: o.at,
                        delivery: delivery.clone(),
                        url: url.clone(),
                        title: Some(title.clone()),
                        channel_or_artist: Some(artist.clone()),
                        thumb_url: if index.is_none() {
                            source.thumb_url.clone()
                        } else {
                            None
                        },
                        duration_s: seconds,
                        estimated_bytes,
                        extractor_key: Some(source.extractor_key.clone()),
                        spec,
                        high_priority: o.now,
                        force_duplicate: true,
                        group_id: Some(group_id),
                        group_title: Some(source.title.clone()),
                        collection_url: index.map(|_| source.url.clone()),
                        playlist_index: index,
                    };
                    requests.push((Uuid::new_v4(), req));
                    if requests.len() > 100 {
                        return Err(INVALID);
                    }
                }
            }
        }
    }
    if requests.len() == 1 && order.follow.is_none() {
        requests[0].1.group_id = None;
        requests[0].1.group_title = None
    }
    if requests.is_empty() {
        return Err(INVALID);
    }
    Ok(requests)
}

#[test]
fn allowlist_and_hidden_fields() {
    let options: Options =
        serde_json::from_value(json!({"limit":1000000,"bits":"s16","hz":44100})).unwrap();
    let mut spec = selection("aiff", None).unwrap();
    apply(&mut spec, &options, &Default::default()).unwrap();
    assert_eq!(spec.wav_bit_depth, WavBitDepth::S16);
    assert_eq!(spec.sample_rate_hz, Some(44100));
    assert!(spec.workshop.target_bytes.is_none());
    assert!(serde_json::from_value::<Options>(json!({"output_root":"private"})).is_err());
    assert!(edits(
        &Options {
            name: "../name".into(),
            ..Default::default()
        },
        None
    )
    .is_err());
    assert!(apply(
        &mut spec,
        &Options {
            speed: Some(100.),
            ..Default::default()
        },
        &Default::default()
    )
    .is_err());
}

#[cfg(test)]
mod parity {
    use super::*;

    const LINK: &str = "https://www.youtube.com/watch?v=dQw4w9WgXcQ";
    fn source(extra: Value) -> ProbeResult {
        let mut v = json!({"url":LINK,"classification":crate::classify::classify_url(LINK).unwrap(),
            "extractor_key":"Youtube","id":"x","title":"Faixa","channel_or_artist":"Canal","upload_date":null,
            "duration_s":120.0,"thumb_url":null,"is_portrait":false,"is_playlist":false,"playlist_title":null,
            "playlist_count":null,"entries":[],"video_resolutions":[],"best_audio_bytes":null,"best_audio_acodec":"opus",
            "audio_languages":[],"manual_subtitles":[],"auto_subtitles":[],"chapters":[],"is_live":false,
            "is_upcoming":false,"release_timestamp":null});
        if let (Some(base), Some(add)) = (v.as_object_mut(), extra.as_object()) {
            base.extend(add.clone());
        }
        serde_json::from_value(v).unwrap()
    }
    fn order(v: Value) -> Order {
        let mut base = json!({"probe":Uuid::new_v4(),"format":"mp3"});
        if let (Some(b), Some(add)) = (base.as_object_mut(), v.as_object()) {
            b.extend(add.clone());
        }
        serde_json::from_value(base).unwrap()
    }
    fn caps() -> FfmpegCapabilities {
        FfmpegCapabilities {
            has_whisper: true,
            has_palettegen: true,
            ..Default::default()
        }
    }
    fn run(
        o: Value,
        src: ProbeResult,
        cfg: &AppSettings,
    ) -> Result<Vec<(Uuid, EnqueueRequest)>, ApiError> {
        compile(&order(o), Uuid::new_v4(), vec![src], cfg, &caps())
    }

    #[test]
    fn each_download_goes_to_the_phone_that_asked_with_its_own_cover() {
        let cover = Uuid::new_v4();
        let o = order(json!({"options":{"artwork":cover}}));
        let (a, b) = (Uuid::new_v4(), Uuid::new_v4());
        for device in [a, b] {
            let jobs = compile(
                &o,
                device,
                vec![source(json!({}))],
                &AppSettings::default(),
                &caps(),
            )
            .unwrap();
            assert!(!jobs.is_empty());
            for (_, r) in &jobs {
                assert_eq!(r.delivery.as_ref().map(|d| d.device), Some(device));
                assert_eq!(
                    r.spec.edits.as_ref().and_then(|e| e.cover.clone()),
                    Some(artwork_path(device, cover))
                );
            }
        }
        assert_ne!(artwork_path(a, cover), artwork_path(b, cover));
    }

    #[test]
    fn mp4_reaches_every_desktop_height_and_best() {
        assert_eq!(selection("mp4", Some(2160)).unwrap().max_height, Some(2160));
        assert_eq!(selection("mp4", None).unwrap().max_height, None);
    }

    #[test]
    fn float_samples_are_only_for_wav() {
        let o: Options = serde_json::from_value(json!({"bits":"f32"})).unwrap();
        let mut wav = selection("wav", None).unwrap();
        apply(&mut wav, &o, &caps()).unwrap();
        assert_eq!(wav.wav_bit_depth, WavBitDepth::F32);
        let mut aiff = selection("aiff", None).unwrap();
        assert!(apply(&mut aiff, &o, &caps()).is_err());
    }

    #[test]
    fn a_single_link_is_never_numbered_like_a_playlist() {
        let cfg = AppSettings::default();
        let jobs = run(json!({}), source(json!({})), &cfg).unwrap();
        assert!(!jobs[0].1.spec.playlist_numbering);
    }

    #[test]
    fn a_live_with_the_default_mode_starts_now_or_waits_for_the_premiere() {
        let cfg = AppSettings::default();
        let live = run(json!({}), source(json!({"is_live":true})), &cfg).unwrap();
        assert_eq!(live[0].1.spec.live_mode, LiveDownloadMode::FromNow);
        let premiere = run(json!({}), source(json!({"is_upcoming":true})), &cfg).unwrap();
        assert_eq!(
            premiere[0].1.spec.live_mode,
            LiveDownloadMode::WaitForPremiere
        );
    }

    #[test]
    fn a_playlist_can_be_joined_into_one_file() {
        let cfg = AppSettings::default();
        let list = "https://www.youtube.com/playlist?list=PL123";
        let src = source(json!({"url":list,"is_playlist":true,"duration_s":null,
            "classification":crate::classify::classify_url(list).unwrap(),
            "entries":[{"index":1,"id":"a","url":LINK,"title":"A","uploader":null,"duration_s":10.0,
            "thumb_url":null,"is_short":false,"is_live":false}]}));
        let jobs = run(json!({"options":{"concat":true}}), src, &cfg).unwrap();
        assert_eq!(jobs.len(), 1);
        assert!(jobs[0].1.spec.concat_playlist);
        assert_eq!(jobs[0].1.url, list);
    }

    #[test]
    fn a_desktop_preset_keeps_its_folder_name_template_and_transcription() {
        let mut cfg = AppSettings::default();
        let mut spec = selection("mp3", None).unwrap();
        spec.extra_ytdlp_args = vec!["--embed-thumbnail".into()];
        spec.output_root = PathBuf::from("D:\\Podcasts");
        spec.output_template = "{canal}\\{titulo}".into();
        spec.workshop.whisper = Some(WhisperSpec {
            model: "small".into(),
            language: "pt".into(),
        });
        cfg.custom_presets.push(Preset {
            id: "podcast".into(),
            name: "Podcast".into(),
            description: String::new(),
            builtin: false,
            spec,
        });
        let listed = presets(&cfg, &caps());
        let podcast = listed.iter().find(|p| p["id"] == "podcast").unwrap();
        assert!(podcast["unavailable"].is_null());
        let jobs = run(
            json!({"preset":"podcast","options":{"destination":"computer","speech":true}}),
            source(json!({})),
            &cfg,
        )
        .unwrap();
        let s = &jobs[0].1.spec;
        // Like the accounts and the global extras, the PC's extra arguments stay on the PC.
        assert!(s.extra_ytdlp_args.is_empty());
        assert_eq!(podcast["extras"], true);
        // The folder is the current one in Settings for the mode, as on the desktop; the
        // preset's saved folder never decides it. The name template comes from the preset.
        assert_eq!(s.output_root, cfg.music_root);
        assert_eq!(s.output_template, "{canal}\\{titulo}");
        assert_eq!(s.workshop.whisper.as_ref().unwrap().model, "small");
        // A preset is listed with the reason it can't run here instead of vanishing.
        let none = presets(&cfg, &FfmpegCapabilities::default());
        let podcast = none.iter().find(|p| p["id"] == "podcast").unwrap();
        assert_eq!(podcast["unavailable"], "capability");
        // The format sent must be the preset's own.
        assert!(run(
            json!({"preset":"podcast","format":"wav"}),
            source(json!({})),
            &cfg
        )
        .is_err());
    }

    #[test]
    fn the_platform_rule_of_the_desktop_decides_the_folder() {
        let mut cfg = AppSettings::default();
        let custom = PathBuf::from("E:\\YouTube");
        cfg.platform_rules = vec![crate::paths::PlatformPathRule {
            platform: "youtube".into(),
            enabled: true,
            custom_root: Some(custom.clone()),
            template: String::new(),
        }];
        let jobs = run(json!({}), source(json!({})), &cfg).unwrap();
        assert_eq!(jobs[0].1.spec.output_root, custom);
        cfg.platform_rules[0].enabled = false;
        let jobs = run(json!({}), source(json!({})), &cfg).unwrap();
        assert_eq!(jobs[0].1.spec.output_root, cfg.music_root);
    }

    #[test]
    fn a_gif_follows_the_single_duration_rule() {
        let cfg = AppSettings::default();
        let video = json!({"video_resolutions":[{"height":720,"fps":30,"label":"720p","has_hdr":false,
            "has_h264":true,"vcodecs":["avc1"],"estimated_total_bytes":null}]});
        let ok = json!({"format":"mp4","options":{"gif":true,"cuts":[[0.0,45.0]]}});
        assert!(run(ok, source(video.clone()), &cfg).is_ok());
        let long = json!({"format":"mp4","options":{"gif":true,"cuts":[[0.0,61.0]]}});
        assert!(run(long, source(video), &cfg).is_err());
    }
}

impl Options {
    pub(super) fn subscription_compatible(&self) -> bool {
        self.cuts.is_empty()
            && self.artwork.is_none()
            && self.tags.is_empty()
            && self.name.is_empty()
            && self.names.is_empty()
            && self.at.is_none()
            && !self.now
            && !self.speech
            && !self.gif
            && self.frame.is_none()
            && self.live.is_none()
            && !self.concat
            && self.destination == "computer"
    }
}

#[test]
fn mobile_derivatives_require_real_capabilities_and_valid_recipes() {
    let options: Options = serde_json::from_value(
        json!({"codec":"hevc","quality":"medium","gpu":true,"gif":true,"frame":2,"mute":true}),
    )
    .unwrap();
    let mut spec = selection("mp4", Some(720)).unwrap();
    let mut caps = FfmpegCapabilities::default();
    assert!(apply(&mut spec, &options, &caps).is_err());
    caps.has_palettegen = true;
    apply(&mut spec, &options, &caps).unwrap();
    let ws = &spec.workshop;
    assert!(ws.mute && ws.make_gif.is_some());
    let encoder = ws.video_reencode.as_ref().unwrap();
    assert!(
        encoder.prefer_gpu && encoder.codec == "hevc" && encoder.quality == ReencodeQuality::Medium
    );
    for value in [
        json!({"mute":true,"speech":true}),
        json!({"codec":"bad"}),
        json!({"frame":-1}),
        json!({"codec":"hevc","limit":1000000}),
        json!({"cuts":[[1,2]],"cut_names":["../x"]}),
    ] {
        let opts = serde_json::from_value(value).unwrap();
        assert!(apply(&mut spec, &opts, &caps).is_err());
    }
}
