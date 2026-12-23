//! Shared output estimates. The completed file still has to pass the byte limit.
use crate::spec::{DownloadSpec, SubtitleMode, WorkshopSpec};
use crate::studio::CpuReason;
use serde_json::{json, Value};

/// The single GIF length rule for links, phone uploads and the Workshop, after speed changes.
pub const GIF_MAX_SECONDS: f64 = 60.;

pub fn limit(ws: &WorkshopSpec) -> Option<u64> {
    ws.target_bytes.or_else(|| {
        ws.target_size_mb
            .map(|n| (f64::from(n) * 1_048_576.) as u64)
    })
}
pub fn rate(bytes: u64, seconds: f64, audio_kbps: u32) -> u64 {
    if !seconds.is_finite() || seconds <= 0. {
        return 0;
    }
    // Reserve six percent for container, muxing and variable overhead.
    ((bytes as f64 * 7.52 / seconds) as u64)
        .saturating_sub(u64::from(audio_kbps) * 1000)
        .min(100_000_000)
}
/// Video rate for the second round of a size budget, from what the first round produced.
/// The soundtrack keeps its own rate, so only the video share of the bytes scales. Bytes the
/// rate never controlled (captions, a cover added after encoding, the container) are measured
/// against what the rate should have produced, and the lower of both rates wins.
pub fn retry_rate(rate: u64, bytes: u64, limit: u64, seconds: f64, audio_kbps: u32) -> u64 {
    if bytes == 0 || !seconds.is_finite() || seconds <= 0. {
        return 0;
    }
    let audio = (f64::from(audio_kbps) * 125. * seconds) as u64;
    let video = u128::from(bytes.saturating_sub(audio).max(1));
    let budget = u128::from(limit.saturating_sub(audio));
    let scaled = u128::from(rate) * budget * 95 / (video * 100);
    let expected = (rate as f64 * seconds / 8.) as u64;
    let fixed = bytes.saturating_sub(expected).max(audio);
    let room = (limit as f64 * 0.95) as u64;
    let measured = (room.saturating_sub(fixed) as f64 * 8. / seconds) as u128;
    scaled.min(measured).min(u128::from(u64::MAX)) as u64
}
/// The video encoder a download uses, by the app's single policy: the precise cut, the join
/// of cuts and the Workshop. A CPU step is the one to tell, with its reason (a known one
/// before `checking`); otherwise the first encoder that runs. None when the download encodes
/// no picture.
pub fn download_encoder(
    spec: &DownloadSpec,
    caps: &crate::bins::FfmpegCapabilities,
) -> Option<crate::studio::EncoderChoice> {
    if spec.mode != crate::classify::MediaMode::Video {
        return None;
    }
    let joined = spec.edits.as_ref().is_some_and(|e| !e.join_cuts.is_empty());
    let steps = [
        crate::args::precise_cut_encoder(spec, caps).filter(|_| !joined),
        // The join of cuts makes H.264 (MP4 or MKV), like `studio::montage_plan`.
        joined.then(|| crate::studio::video_encoder_for("h264", spec.workshop.prefers_gpu(), caps)),
        crate::workshop::workshop_encoder(spec, caps),
    ];
    let run: Vec<_> = steps.into_iter().flatten().collect();
    let cpu = |known: bool| {
        run.iter()
            .find(|c| !c.hardware && (c.cpu_reason == Some(CpuReason::Checking)) != known)
    };
    cpu(true).or_else(|| cpu(false)).or(run.first()).copied()
}

pub fn describe(
    spec: &DownloadSpec,
    title: &str,
    duration: Option<f64>,
    caps: Option<&crate::bins::FfmpegCapabilities>,
) -> Value {
    let ws = &spec.workshop;
    let mut extras = vec![];
    if ws.make_gif.is_some() {
        extras.push("GIF")
    }
    if ws.extract_frame_at_s.is_some() {
        extras.push("PNG")
    }
    if ws.whisper.is_some() {
        extras.push("Whisper · SRT")
    }
    if spec.subtitle_mode == SubtitleMode::SidecarSrt {
        extras.push("SRT")
    }
    let name = spec
        .edits
        .as_ref()
        .map(|e| e.name.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or(title);
    let speed = ws
        .speed_factor
        .filter(|v| (*v - 1.).abs() > 0.01)
        .unwrap_or(1.);
    let seconds = duration
        .map(|d| d / f64::from(speed))
        .filter(|n| n.is_finite() && *n > 0.);
    let cap = limit(ws);
    let kbps = cap
        .zip(seconds)
        .map(|(b, d)| rate(b, d, if ws.mute { 0 } else { 128 }) / 1000);
    let codec = if cap.is_some() {
        Some("h264")
    } else {
        ws.video_reencode.as_ref().map(|r| r.codec.as_str())
    };
    let encoder = caps.and_then(|caps| download_encoder(spec, caps));
    // While the GPU test of a first start runs, the encoder is not known yet: no name.
    let checking = encoder.is_some_and(|c| c.cpu_reason == Some(CpuReason::Checking));
    json!({"name":name.chars().take(128).collect::<String>(),"format":spec.format_badge(),
        "limit":cap,"seconds":seconds,"kbps":kbps,"extras":extras,"codec":codec,
        "mute":ws.mute,"artwork":spec.edits.as_ref().is_some_and(|e|e.cover.is_some()),
        "encoder":encoder.filter(|_| !checking).map(|c| c.encoder),
        "cpu_reason":encoder.and_then(|c| c.cpu_reason)})
}

/// The summary of a download, at once. While the GPU test of a first start runs, a video
/// encoder shows as `checking`; the interface asks again when `bins:status` brings
/// `gpu_checked`. The job itself still waits for the test before it chooses.
fn summary(
    bins: &crate::bins::BinManager,
    mut spec: DownloadSpec,
    title: &str,
    duration: Option<f64>,
) -> Value {
    spec.normalize_download();
    let seconds = spec
        .section_end_s
        .or(duration)
        .map(|s| s - spec.section_start_s.unwrap_or_default());
    describe(&spec, title, seconds, Some(&bins.status().capabilities))
}

#[tauri::command]
pub fn preview_download(
    state: tauri::State<'_, crate::ipc::AppState>,
    spec: DownloadSpec,
    title: String,
    duration: Option<f64>,
) -> Value {
    summary(&state.bins, spec, &title, duration)
}

#[test]
fn the_summary_names_the_encoder_and_why_the_cpu() {
    let nv = crate::bins::FfmpegCapabilities {
        hw_encoders: vec!["h264_nvenc".into()],
        gpu_checked: true,
        ..Default::default()
    };
    let fields = |spec: &DownloadSpec| {
        let v = describe(spec, "Clipe", Some(60.), Some(&nv));
        (v["encoder"].clone(), v["cpu_reason"].clone())
    };
    let mut spec = DownloadSpec::default();
    assert_eq!(
        fields(&spec),
        (Value::Null, Value::Null),
        "a plain download"
    );
    spec.section_start_s = Some(5.);
    spec.section_end_s = Some(9.);
    spec.force_keyframes_at_cuts = true;
    assert_eq!(fields(&spec), (json!("h264_nvenc"), Value::Null));
    // A CPU step is the one to tell, with its reason.
    spec.workshop.target_bytes = Some(8_000_000);
    assert_eq!(fields(&spec), (json!("libx264"), json!("size_limit")));
    // A join of cuts is encoded too.
    let join = DownloadSpec {
        edits: Some(crate::studio::Edits {
            join_cuts: vec![[0., 4.], [6., 10.]],
            name: "Juntos".into(),
            ..Default::default()
        }),
        ..Default::default()
    };
    assert_eq!(fields(&join), (json!("h264_nvenc"), Value::Null));
    // Audio makes no video.
    let audio = DownloadSpec {
        mode: crate::classify::MediaMode::Audio,
        ..spec.clone()
    };
    assert_eq!(fields(&audio), (Value::Null, Value::Null));
}

#[test]
fn the_summary_answers_at_once_while_the_gpu_test_runs() {
    let dir = tempfile::tempdir().unwrap();
    let bins = crate::bins::BinManager::with_root(dir.path().join("bin"));
    assert!(bins.hold_gpu_test());
    let spec = DownloadSpec {
        section_start_s: Some(5.),
        section_end_s: Some(9.),
        force_keyframes_at_cuts: true,
        ..Default::default()
    };
    // No wait and no guess: the encoder is still unknown.
    let v = summary(&bins, spec.clone(), "Clipe", Some(60.));
    assert_eq!(
        (v["encoder"].clone(), v["cpu_reason"].clone()),
        (Value::Null, json!("checking"))
    );
    // A size limit is the CPU's whatever the test finds.
    let limited = DownloadSpec {
        workshop: WorkshopSpec {
            target_bytes: Some(8_000_000),
            ..Default::default()
        },
        ..spec.clone()
    };
    let v = summary(&bins, limited, "Clipe", Some(60.));
    assert_eq!(
        (v["encoder"].clone(), v["cpu_reason"].clone()),
        (json!("libx264"), json!("size_limit"))
    );
    // Once the test ends (`bins:status` with `gpu_checked`), the same request names the GPU.
    bins.release_gpu_test(vec!["h264_nvenc".into()]);
    let v = summary(&bins, spec, "Clipe", Some(60.));
    assert_eq!(
        (v["encoder"].clone(), v["cpu_reason"].clone()),
        (json!("h264_nvenc"), Value::Null)
    );
}

#[test]
fn output_budget_accounts_for_audio_and_duration() {
    assert_eq!(rate(10_000_000, 10., 128), 7_392_000);
    assert_eq!(rate(10_000_000, 10., 0), 7_520_000);
    assert_eq!(rate(10_000_000, 20., 0), 3_760_000);
    assert_eq!(rate(1, 0., 0), 0);
    let ws = WorkshopSpec {
        target_size_mb: Some(1.),
        ..Default::default()
    };
    assert_eq!(limit(&ws), Some(1_048_576));
    assert_eq!(
        limit(&WorkshopSpec {
            target_bytes: Some(1_000_000),
            ..ws
        }),
        Some(1_000_000)
    );
}
