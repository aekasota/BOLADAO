//! Offline edition. Only typed operations cross IPC. Files are probed again before rendering.
use crate::{
    bins::BinManager,
    ipc::AppState,
    job::ActiveJobHandle,
    winproc::{run_hidden_output, ProcessPriority},
    workshop::run_ffmpeg_with_progress,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    ffi::OsString,
    fs,
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, LazyLock,
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tauri::{
    http::{Request, Response},
    State,
};
use uuid::Uuid;

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Asset {
    pub path: PathBuf,
    pub duration: f64,
    pub size: u64,
    modified: u128,
    pub video: Option<String>,
    pub audio: Vec<String>,
    pub height: u64,
    pub width: u64,
    #[serde(default, skip_deserializing)]
    pub streams: Value,
    #[serde(default, skip_deserializing)]
    pub token: Option<Uuid>,
}
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Segment {
    pub asset: Asset,
    pub start: f64,
    pub end: f64,
}
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default, deny_unknown_fields)]
pub struct Plan {
    pub tags_only: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub destination: Option<PathBuf>,
    pub keep_tracks: bool,
    pub album_artist: String,
    pub cover: Option<PathBuf>,
    pub crop: Option<[u16; 3]>,
    pub clear_tags: Vec<String>,
    pub subtitle: Option<PathBuf>,
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub subtitles: std::collections::BTreeMap<PathBuf, PathBuf>,
    /// On unless the person turns it off (encoder policy).
    #[serde(default = "gpu_on")]
    pub prefer_gpu: bool,
    pub palette: Option<u16>,
    pub parts: Vec<Segment>,
    pub name: String,
    pub format: String,
    pub artist: String,
    pub title: String,
    pub album: String,
    pub year: String,
    pub genre: String,
    pub track: String,
    pub limit: Option<u64>,
    pub height: Option<u32>,
    pub fps: Option<u32>,
    pub mute: bool,
    pub codec: String,
    pub channel: u8,
    pub audio_index: usize,
    pub speed: Option<f64>,
    pub quick: bool,
    pub pitch: f64,
    pub fade_in: f64,
    pub fade_out: f64,
    pub normalize: bool,
    /// Loudness target when `normalize` is on: −14, −16 (default) or −23 LUFS.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub loudness: Option<f64>,
    pub silence: bool,
    pub bitrate: Option<u32>,
}

/// Why a Workshop command failed, for the interface to read by code, as the phone reads its error codes.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum StudioCode {
    Missing,
    /// ffprobe looked at the file and could not read it.
    Unreadable,
    /// ffprobe did not answer in time or did not start: nothing is known about the file.
    Unchecked,
    TooLong,
    NoTracks,
    SourceChanged,
    Busy,
    GameMode,
    Changed,
    Invalid,
}
/// `{ "code": ..., "message": ..., "path"?: ... }`.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct StudioError {
    pub code: StudioCode,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<PathBuf>,
}
impl StudioCode {
    fn message(self) -> String {
        match self {
            Self::Missing => tr!(
                "O arquivo não está mais lá. Escolha-o de novo.",
                "The file is no longer there. Choose it again.",
                "El archivo ya no está. Elígelo de nuevo."
            ),
            Self::Unreadable => tr!(
                "Não foi possível ler este arquivo como áudio ou vídeo.",
                "This file can't be read as audio or video.",
                "Este archivo no se puede leer como audio o video."
            ),
            Self::Unchecked => tr!(
                "Não deu para examinar o arquivo agora. O computador pode estar muito ocupado; tente de novo.",
                "The file couldn't be checked now. The computer may be very busy; try again.",
                "No se pudo examinar el archivo ahora. El equipo puede estar muy ocupado; inténtalo de nuevo."
            ),
            Self::TooLong => tr!(
                "O arquivo passa de 48 horas.",
                "The file is longer than 48 hours.",
                "El archivo supera las 48 horas."
            ),
            Self::NoTracks => tr!(
                "O arquivo não tem imagem nem som.",
                "The file has no picture or sound.",
                "El archivo no tiene imagen ni sonido."
            ),
            Self::SourceChanged => tr!(
                "O arquivo mudou depois de aberto. Recarregue-o para continuar.",
                "The file changed after it was opened. Reload it to continue.",
                "El archivo cambió después de abrirlo. Recárgalo para continuar."
            ),
            Self::Busy => tr!(
                "Outra prévia está sendo feita. Tente de novo em um instante.",
                "Another preview is being made. Try again in a moment.",
                "Se está haciendo otra vista previa. Inténtalo de nuevo en un momento."
            ),
            Self::GameMode => tr!(
                "A prévia espera o Modo Jogo terminar.",
                "The preview waits for Game Mode to end.",
                "La vista previa espera a que termine el Modo Juego."
            ),
            Self::Changed => tr!(
                "O arquivo mudou ou foi fechado. Abra-o de novo.",
                "The file changed or was closed. Open it again.",
                "El archivo cambió o se cerró. Ábrelo de nuevo."
            ),
            Self::Invalid => invalid(),
        }
    }
}
impl StudioError {
    pub fn new(code: StudioCode) -> Self {
        Self {
            code,
            message: code.message(),
            path: None,
        }
    }
    /// The interface offers "Reload file" for this path without examining the rest again.
    pub fn source_changed(path: &Path) -> Self {
        Self {
            path: Some(path.to_owned()),
            ..Self::new(StudioCode::SourceChanged)
        }
    }
    fn at(mut self, path: &Path) -> Self {
        self.path = Some(path.to_owned());
        self
    }
}
impl From<String> for StudioError {
    fn from(message: String) -> Self {
        Self {
            code: StudioCode::Invalid,
            message,
            path: None,
        }
    }
}
/// The file a plan was made on is still the one on disk.
fn same_source(part: &Segment, fresh: &Asset) -> Result<(), StudioError> {
    if part.asset.size != fresh.size || part.asset.modified != fresh.modified {
        return Err(StudioError::source_changed(&part.asset.path));
    }
    Ok(())
}
/// The leased file a GIF preview reads, unless Game Mode is on or the file changed.
fn gif_source(token: Uuid, game_mode: bool) -> Result<Asset, StudioError> {
    let asset = PLAY
        .lock()
        .touch(token, Instant::now())
        .cloned()
        .ok_or_else(|| StudioError::new(StudioCode::Changed))?;
    if game_mode {
        return Err(StudioError::new(StudioCode::GameMode));
    }
    if stamp(&asset.path).ok() != Some((asset.size, asset.modified)) {
        return Err(StudioError::new(StudioCode::Changed));
    }
    Ok(asset)
}
/// One row of `describe_plans`.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct PlanSummary {
    pub name: String,
    pub note: String,
    pub seconds: f64,
    pub limit: Option<u64>,
    pub kbps: Option<u64>,
    pub codec: Option<String>,
    pub height: Option<u32>,
    pub fps: Option<u32>,
    pub estimate_bytes: Option<u64>,
    /// The video encoder, when the plan encodes video.
    pub encoder: Option<String>,
    pub cpu_reason: Option<CpuReason>,
}
/// What each plan will make: `note` is only the kind of conversion, every fact has a field.
/// Waits for the GPU test of a first start, so the encoder shown is the one that will run.
#[tauri::command]
pub async fn describe_plans(
    state: State<'_, AppState>,
    plans: Vec<Plan>,
) -> Result<Vec<PlanSummary>, String> {
    let caps = state.bins.capabilities().await;
    plans.iter().map(|p| plan_summary(p, &caps)).collect()
}

/// Why a video is encoded on the CPU, for the interface to say (encoder policy).
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CpuReason {
    /// The person turned the GPU off for this plan.
    GpuOff,
    /// No hardware encoder for this codec passed the startup test.
    NoHardware,
    /// Two passes to a size are a CPU recipe.
    SizeLimit,
    /// The GPU test of a first start is still running.
    Checking,
}
/// The encoder for one video, by the app's single policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EncoderChoice {
    pub encoder: &'static str,
    pub hardware: bool,
    pub cpu_reason: Option<CpuReason>,
}
impl EncoderChoice {
    /// The line the queue logs when a video goes to the CPU, so it is never silent (W3-m16).
    pub fn note(&self) -> Option<String> {
        let encoder = self.encoder;
        Some(match self.cpu_reason? {
            CpuReason::GpuOff => tr!(
                "Vídeo na CPU ({encoder}): a GPU está desligada para este arquivo.",
                "Video on the CPU ({encoder}): the GPU is off for this file.",
                "Video en la CPU ({encoder}): la GPU está desactivada para este archivo."
            ),
            CpuReason::NoHardware => tr!(
                "Vídeo na CPU ({encoder}): esta GPU não tem encoder para este formato.",
                "Video on the CPU ({encoder}): this GPU has no encoder for this format.",
                "Video en la CPU ({encoder}): esta GPU no tiene codificador para este formato."
            ),
            CpuReason::SizeLimit => tr!(
                "Vídeo na CPU ({encoder}): o limite de tamanho exige duas passadas.",
                "Video on the CPU ({encoder}): the size limit needs two passes.",
                "Video en la CPU ({encoder}): el límite de tamaño exige dos pasadas."
            ),
            CpuReason::Checking => tr!(
                "Vídeo na CPU ({encoder}): o teste da GPU não terminou a tempo.",
                "Video on the CPU ({encoder}): the GPU test did not finish in time.",
                "Video en la CPU ({encoder}): la prueba de la GPU no terminó a tiempo."
            ),
        })
    }
}
/// Two passes to a size: the CPU recipe, said as such (encoder policy).
pub fn size_limited(codec: &str, caps: &crate::bins::FfmpegCapabilities) -> EncoderChoice {
    EncoderChoice {
        cpu_reason: Some(CpuReason::SizeLimit),
        ..video_encoder_for(codec, false, caps)
    }
}
/// The single encoder policy of the app, for a codec family (`h264`, `hevc`, `av1`, `vp9`):
/// the hardware encoder that passed the startup test (VideoToolbox, NVENC, QSV, AMF), and the
/// CPU one only when the GPU is off for this video or has no encoder for that codec.
pub fn video_encoder_for(
    codec: &str,
    prefer_gpu: bool,
    caps: &crate::bins::FfmpegCapabilities,
) -> EncoderChoice {
    let (hardware, cpu): (&[&'static str], &'static str) = match codec {
        "hevc" | "h265" => (
            &["hevc_videotoolbox", "hevc_nvenc", "hevc_qsv", "hevc_amf"],
            "libx265",
        ),
        "av1" => (&["av1_nvenc", "av1_qsv", "av1_amf"], "libsvtav1"),
        // WebM carries VP9 or AV1.
        "vp9" => (
            &["vp9_qsv", "av1_nvenc", "av1_qsv", "av1_amf"],
            "libvpx-vp9",
        ),
        _ => (
            &["h264_videotoolbox", "h264_nvenc", "h264_qsv", "h264_amf"],
            "libx264",
        ),
    };
    let on_cpu = |reason| EncoderChoice {
        encoder: cpu,
        hardware: false,
        cpu_reason: Some(reason),
    };
    if !prefer_gpu {
        return on_cpu(CpuReason::GpuOff);
    }
    match hardware
        .iter()
        .find(|e| caps.hw_encoders.iter().any(|h| h == *e))
    {
        Some(encoder) => EncoderChoice {
            encoder,
            hardware: true,
            cpu_reason: None,
        },
        // Until the GPU test of a first start ends, the CPU is a guess, not a verdict.
        None if !caps.gpu_checked => on_cpu(CpuReason::Checking),
        None => on_cpu(CpuReason::NoHardware),
    }
}
fn gpu_on() -> bool {
    true
}

/// Formats the Workshop makes from a file the phone sends. Subtitles only when this computer's
/// FFmpeg can `transcribe`: the one of Linux has no Whisper.
pub fn phone_formats(transcribe: bool) -> Vec<&'static str> {
    let mut formats = vec![
        "mp4", "mkv", "webm", "mp3", "m4a", "opus", "flac", "alac", "wav", "aiff", "gif", "png",
    ];
    if transcribe {
        formats.push("srt");
    }
    formats
}

/// A classified Workshop failure: the job error and the last FFmpeg lines, without paths.
#[derive(Debug, Clone)]
pub struct StudioFailure {
    pub error: crate::errors::JobError,
    pub log: Vec<String>,
}

impl From<String> for StudioFailure {
    fn from(message_pt: String) -> Self {
        Self {
            error: crate::errors::JobError {
                code: "studio".into(),
                message_pt,
                hint_pt: None,
                action: crate::errors::ErrorAction::ChangeFormat,
                transient: false,
                suggest_impersonate: false,
            },
            log: Vec::new(),
        }
    }
}

fn fail<T>(e: impl Into<StudioFailure>) -> Result<T, StudioFailure> {
    Err(e.into())
}

/// The last FFmpeg lines for the job log, with every path replaced.
fn ffmpeg_tail(stderr: &str, paths: &[&Path]) -> Vec<String> {
    let body = stderr
        .split_once("): ")
        .filter(|(head, _)| head.starts_with("FFmpeg"))
        .map_or(stderr, |(_, rest)| rest);
    let lines: Vec<&str> = body.lines().filter(|l| !l.trim().is_empty()).collect();
    let start = lines.len().saturating_sub(12);
    lines
        .iter()
        .skip(start)
        .map(|line| {
            let mut line = line.to_string();
            for p in paths {
                let raw = p.to_string_lossy();
                for variant in [raw.to_string(), raw.replace('\\', "/")] {
                    if !variant.is_empty() {
                        line = line.replace(&variant, "<arquivo>");
                    }
                }
            }
            line.split_whitespace()
                .map(|t| {
                    if t.contains(['\\', '/']) {
                        "<arquivo>"
                    } else {
                        t
                    }
                })
                .collect::<Vec<_>>()
                .join(" ")
                .chars()
                .filter(|c| !c.is_control())
                .take(300)
                .collect()
        })
        .collect()
}

/// Classifies an FFmpeg error into a code with an action.
pub fn ffmpeg_failure(stderr: &str, paths: &[&Path]) -> StudioFailure {
    use crate::errors::ErrorAction;
    let lower = stderr.to_ascii_lowercase();
    let has = |needles: &[&str]| needles.iter().any(|n| lower.contains(n));
    let (code, action, transient, message, hint) = if has(&[
        "no space left on device",
        "not enough space",
        "disk full",
        "disk quota exceeded",
    ]) {
        (
            "disk_full",
            ErrorAction::ChangeDestination,
            false,
            tr!(
                "O disco de destino ficou sem espaço.",
                "The destination disk ran out of space.",
                "El disco de destino se quedó sin espacio."
            ),
            tr!(
                "Libere espaço ou troque a pasta de destino.",
                "Free up space or change the destination folder.",
                "Libera espacio o cambia la carpeta de destino."
            ),
        )
    } else if has(&[
        "permission denied",
        "access is denied",
        "operation not permitted",
        "read-only file system",
    ]) {
        (
            "access_denied",
            ErrorAction::ChangeDestination,
            false,
            tr!(
                "O Boladão não conseguiu gravar na pasta de destino.",
                "Boladão couldn't write to the destination folder.",
                "Boladão no pudo escribir en la carpeta de destino."
            ),
            tr!(
                "Escolha outra pasta ou feche o programa que usa o arquivo.",
                "Pick another folder or close the program using the file.",
                "Elige otra carpeta o cierra el programa que usa el archivo."
            ),
        )
    } else if has(&[
        "unknown encoder",
        "encoder not found",
        "no nvenc capable devices",
        "cannot load nvcuda",
        "openencodesessionex failed",
        "no capable devices found",
        "error while opening encoder",
        "could not open encoder",
    ]) {
        (
            "encoder_unavailable",
            ErrorAction::ChangeFormat,
            false,
            tr!(
                "O codificador escolhido não funciona neste computador.",
                "The chosen encoder doesn't work on this computer.",
                "El codificador elegido no funciona en este equipo."
            ),
            tr!(
                "Escolha outro formato ou codec.",
                "Pick another format or codec.",
                "Elige otro formato o códec."
            ),
        )
    } else if has(&[
        "invalid data found when processing input",
        "moov atom not found",
        "could not find codec parameters",
        "error while decoding",
    ]) {
        (
            "input_unreadable",
            ErrorAction::None,
            false,
            tr!(
                "O arquivo de origem está danificado ou incompleto.",
                "The source file is damaged or incomplete.",
                "El archivo de origen está dañado o incompleto."
            ),
            tr!(
                "Use outra cópia do arquivo.",
                "Use another copy of the file.",
                "Usa otra copia del archivo."
            ),
        )
    } else if has(&[
        "error initializing filter",
        "error reinitializing filters",
        "no such filter",
        "error configuring filter",
    ]) {
        (
            "filter_failed",
            ErrorAction::ChangeFormat,
            false,
            tr!(
                "Uma das edições não pôde ser aplicada a este arquivo.",
                "One of the edits couldn't be applied to this file.",
                "Una de las ediciones no se pudo aplicar a este archivo."
            ),
            tr!(
                "Desative a última edição e tente de novo.",
                "Turn off the last edit and try again.",
                "Desactiva la última edición e inténtalo de nuevo."
            ),
        )
    } else if has(&["cannot allocate memory", "out of memory"]) {
        (
            "out_of_memory",
            ErrorAction::Retry,
            true,
            tr!(
                "Faltou memória para converter.",
                "There wasn't enough memory to convert.",
                "No hubo memoria suficiente para convertir."
            ),
            tr!(
                "Feche outros programas e tente de novo.",
                "Close other programs and try again.",
                "Cierra otros programas e inténtalo de nuevo."
            ),
        )
    } else {
        (
            "ffmpeg_failed",
            ErrorAction::Retry,
            true,
            tr!(
                "A conversão falhou.",
                "The conversion failed.",
                "La conversión falló."
            ),
            tr!(
                "Tente de novo. Se continuar, troque o formato.",
                "Try again. If it keeps failing, change the format.",
                "Inténtalo de nuevo. Si sigue, cambia el formato."
            ),
        )
    };
    StudioFailure {
        error: crate::errors::JobError {
            code: code.into(),
            message_pt: message,
            hint_pt: Some(hint),
            action,
            transient,
            suggest_impersonate: false,
        },
        log: ffmpeg_tail(stderr, paths),
    }
}

/// Width and height as shown, after the rotation a phone camera records.
fn display_size(stream: &Value) -> (u64, u64) {
    let (w, h) = (
        stream["width"].as_u64().unwrap_or(0),
        stream["height"].as_u64().unwrap_or(0),
    );
    let rotation = stream["side_data_list"]
        .as_array()
        .into_iter()
        .flatten()
        .find_map(|d| d["rotation"].as_f64())
        .unwrap_or(0.);
    if ((rotation / 90.).round() as i64).rem_euclid(2) == 1 {
        (h, w)
    } else {
        (w, h)
    }
}
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default, deny_unknown_fields)]
pub struct Edits {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub join_cuts: Vec<[f64; 2]>,
    pub name: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub album_artist: String,
    pub year: String,
    pub track: String,
    pub genre: String,
    pub cover: Option<PathBuf>,
    pub crop: Option<[u16; 3]>,
    pub clear_tags: Vec<String>,
}
impl Edits {
    fn tags(&self) -> [(&str, &str); 7] {
        [
            ("title", &self.title),
            ("artist", &self.artist),
            ("album_artist", &self.album_artist),
            ("album", &self.album),
            ("date", &self.year),
            ("track", &self.track),
            ("genre", &self.genre),
        ]
    }
    pub fn active(&self) -> bool {
        self.cover.is_some()
            || !self.clear_tags.is_empty()
            || self.tags().iter().any(|(_, v)| !v.is_empty())
    }
}
fn crop_filter(crop: Option<[u16; 3]>) -> Result<String, String> {
    let [zoom, x, y] = crop.unwrap_or([100, 50, 50]);
    if !(100..=300).contains(&zoom) || x > 100 || y > 100 {
        return Err(invalid());
    }
    let side = zoom * 8;
    Ok(format!("scale={side}:{side}:force_original_aspect_ratio=increase,crop=800:800:(iw-800)*{x}/100:(ih-800)*{y}/100"))
}
// A path ending in .jpg can make FFmpeg guess an image sequence. Read one
// image using the demuxer selected by the actual header, even for renamed art.
fn cover_format(path: &Path) -> Result<&'static str, String> {
    let mut header = [0u8; 8];
    fs::File::open(path)
        .and_then(|mut f| f.read_exact(&mut header))
        .map_err(|_| invalid())?;
    if header == *b"\x89PNG\r\n\x1a\n" {
        Ok("png_pipe")
    } else if header.starts_with(&[0xff, 0xd8, 0xff]) {
        Ok("jpeg_pipe")
    } else {
        Err(invalid())
    }
}
#[test]
fn artwork_requires_an_image_header_not_a_file_extension() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cover.jpg");
    fs::write(&path, b"not an image").unwrap();
    assert!(cover_format(&path).is_err());
    fs::write(&path, b"\x89PNG\r\n\x1a\n").unwrap();
    assert_eq!(cover_format(&path).unwrap(), "png_pipe");
    fs::write(&path, b"\xff\xd8\xff\xe0\x00\x10JF").unwrap();
    assert_eq!(cover_format(&path).unwrap(), "jpeg_pipe");
}
async fn check_cover(bins: &BinManager, path: &Path) -> Result<(), String> {
    let checked = cover_dimensions(bins, path).await;
    checked.map(|_| ()).map_err(|e| e.message)
}
pub(crate) async fn cover_dimensions(
    bins: &BinManager,
    path: &Path,
) -> Result<(u64, u64), StudioError> {
    if !path.is_absolute() || stamp(path)?.0 > 20_000_000 {
        return Err(invalid().into());
    }
    let mut args: Vec<OsString> = [
        "-v",
        "error",
        "-protocol_whitelist",
        "file",
        "-format_whitelist",
        "png_pipe,jpeg_pipe",
        "-f",
        cover_format(path)?,
        "-show_entries",
        "stream=width,height,codec_name",
        "-of",
        "json",
        "-i",
    ]
    .map(Into::into)
    .to_vec();
    args.push(path.into());
    let (rc, data) = examine(&bins.ffprobe_exe(), &args, EXAMINE_LIMIT).await?;
    let info: Value = serde_json::from_str(&data).map_err(|_| invalid())?;
    let s = &info["streams"][0];
    let pixels = s["width"]
        .as_u64()
        .unwrap_or(0)
        .saturating_mul(s["height"].as_u64().unwrap_or(0));
    if rc != 0
        || !matches!(s["codec_name"].as_str(), Some("mjpeg" | "png"))
        || !(1..=36000000).contains(&pixels)
    {
        return Err(invalid().into());
    }
    Ok((
        s["width"].as_u64().ok_or_else(invalid)?,
        s["height"].as_u64().ok_or_else(invalid)?,
    ))
}
#[tauri::command]
pub async fn cover_preview(
    state: State<'_, AppState>,
    path: PathBuf,
) -> Result<tauri::ipc::Response, String> {
    check_cover(&state.bins, &path).await?;
    let mut bytes = Vec::new();
    fs::File::open(path)
        .map_err(|_| invalid())?
        .take(20_000_001)
        .read_to_end(&mut bytes)
        .map_err(|_| invalid())?;
    if bytes.len() > 20_000_000 {
        return Err(invalid());
    }
    Ok(tauri::ipc::Response::new(bytes))
}
#[test]
fn square_crop_is_bounded() {
    assert!(crop_filter(Some([300, 100, 0])).unwrap().contains("2400"));
    assert!(crop_filter(Some([301, 50, 50])).is_err());
    assert!(crop_filter(Some([100, 110, 0])).is_err())
}
fn verify_tags(
    streams: &Value,
    format: &str,
    fields: [(&str, &str); 7],
    cleared: &[String],
) -> Result<(), String> {
    for (key, value) in fields {
        if value.is_empty() && !cleared.iter().any(|k| k == key) {
            continue;
        }
        // RIFF INFO (WAV) has no album artist field: FFmpeg drops it on write.
        if format.eq_ignore_ascii_case("wav") && key == "album_artist" {
            continue;
        }
        // Vorbis comments (including Opus) belong to the audio stream.
        let actual = std::iter::once(&streams["format"])
            .chain(
                streams["streams"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|s| s["codec_type"] == "audio"),
            )
            .find_map(|section| {
                section["tags"]
                    .as_object()?
                    .iter()
                    .find(|(k, _)| k.eq_ignore_ascii_case(key))?
                    .1
                    .as_str()
            })
            .unwrap_or_default();
        if value != actual {
            return Err(tr!(
                "O formato não preservou o campo {key}.",
                "The format did not retain {key}.",
                "El formato no conservó el campo {key}."
            ));
        }
    }
    Ok(())
}
pub async fn apply_tags(
    edits: &Edits,
    file: &Path,
    bins: &BinManager,
    handle: &ActiveJobHandle,
    prio: ProcessPriority,
) -> Result<(), String> {
    let ext = file
        .extension()
        .and_then(|e| e.to_str())
        .ok_or_else(invalid)?;
    let target = file.with_file_name(format!("{}.{}", Uuid::new_v4(), ext));
    write_tags(edits, file, &target, bins, handle, prio).await?;
    fs::rename(&target, file).map_err(|e| {
        let _ = fs::remove_file(&target);
        e.to_string()
    })
}
async fn write_tags(
    edits: &Edits,
    file: &Path,
    target: &Path,
    bins: &BinManager,
    handle: &ActiveJobHandle,
    prio: ProcessPriority,
) -> Result<(), String> {
    let ext = target
        .extension()
        .and_then(|e| e.to_str())
        .ok_or_else(invalid)?;

    let mut args = input(file);
    if let Some(cover) = &edits.cover {
        check_cover(bins, cover).await?;
        if !matches!(ext, "mp3" | "m4a" | "flac" | "mp4") || stamp(cover)?.0 > 20000000 {
            return Err(invalid());
        }
        args.extend(
            [
                "-protocol_whitelist",
                "file",
                "-format_whitelist",
                "jpeg_pipe,png_pipe",
                "-f",
                cover_format(cover)?,
                "-i",
            ]
            .map(OsString::from),
        );
        args.push(cover.into());
        args.extend(
            [
                "-map", "0:V?", "-map", "0:a?", "-map", "0:s?", "-map", "1:v:0", "-c", "copy",
            ]
            .map(OsString::from),
        );
        let original = probe(bins, file.to_owned()).await?;
        let n = original.streams["streams"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|s| s["codec_type"] == "video" && s["disposition"]["attached_pic"] != 1)
            .count();
        args.extend(
            [
                format!("-c:v:{n}"),
                "mjpeg".into(),
                format!("-filter:v:{n}"),
                crop_filter(edits.crop)?.into(),
                format!("-disposition:v:{n}"),
                "attached_pic".into(),
            ]
            .map(OsString::from),
        );
    } else {
        args.extend(["-map", "0", "-c", "copy"].map(OsString::from))
    }
    if matches!(ext, "aiff" | "aif") {
        args.extend(["-write_id3v2", "1"].map(OsString::from));
    }
    for (k, v) in edits.tags() {
        if !v.is_empty() || edits.clear_tags.iter().any(|x| x == k) {
            if v.len() > 512 || v.chars().any(char::is_control) {
                return Err(invalid());
            }
            args.extend(["-metadata".into(), format!("{k}={v}").into()]);
        }
    }
    args.push(target.as_os_str().to_owned());
    let result = async {
        run_ffmpeg_with_progress(
            &handle.job_group,
            &bins.ffmpeg_exe(),
            &args,
            None,
            prio,
            |_| {},
        )
        .await
        .map_err(|_| invalid())?;
        let verified = probe(bins, target.to_owned()).await?;
        verify_tags(&verified.streams, ext, edits.tags(), &edits.clear_tags)?;
        if edits.cover.is_some()
            && !verified.streams["streams"]
                .as_array()
                .is_some_and(|list| list.iter().any(|v| v["disposition"]["attached_pic"] == 1))
        {
            return Err(tr!(
                "Capa não confirmada.",
                "Cover could not be verified.",
                "No se confirmó la portada."
            ));
        }
        if handle.canceled_flag.load(Ordering::SeqCst) || handle.paused_flag.load(Ordering::SeqCst)
        {
            return Err(invalid());
        }
        Ok(())
    }
    .await;
    if result.is_err() {
        let _ = fs::remove_file(target);
    }
    result
}

#[cfg(test)]
fn remap_subtitles(text: &str, plan: &Plan) -> Result<String, String> {
    map_captions(plan, |_| Ok(text.to_owned()))
}
fn map_captions(
    plan: &Plan,
    mut load: impl FnMut(&Path) -> Result<String, String>,
) -> Result<String, String> {
    use std::fmt::Write;
    let bad = || {
        tr!(
            "Confira a legenda SRT em UTF-8 e o intervalo selecionado.",
            "Check the UTF-8 SRT file and the selected range.",
            "Comprueba el SRT en UTF-8 y el intervalo seleccionado."
        )
        .to_string()
    };
    fn time(raw: &str) -> Option<u64> {
        let mut fields = raw.trim().split([':', ',', '.']);
        let mut number = || fields.next()?.parse::<u64>().ok();
        let (h, m, s, ms) = (number()?, number()?, number()?, number()?);
        (fields.next().is_none() && h < 1000 && m < 60 && s < 60 && ms < 1000)
            .then(|| ((h * 60 + m) * 60 + s) * 1000 + ms)
    }
    fn stamp(ms: u64) -> String {
        format!(
            "{:02}:{:02}:{:02},{:03}",
            ms / 3600000,
            ms / 60000 % 60,
            ms / 1000 % 60,
            ms % 1000
        )
    }
    let mut tracks = std::collections::HashMap::new();
    let mut total = 0;
    for path in plan.subtitle.iter().chain(plan.subtitles.values()) {
        if tracks.contains_key(path) {
            continue;
        }
        let text = load(path)?;
        total += text.len();
        if total > 10_000_000 {
            return Err(bad());
        }
        let text = text
            .trim_start_matches('\u{feff}')
            .replace("\r\n", "\n")
            .replace('\r', "\n");
        let mut cues = Vec::new();
        for block in text.split("\n\n").map(str::trim).filter(|s| !s.is_empty()) {
            let (first, rest) = block.split_once('\n').ok_or_else(bad)?;
            let (timing, body) = if first.contains("-->") {
                (first, rest)
            } else {
                rest.split_once('\n').ok_or_else(bad)?
            };
            let (l, r) = timing.split_once("-->").ok_or_else(bad)?;
            let start = time(l).ok_or_else(bad)?;
            let end = time(r.split_whitespace().next().ok_or_else(bad)?).ok_or_else(bad)?;
            if end <= start || cues.len() >= 100_000 {
                return Err(bad());
            }
            cues.push((start, end, body.to_owned()));
        }
        cues.sort_by_key(|c| c.0);
        if cues.is_empty() {
            return Err(bad());
        }
        tracks.insert(path, cues);
    }
    let speed = plan.speed.unwrap_or(1.);
    let mut elapsed = 0.;
    let mut out = String::new();
    let mut index = 0;
    for part in &plan.parts {
        let left = (part.start * 1000.).round() as u64;
        let right = (part.end * 1000.).round() as u64;
        let track = plan
            .subtitles
            .get(&part.asset.path)
            .or(plan.subtitle.as_ref())
            .and_then(|p| tracks.get(p));
        for &(start, end, ref body) in track.into_iter().flatten() {
            if start >= right {
                break;
            }
            if end <= left {
                continue;
            }
            let shift = |t: u64| ((elapsed + (t - left) as f64) / speed).round() as u64;
            let (a, b) = (shift(start.max(left)), shift(end.min(right)));
            if a >= b {
                continue;
            }
            index += 1;
            writeln!(out, "{index}\n{} --> {}\n{body}\n", stamp(a), stamp(b)).map_err(|_| bad())?;
            if out.len() > 20_000_000 {
                return Err(bad());
            }
        }
        elapsed += (part.end - part.start) * 1000.;
    }
    if out.is_empty() {
        return Err(bad());
    }
    Ok(out)
}
fn invalid() -> String {
    tr!(
        "Confira o arquivo, os trechos e o formato de saída.",
        "Check the file, the clips and the output format.",
        "Revisa el archivo, los cortes y el formato de salida."
    )
}
fn budget_error() -> String {
    tr!(
        "O resultado não cabe no limite. Aumente o tamanho ou reduza a duração.",
        "The result exceeds the limit. Increase it or shorten the selection.",
        "El resultado supera el límite. Auméntalo o acorta la selección."
    )
}
fn stamp(path: &Path) -> Result<(u64, u128), String> {
    let m = fs::symlink_metadata(path).map_err(|_| invalid())?;
    if !m.is_file() || m.len() == 0 {
        return Err(invalid());
    }
    Ok((
        m.len(),
        m.modified()
            .map_err(|_| invalid())?
            .duration_since(UNIX_EPOCH)
            .map_err(|_| invalid())?
            .as_micros(),
    ))
}
const DEMUX: &str = "mov,matroska,webm,avi,mp3,wav,flac,ogg,aac,aiff,mpeg,mpegts,asf,flv";
fn input(path: &Path) -> Vec<OsString> {
    let mut args: Vec<OsString> = [
        "-protocol_whitelist",
        "file",
        "-format_whitelist",
        DEMUX,
        "-i",
    ]
    .into_iter()
    .map(Into::into)
    .collect();
    args.push(path.into());
    args
}
pub async fn probe(bins: &BinManager, path: PathBuf) -> Result<Asset, String> {
    probe_checked(bins, path).await.map_err(|e| e.message)
}
/// How long ffprobe may take. It answers in well under a second; only a machine with nothing
/// left to give, or a disk that is waking up, takes longer.
const EXAMINE_LIMIT: Duration = Duration::from_secs(60);
/// Runs ffprobe for someone who is waiting for the answer. A run that does not finish in
/// `limit`, or does not start, is `Unchecked`: that says nothing about the file.
async fn examine(
    ffprobe: &Path,
    args: &[OsString],
    limit: Duration,
) -> Result<(i32, String), StudioError> {
    match tokio::time::timeout(
        limit,
        run_hidden_output(ffprobe, args, ProcessPriority::Normal),
    )
    .await
    {
        Ok(Ok((code, out, _))) => Ok((code, out)),
        _ => Err(StudioError::new(StudioCode::Unchecked)),
    }
}
/// `probe` with the reason as a code: missing, unreadable, not checked, too long or without
/// tracks.
pub(crate) async fn probe_checked(bins: &BinManager, path: PathBuf) -> Result<Asset, StudioError> {
    let unreadable = || StudioError::new(StudioCode::Unreadable);
    if !path.is_absolute() || !crate::mobile::is_media(&path) {
        return Err(unreadable());
    }
    let (size, modified) = match fs::symlink_metadata(&path) {
        Err(_) => return Err(StudioError::new(StudioCode::Missing)),
        Ok(_) => stamp(&path).map_err(|_| unreadable())?,
    };
    let mut args:Vec<OsString>=["-v","error","-show_entries","format=duration:format_tags=title,artist,album,album_artist,genre,date,track:stream=index,codec_type,codec_name,width,height,sample_rate,channels,r_frame_rate,color_transfer,pix_fmt,bits_per_sample:stream_tags=language,title,artist,album,album_artist,genre,date,track,TITLE,ARTIST,ALBUM,ALBUM_ARTIST,GENRE,DATE,TRACK:stream_disposition=attached_pic:stream_side_data=rotation:chapter=start_time,end_time","-of","json"].into_iter().map(Into::into).collect();
    args.extend(input(&path));
    let (code, out) = examine(&bins.ffprobe_exe(), &args, EXAMINE_LIMIT).await?;
    if code != 0 || out.len() > 1024 * 1024 {
        return Err(unreadable());
    }
    let streams: Value = serde_json::from_str(&out).map_err(|_| unreadable())?;
    asset_from(path, size, modified, streams)
}
/// The asset ffprobe described.
fn asset_from(
    path: PathBuf,
    size: u64,
    modified: u128,
    mut streams: Value,
) -> Result<Asset, StudioError> {
    // Ogg/Opus metadata is normally on the audio stream. Keep the original track
    // tags and expose a unified view for the Workshop when the container has none.
    if let Some(tags) = streams["streams"]
        .as_array()
        .and_then(|list| list.iter().find(|t| t["codec_type"] == "audio"))
        .and_then(|s| s["tags"].as_object())
        .cloned()
    {
        for (key, value) in tags {
            let key = key.to_ascii_lowercase();
            if matches!(
                key.as_str(),
                "title" | "artist" | "album" | "album_artist" | "track" | "date" | "genre"
            ) && streams["format"]["tags"][&key].is_null()
            {
                streams["format"]["tags"][&key] = value;
            }
        }
    }
    let unreadable = || StudioError::new(StudioCode::Unreadable);
    let duration: f64 = streams["format"]["duration"]
        .as_str()
        .and_then(|s| s.parse().ok())
        .ok_or_else(unreadable)?;
    let tracks = streams["streams"].as_array().ok_or_else(unreadable)?;
    let v = tracks
        .iter()
        .find(|s| s["codec_type"] == "video" && s["disposition"]["attached_pic"] != 1);
    let video = v.and_then(|s| s["codec_name"].as_str()).map(str::to_owned);
    let audio: Vec<_> = tracks
        .iter()
        .filter(|s| s["codec_type"] == "audio")
        .map(|s| {
            format!(
                "{} {}",
                s["codec_name"].as_str().unwrap_or("?"),
                s["tags"]["language"].as_str().unwrap_or("")
            )
        })
        .collect();
    // FFmpeg rotates the frames on decode, so joins and scaling use the displayed size.
    let (width, height) = v.map(display_size).unwrap_or((0, 0));
    if duration > 172800. {
        return Err(StudioError::new(StudioCode::TooLong));
    }
    if video.is_none() && audio.is_empty() {
        return Err(StudioError::new(StudioCode::NoTracks));
    }
    if !duration.is_finite()
        || duration < 0.001
        || tracks.len() > 64
        || width.saturating_mul(height) > 35000000
    {
        return Err(unreadable());
    }
    Ok(Asset {
        path,
        size,
        modified,
        duration,
        video,
        audio,
        width,
        height,
        streams,
        token: None,
    })
}
/// A player lease lasts this long without use.
const LEASE_IDLE: Duration = Duration::from_secs(2 * 3600);
/// At most this many leases; the least recently used makes room for a new one.
const LEASE_CAP: usize = 1024;
struct Lease {
    id: Uuid,
    asset: Asset,
    used: Instant,
}
/// Files the interface may play, each behind a token the interface holds.
#[derive(Default)]
struct Leases(std::collections::VecDeque<Lease>);
impl Leases {
    fn grant(&mut self, asset: Asset, now: Instant) -> Uuid {
        self.prune(now);
        while self.0.len() >= LEASE_CAP {
            let oldest = self
                .0
                .iter()
                .enumerate()
                .min_by_key(|(_, l)| l.used)
                .map(|(i, _)| i);
            match oldest {
                Some(i) => drop(self.0.remove(i)),
                None => break,
            }
        }
        let id = Uuid::new_v4();
        self.0.push_back(Lease {
            id,
            asset,
            used: now,
        });
        id
    }
    /// The leased file, counting as a use.
    fn touch(&mut self, id: Uuid, now: Instant) -> Option<&Asset> {
        self.prune(now);
        let lease = self.0.iter_mut().find(|l| l.id == id)?;
        lease.used = now;
        Some(&lease.asset)
    }
    fn contains(&self, id: Uuid) -> bool {
        self.0.iter().any(|l| l.id == id)
    }
    fn revoke(&mut self, id: Uuid) {
        self.0.retain(|l| l.id != id);
    }
    fn clear(&mut self) {
        self.0.clear();
    }
    fn prune(&mut self, now: Instant) {
        self.0
            .retain(|l| now.saturating_duration_since(l.used) < LEASE_IDLE);
    }
    fn paths(&self) -> Vec<PathBuf> {
        self.0.iter().map(|l| l.asset.path.clone()).collect()
    }
}
static PLAY: LazyLock<parking_lot::Mutex<Leases>> = LazyLock::new(Default::default);

/// The compatible proxy being made: asking for another file or track cancels it.
#[derive(Default)]
struct ProxyRequests(parking_lot::Mutex<Option<((Uuid, usize), Arc<AtomicBool>)>>);
impl ProxyRequests {
    fn begin(&self, key: (Uuid, usize)) -> Arc<AtomicBool> {
        let mut current = self.0.lock();
        if let Some((running, flag)) = current.as_ref() {
            if *running == key {
                return flag.clone();
            }
            flag.store(true, Ordering::SeqCst);
        }
        let flag = Arc::new(AtomicBool::new(false));
        *current = Some((key, flag.clone()));
        flag
    }
}
static PROXIES: LazyLock<ProxyRequests> = LazyLock::new(Default::default);

/// Interrupted proxies, and cached proxies and samples nobody plays that are older than
/// `max_age` or beyond `budget` bytes, oldest first.
fn sweep_playback(dir: &Path, leased: &[PathBuf], budget: u64, max_age: Duration, now: SystemTime) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut kept = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = entry.metadata() else { continue };
        if !meta.is_file() {
            continue;
        }
        let interrupted = matches!(
            path.extension().and_then(|x| x.to_str()),
            Some("mp4" | "m4a")
        ) && path
            .file_stem()
            .and_then(|s| s.to_str())
            .is_some_and(|s| Uuid::parse_str(s).is_ok());
        if interrupted {
            let _ = fs::remove_file(&path);
            continue;
        }
        if !is_preview(&path) {
            continue;
        }
        let age = meta
            .modified()
            .ok()
            .and_then(|t| now.duration_since(t).ok())
            .unwrap_or_default();
        let playing = leased.contains(&path);
        if age > max_age && !playing {
            let _ = fs::remove_file(&path);
        } else {
            kept.push((age, meta.len(), playing, path));
        }
    }
    let mut total: u64 = kept.iter().map(|k| k.1).sum();
    // Oldest first; a file being played stays whatever its age.
    kept.sort_by(|a, b| b.0.cmp(&a.0));
    for (_, len, playing, path) in kept {
        if total <= budget {
            break;
        }
        if !playing && fs::remove_file(&path).is_ok() {
            total = total.saturating_sub(len);
        }
    }
}
/// Work folders of samples a crash interrupted. Called while no sample runs.
pub(crate) fn sweep_sample_scratch(dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let named = entry
            .file_name()
            .to_str()
            .is_some_and(|n| Uuid::parse_str(n).is_ok());
        // Never follows a link out of the cache.
        if named && entry.file_type().is_ok_and(|t| t.is_dir()) {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

pub(crate) fn preview_dir() -> PathBuf {
    crate::paths::app_local_dir().join("cache").join("playback")
}
pub(crate) fn is_preview(path: &Path) -> bool {
    matches!(
        path.extension().and_then(|x| x.to_str()),
        Some("mp4" | "m4a")
    ) && path
        .file_stem()
        .and_then(|x| x.to_str())
        .is_some_and(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
}
pub(crate) fn openable(path: &Path) -> bool {
    let mut leases = PLAY.lock();
    leases.prune(Instant::now());
    leases.0.iter().any(|l| {
        l.asset.path == path && stamp(path).is_ok_and(|v| v == (l.asset.size, l.asset.modified))
    })
}
pub(crate) fn playing() -> bool {
    let mut leases = PLAY.lock();
    leases.prune(Instant::now());
    !leases.0.is_empty()
}
/// Drops every lease: the interface that held them reloaded.
#[tauri::command]
pub fn revoke_all_media() {
    PLAY.lock().clear();
}
#[tauri::command]
pub async fn compatible_media(
    state: State<'_, AppState>,
    token: Uuid,
    audio_index: Option<usize>,
) -> Result<Asset, String> {
    use sha2::{Digest, Sha256};
    static SLOT: LazyLock<tokio::sync::Semaphore> =
        LazyLock::new(|| tokio::sync::Semaphore::new(1));
    let audio_index = audio_index.unwrap_or_default();
    // Another file or track supersedes this request; the same one shares the work.
    let superseded = PROXIES.begin((token, audio_index));
    let _slot = SLOT.acquire().await.map_err(|_| invalid())?;
    if superseded.load(Ordering::SeqCst) {
        return Err(invalid());
    }
    let asset = PLAY
        .lock()
        .touch(token, Instant::now())
        .cloned()
        .ok_or_else(invalid)?;
    if stamp(&asset.path)? != (asset.size, asset.modified) || state.gamemode.status().active {
        return Err(invalid());
    }
    if audio_index >= asset.audio.len().max(1) {
        return Err(invalid());
    }
    let root = preview_dir();
    fs::create_dir_all(&root).map_err(|_| invalid())?;
    let ext = if asset.video.is_some() { "mp4" } else { "m4a" };
    let hash = hex::encode(Sha256::digest(format!(
        "v2:{audio_index}:{}:{}:{}",
        asset.path.display(),
        asset.size,
        asset.modified
    )));
    let file = root.join(format!("{hash}.{ext}"));
    if file.is_file() {
        // The cache is swept oldest first: a reused proxy counts as new.
        let _ = fs::File::options()
            .write(true)
            .open(&file)
            .and_then(|f| f.set_modified(SystemTime::now()));
    } else {
        // The slot is held, so no other proxy is being written while the cache is swept.
        sweep_playback_cache();
        if asset.duration > 7200.
            || crate::paths::free_disk_bytes(&root)
                .is_none_or(|n| n < (asset.duration * 250000.) as u64 + 268435456)
        {
            return Err(invalid());
        }
        let tmp = root.join(format!("{}.{}", Uuid::new_v4(), ext));
        let mut args = input(&asset.path);
        // Preserve compatible H.264 picture and AAC sound in a new container.
        // Unknown pixel formats and high bit depth still require a compatible proxy.
        let copy_picture = asset.video.as_deref() == Some("h264")
            && asset.streams["streams"].as_array().is_some_and(|list| {
                list.iter()
                    .any(|v| v["codec_name"] == "h264" && v["pix_fmt"] == "yuv420p")
            });
        if copy_picture {
            args.extend(["-map", "0:V:0", "-c:v", "copy"].map(OsString::from));
        } else if asset.video.is_some() {
            // Owner's GPU rule: the validated hardware encoder makes the picture; libx264 only
            // where the PC has none.
            args.extend(proxy_video_for(&state.bins).await)
        }
        args.extend([
            OsString::from("-map"),
            OsString::from(format!("0:a:{audio_index}?")),
        ]);
        if asset
            .audio
            .get(audio_index)
            .is_some_and(|s| s.starts_with("aac "))
        {
            args.extend(["-c:a", "copy"].map(OsString::from));
        } else {
            args.extend(["-ac", "2", "-c:a", "aac", "-b:a", "128k"].map(OsString::from));
        }
        args.extend(["-map_metadata", "-1", "-movflags", "+faststart"].map(OsString::from));
        args.push(tmp.clone().into_os_string());
        let group = crate::winproc::JobGroup::new().map_err(|_| invalid())?;
        let ff = state.bins.ffmpeg_exe();
        let proc = run_ffmpeg_with_progress(
            &group,
            &ff,
            &args,
            Some(asset.duration),
            ProcessPriority::Idle,
            |_| {},
        );
        tokio::pin!(proc);
        let valid = loop {
            tokio::select! {
            done=&mut proc=>break done.is_ok(),
            _=tokio::time::sleep(std::time::Duration::from_millis(500))=>{
            let wanted = !superseded.load(Ordering::SeqCst) && PLAY.lock().touch(token, Instant::now()).is_some();
            if state.gamemode.status().active || !wanted {group.terminate();let _=proc.await;break false}
            }
            }
        };
        if !valid
            || probe(&state.bins, tmp.clone()).await.is_err()
            || fs::rename(&tmp, &file).is_err()
        {
            let _ = fs::remove_file(tmp);
            return Err(invalid());
        }
    }
    if !PLAY.lock().contains(token) {
        return Err(invalid());
    }
    inspect_media(state, file).await.map_err(|e| e.message)
}
/// The encoder of the playback proxy: the hardware H.264 encoder that passed the startup test
/// (VideoToolbox, NVENC, QSV, AMF, in that order), and libx264 only when there is none.
fn proxy_encoder(caps: &crate::bins::FfmpegCapabilities) -> &'static str {
    video_encoder_for("h264", true, caps).encoder
}
/// The proxy's video arguments once the GPU test of a first start answered (W3-I4): read
/// before it, the encoder list is still empty and the proxy would go to the CPU.
async fn proxy_video_for(bins: &BinManager) -> Vec<OsString> {
    proxy_video(proxy_encoder(&bins.capabilities().await))
}
/// The video part of the playback proxy, at most 960x540: fast, low latency, about 1.2 Mb/s.
fn proxy_video(encoder: &str) -> Vec<OsString> {
    let mut args: Vec<OsString> = [
        "-map",
        "0:V:0",
        "-vf",
        "scale=w='min(iw,960)':h='min(ih,540)':force_original_aspect_ratio=decrease:force_divisible_by=2",
        "-c:v",
        encoder,
    ]
    .map(OsString::from)
    .to_vec();
    let tuning: &[&str] = if encoder.contains("nvenc") {
        &[
            "-preset", "p4", "-tune", "ll", "-rc", "vbr", "-cq", "23", "-b:v", "1200k",
        ]
    } else if encoder.contains("qsv") {
        &["-preset", "veryfast", "-b:v", "1200k"]
    } else if encoder.contains("amf") {
        &[
            "-usage",
            "lowlatency",
            "-quality",
            "speed",
            "-rc",
            "vbr_peak",
            "-b:v",
            "1200k",
        ]
    } else if encoder.ends_with("_videotoolbox") {
        &["-realtime", "1", "-b:v", "1200k"]
    } else {
        &["-preset", "veryfast", "-threads", "2"]
    };
    args.extend(tuning.iter().map(OsString::from));
    if !encoder.ends_with("_videotoolbox") {
        args.extend(["-maxrate", "1400k", "-bufsize", "2800k"].map(OsString::from));
    }
    // QSV takes NV12 frames; the stream it writes is the same 4:2:0 H.264.
    let pix = if encoder.contains("qsv") {
        "nv12"
    } else {
        "yuv420p"
    };
    args.extend(["-pix_fmt", pix].map(OsString::from));
    args
}
/// The type `play/` answers with: a closed map of media types, bytes for anything else (F11-7).
pub(crate) fn media_type(path: &Path) -> &'static str {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase);
    match ext.as_deref() {
        Some("mp4" | "m4v") => "video/mp4",
        Some("m4a") => "audio/mp4",
        Some("mp3") => "audio/mpeg",
        Some("webm") => "video/webm",
        Some("mkv") => "video/x-matroska",
        Some("mov") => "video/quicktime",
        Some("ogg" | "oga" | "opus") => "audio/ogg",
        Some("flac") => "audio/flac",
        Some("wav") => "audio/wav",
        Some("aac") => "audio/aac",
        Some("aif" | "aiff") => "audio/aiff",
        _ => "application/octet-stream",
    }
}
/// Sweeps the playback cache with the app's budget: 2 GiB and a week without use.
pub(crate) fn sweep_playback_cache() {
    let leased = PLAY.lock().paths();
    sweep_playback(
        &preview_dir(),
        &leased,
        2 * 1024 * 1024 * 1024,
        Duration::from_secs(7 * 86400),
        SystemTime::now(),
    );
}
#[tauri::command]
pub async fn inspect_media(
    state: State<'_, AppState>,
    path: PathBuf,
) -> Result<Asset, StudioError> {
    let mut asset = probe_checked(&state.bins, path).await?;
    // Released by revoke_media, after LEASE_IDLE without use, or when the interface reloads.
    let id = PLAY.lock().grant(asset.clone(), Instant::now());
    asset.token = Some(id);
    Ok(asset)
}
#[tauri::command]
pub fn revoke_media(token: Uuid) {
    PLAY.lock().revoke(token);
}
#[tauri::command]
pub async fn gif_preview(
    state: State<'_, AppState>,
    token: Uuid,
    start: f64,
    end: f64,
    speed: f64,
    fps: u32,
    palette: u16,
) -> Result<tauri::ipc::Response, StudioError> {
    static SLOT: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);
    let _permit = SLOT
        .try_acquire()
        .map_err(|_| StudioError::new(StudioCode::Busy))?;
    let a = gif_source(token, state.gamemode.status().active)?;
    if a.video.is_none()
        || !(0.5..=2.).contains(&speed)
        || !(1..=120).contains(&fps)
        || !(4..=256).contains(&palette)
        || start < 0.
        || end <= start
        || end > a.duration + 0.001
    {
        return Err(invalid().into());
    }
    let dir = preview_dir();
    fs::create_dir_all(&dir).map_err(|_| invalid())?;
    let image = dir.join(format!("{}.gif", Uuid::new_v4()));
    let mut args: Vec<OsString> = vec![
        "-ss".into(),
        start.to_string().into(),
        "-t".into(),
        (end - start).min(3. * speed).to_string().into(),
    ];
    args.extend(input(&a.path));
    args.extend(["-filter_complex".into(),format!("[0:V:0]setpts=(PTS-STARTPTS)/{speed},fps={},scale=360:240:force_original_aspect_ratio=decrease,split[a][b];[a]palettegen=max_colors={palette}[p];[b][p]paletteuse[out]",fps.min(24)).into(),"-map".into(),"[out]".into(),"-fs".into(),"8000000".into(),image.clone().into_os_string()]);
    let group = crate::winproc::JobGroup::new().map_err(|_| invalid())?;
    let result = run_ffmpeg_with_progress(
        &group,
        &state.bins.ffmpeg_exe(),
        &args,
        Some(3.),
        ProcessPriority::Idle,
        |_| {},
    )
    .await;
    let bytes = fs::read(&image);
    let _ = fs::remove_file(image);
    let bytes = bytes.map_err(|_| invalid())?;
    if !PLAY.lock().contains(token) {
        return Err(StudioError::new(StudioCode::Changed));
    }
    if result.is_err() || bytes.len() > 8_000_000 || !bytes.starts_with(b"GIF") {
        return Err(invalid().into());
    }
    Ok(tauri::ipc::Response::new(bytes))
}

type WaveTasks = std::collections::HashMap<Uuid, tokio_util::sync::CancellationToken>;
static WAVES: LazyLock<parking_lot::Mutex<WaveTasks>> = LazyLock::new(Default::default);
struct WaveTask(Uuid);
impl Drop for WaveTask {
    fn drop(&mut self) {
        WAVES.lock().remove(&self.0);
    }
}
#[tauri::command]
pub fn cancel_wave(request_id: Uuid) {
    if let Some(cancel) = WAVES.lock().get(&request_id) {
        cancel.cancel()
    }
}

#[tauri::command]
pub async fn wave_preview(
    state: State<'_, AppState>,
    token: Uuid,
    audio_index: Option<usize>,
    request_id: Option<Uuid>,
) -> Result<String, String> {
    use sha2::{Digest, Sha256};
    let asset = PLAY
        .lock()
        .touch(token, Instant::now())
        .cloned()
        .ok_or_else(invalid)?;
    if stamp(&asset.path)? != (asset.size, asset.modified)
        || asset.audio.is_empty()
        || state.gamemode.status().active
    {
        return Err(invalid());
    }
    let audio_index = audio_index.unwrap_or_default();
    if audio_index >= asset.audio.len() {
        return Err(invalid());
    }
    // Decode once, then let the editor scale the same envelope at 1/2/4x.
    let width = 7200;
    let digest = Sha256::digest(format!(
        "{}:{}:{}:{audio_index}:{width}",
        asset.path.display(),
        asset.size,
        asset.modified
    ));
    let name = format!("{}.png", hex::encode(digest));
    let file = crate::library::waveforms_cache_dir().join(&name);
    if !file.is_file() {
        static WAVE: LazyLock<tokio::sync::Semaphore> =
            LazyLock::new(|| tokio::sync::Semaphore::new(1));
        let request = request_id.unwrap_or_else(Uuid::new_v4);
        let cancel = tokio_util::sync::CancellationToken::new();
        {
            let mut tasks = WAVES.lock();
            if tasks.contains_key(&request) {
                return Err(invalid());
            }
            tasks.insert(request, cancel.clone());
        }
        let _cleanup = WaveTask(request);
        let _slot = tokio::select! {
            _=cancel.cancelled()=>return Err(invalid()),
            ready=WAVE.acquire()=>ready.map_err(|_|invalid())?,
        };
        if !PLAY.lock().contains(token) {
            return Err(invalid());
        }
        if file.is_file() {
            return Ok(crate::paths::local_media_url("wave", &name));
        }
        let tmp = file.with_file_name(format!("{token}.png"));
        let mut args = input(&asset.path);
        let rate = (1500000. / asset.duration).clamp(100., 8000.) as u32;
        args.extend(["-filter_complex".into(),format!("[0:a:{audio_index}]aformat=channel_layouts=mono,aresample={rate},showwavespic=s={width}x96:colors=white:scale=sqrt[wave]").into(),"-map".into(),"[wave]".into(),"-frames:v".into(),"1".into(),tmp.as_os_str().to_owned()]);
        let group = crate::winproc::JobGroup::new().map_err(|_| invalid())?;
        let ff = state.bins.ffmpeg_exe();
        let proc = run_ffmpeg_with_progress(
            &group,
            &ff,
            &args,
            Some(asset.duration),
            ProcessPriority::Idle,
            |_| {},
        );
        tokio::pin!(proc);
        let ready = loop {
            tokio::select! {
                done=&mut proc=>break done.is_ok(),
                _=cancel.cancelled()=>{},
                _=tokio::time::sleep(std::time::Duration::from_millis(200))=>{
                    if !state.gamemode.status().active && PLAY.lock().contains(token){continue}
                }
            }
            group.terminate();
            let _ = proc.await;
            break false;
        };
        if !ready
            || cancel.is_cancelled()
            || stamp(&asset.path).ok() != Some((asset.size, asset.modified))
            || fs::rename(&tmp, &file).is_err()
        {
            let _ = fs::remove_file(&tmp);
            return Err(invalid());
        }
    }
    Ok(crate::paths::local_media_url("wave", &name))
}
/// The file of a player's lease and its size, unless it changed since. Counts as a use.
pub(crate) fn leased_file(token: Uuid) -> Option<(PathBuf, u64)> {
    let (path, size, modified) = PLAY
        .lock()
        .touch(token, Instant::now())
        .map(|a| (a.path.clone(), a.size, a.modified))?;
    (stamp(&path).ok()? == (size, modified)).then_some((path, size))
}
pub fn play(req: &Request<Vec<u8>>, token: &str) -> Option<Response<Vec<u8>>> {
    // Each range the player reads renews its lease.
    let (path, n) = leased_file(Uuid::parse_str(token).ok()?)?;
    let header = req.headers().get("range").and_then(|v| v.to_str().ok());
    let Some((start, end)) = header
        .map(|h| crate::mobile::parse_range(h, n))
        .unwrap_or(Some((0, n - 1)))
    else {
        return Response::builder()
            .status(416)
            .header("Content-Range", format!("bytes */{n}"))
            .body(vec![])
            .ok();
    };
    let end = end.min(start + 2 * 1024 * 1024 - 1);
    let len = end - start + 1;
    let mut b = Response::builder()
        .header("Accept-Ranges", "bytes")
        .header("Cache-Control", "no-store")
        .header("X-Content-Type-Options", "nosniff")
        // This origin reaches the app's IPC: a file never plays as a document (F11-7).
        .header("Content-Security-Policy", "default-src 'none'")
        .header("Content-Type", media_type(&path))
        .header("Content-Length", len);
    if header.is_some() || len < n {
        b = b
            .status(206)
            .header("Content-Range", format!("bytes {start}-{end}/{n}"))
    }
    let mut buf = vec![];
    if req.method() != "HEAD" {
        let mut f = fs::File::open(path).ok()?;
        f.seek(SeekFrom::Start(start)).ok()?;
        f.take(len).read_to_end(&mut buf).ok()?;
    }
    b.body(buf).ok()
}
impl Plan {
    pub fn audio(&self) -> bool {
        matches!(
            self.format.as_str(),
            "mp3" | "wav" | "flac" | "opus" | "m4a" | "aiff" | "alac" | "srt"
        )
    }
    pub fn duration(&self) -> f64 {
        self.parts.iter().map(|p| p.end - p.start).sum::<f64>() / self.speed.unwrap_or(1.)
    }
    fn image(&self) -> bool {
        matches!(self.format.as_str(), "gif" | "png")
    }
    fn has_audio(&self) -> bool {
        !self.mute
            && !self.image()
            && self
                .parts
                .iter()
                .all(|p| p.asset.audio.len() > self.audio_index)
    }
    fn uncut(&self) -> bool {
        self.parts.len() == 1
            && self.parts[0].start == 0.
            && (self.parts[0].end - self.parts[0].asset.duration).abs() < 0.001
    }
    fn audio_copy(&self) -> bool {
        if !self.has_audio()
            || !(self.uncut() || self.quick && !self.captions() && self.parts.len() == 1)
            || self.limit.is_some()
            || self.speed.unwrap_or(1.) != 1.
            || self.normalize
            || self.silence
            || self.pitch != 0.
            || self.channel != 0
            || self.fade_in != 0.
            || self.fade_out != 0.
            || self.bitrate.is_some()
        {
            return false;
        }
        let codec = self.parts[0].asset.audio[self.audio_index]
            .split_whitespace()
            .next()
            .unwrap_or("");
        match self.format.as_str() {
            "mkv" => true,
            "mp4" | "m4a" => codec == "aac",
            "webm" | "opus" => codec == "opus",
            "flac" => codec == "flac",
            "mp3" => codec == "mp3",
            "alac" => codec == "alac",
            _ => false,
        }
    }
    fn captions(&self) -> bool {
        self.subtitle.is_some() || !self.subtitles.is_empty()
    }
    /// The video encoder this plan uses, or `None` when it encodes no video.
    pub fn encoder_choice(&self, caps: &crate::bins::FfmpegCapabilities) -> Option<EncoderChoice> {
        if self.audio() || self.image() || self.keep_tracks || self.tags_only || self.video_copy() {
            return None;
        }
        let family = match (self.format.as_str(), self.codec.as_str()) {
            ("webm", _) => "vp9",
            (_, "hevc") => "hevc",
            (_, "av1") => "av1",
            _ => "h264",
        };
        if self.limit.is_some() {
            // Two passes to a size: the CPU recipe, as the Workshop tells the person.
            return Some(size_limited(family, caps));
        }
        Some(video_encoder_for(family, self.prefer_gpu, caps))
    }
    /// The loudness filter for the chosen target (−16 LUFS when none is set).
    fn loudnorm(&self) -> String {
        format!(
            "loudnorm=I={}:TP=-1.5:LRA=11",
            self.loudness.unwrap_or(-16.)
        )
    }
    /// The embedded cover of the first part, when the output can carry it as is.
    fn cover_stream(&self) -> Option<u64> {
        if !matches!(self.format.as_str(), "mp3" | "m4a" | "alac" | "flac") {
            return None;
        }
        self.parts.first()?.asset.streams["streams"]
            .as_array()?
            .iter()
            .find(|s| {
                s["disposition"]["attached_pic"] == 1
                    && matches!(s["codec_name"].as_str(), Some("mjpeg" | "png"))
            })
            .and_then(|s| s["index"].as_u64())
    }
    fn video_copy(&self) -> bool {
        (self.uncut() || self.quick && !self.captions() && self.parts.len() == 1)
            && self.limit.is_none()
            && self.speed.unwrap_or(1.) == 1.
            && self.height.is_none()
            && self.fps.is_none()
            && self.codec.is_empty()
            && (self.format == "mkv"
                || self.format == "mp4"
                    && matches!(self.parts[0].asset.video.as_deref(), Some("h264" | "hevc")))
    }
    fn rate(&self) -> Result<u64, String> {
        let rate = crate::output::rate(
            self.limit.unwrap_or(0),
            self.duration(),
            if self.has_audio() {
                self.bitrate.unwrap_or(160)
            } else {
                0
            },
        );
        if rate < 64000 {
            return Err(budget_error());
        }
        Ok(rate.min(100000000))
    }
    pub fn validate(&self) -> Result<(), String> {
        if self.keep_tracks
            && !(self.uncut()
                && self.format == "mkv"
                && self.video_copy()
                && !self.mute
                && !self.captions()
                && !self.normalize
                && self.pitch == 0.
                && self.fade_in == 0.
                && self.fade_out == 0.
                && self.channel == 0
                && self.bitrate.is_none()
                && self.audio_index == 0)
        {
            return Err(tr!(
                "Manter faixas exige MKV completo e sem filtros.",
                "Keeping tracks requires a full MKV with no filters.",
                "Conservar pistas requiere MKV completo sin filtros."
            ));
        }
        if self.tags_only
            && (self.parts.len() != 1
                || !self.uncut()
                || self.limit.is_some()
                || !matches!(
                    self.format.as_str(),
                    "mp3" | "m4a" | "flac" | "wav" | "opus" | "aiff" | "mp4" | "mkv" | "webm"
                )
                || !self.parts[0]
                    .asset
                    .path
                    .extension()
                    .and_then(|s| s.to_str())
                    .is_some_and(|s| s.eq_ignore_ascii_case(&self.format)))
        {
            return Err(invalid());
        }
        if self.parts.is_empty()
            || self.parts.len() > 64
            || self.name.trim().is_empty()
            || !self.audio()
                && !self.image()
                && !matches!(self.format.as_str(), "mp4" | "mkv" | "webm")
            || !matches!(self.codec.as_str(), "" | "h264" | "hevc" | "av1")
            || self.channel > 2
            || self.palette.is_some_and(|n| !(4..=256).contains(&n))
            || !self.subtitles.is_empty()
                && (self.subtitle.is_some()
                    || !matches!(self.format.as_str(), "mp4" | "mkv")
                    || self
                        .subtitles
                        .keys()
                        .any(|path| !self.parts.iter().any(|p| p.asset.path == *path)))
            || self.subtitle.is_some()
                && (!matches!(self.format.as_str(), "mp4" | "mkv")
                    || self
                        .parts
                        .iter()
                        .any(|p| p.asset.path != self.parts[0].asset.path))
            || self.format == "gif" && self.duration() > crate::output::GIF_MAX_SECONDS
            || self
                .loudness
                .is_some_and(|v| ![-14., -16., -23.].contains(&v))
            || !(0.5..=2.).contains(&self.speed.unwrap_or(1.))
            || self.pitch.abs() > 12.
            || self.silence && !self.audio()
            || self
                .height
                .is_some_and(|h| !(16..=4320).contains(&h) || h % 2 != 0)
            || self.fps.is_some_and(|v| !(1..=120).contains(&v))
            || self.bitrate.is_some_and(|v| !(32..=320).contains(&v))
            || self.audio() && !self.has_audio()
            || [self.fade_in, self.fade_out]
                .iter()
                .any(|n| *n < 0. || *n > self.duration())
            || [
                &self.name,
                &self.artist,
                &self.title,
                &self.album,
                &self.album_artist,
                &self.year,
                &self.genre,
                &self.track,
            ]
            .iter()
            .any(|s| s.len() > 512 || s.chars().any(char::is_control))
            || self.parts.iter().any(|p| {
                p.start < 0.
                    || p.end > p.asset.duration + 0.001
                    || p.end - p.start < 0.01
                    || !self.audio() && p.asset.video.is_none()
            })
            || !self.mute
                && !self.image()
                && !self.has_audio()
                && self.parts.iter().any(|p| !p.asset.audio.is_empty())
        {
            return Err(invalid());
        }
        if self.limit.is_some() {
            if self.audio() || self.image() {
                return Err(invalid());
            }
            self.rate()?;
        }
        Ok(())
    }
    fn args(&self) -> Vec<String> {
        self.args_for_duration(self.duration())
    }
    fn args_for_duration(&self, seconds: f64) -> Vec<String> {
        if self.keep_tracks {
            let mut args = vec![
                "-map",
                "0:V?",
                "-map",
                "0:a?",
                "-map",
                "0:s?",
                "-map",
                "0:t?",
                "-map_chapters",
                "0",
                "-c",
                "copy",
            ]
            .into_iter()
            .map(String::from)
            .collect::<Vec<_>>();
            for (key, val) in [
                ("title", &self.title),
                ("artist", &self.artist),
                ("album_artist", &self.album_artist),
                ("album", &self.album),
                ("date", &self.year),
                ("track", &self.track),
                ("genre", &self.genre),
            ] {
                if !val.is_empty() || self.clear_tags.iter().any(|k| k == key) {
                    args.extend(["-metadata".into(), format!("{key}={val}")]);
                }
            }
            return args;
        }
        let video = !self.audio();
        let audio = self.has_audio() && !self.audio_copy();
        let speed = self.speed.unwrap_or(1.);
        let mut args = Vec::new();
        let mut graph = Vec::new();
        let mut concat = String::new();
        let copy = self.video_copy() && video;
        for (i, p) in self.parts.iter().enumerate() {
            if video && !copy {
                let mut vf = vec![format!("setpts=(PTS-STARTPTS)/{speed}")];
                let h = self
                    .height
                    .unwrap_or(if self.image() {
                        480
                    } else {
                        self.parts[0].asset.height as u32
                    })
                    .max(16)
                    / 2
                    * 2;
                if self.parts.len() > 1 {
                    let a = &self.parts[0].asset;
                    let w = (h as u64 * a.width / a.height.max(1)).clamp(16, 7680) / 2 * 2;
                    vf.push(format!("scale={w}:{h}:force_original_aspect_ratio=decrease,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2,setsar=1"));
                } else if self.height.is_some() || self.format == "gif" {
                    vf.push(format!("scale=-2:{h}"))
                } else {
                    vf.push("pad=ceil(iw/2)*2:ceil(ih/2)*2".into())
                }
                if let Some(f) = self
                    .fps
                    .or(if self.format == "gif" { Some(12) } else { None })
                {
                    vf.push(format!("fps={f}"))
                }
                graph.push(format!("[{i}:V:0]{}[v{i}]", vf.join(",")));
                concat.push_str(&format!("[v{i}]"));
            }
            if audio {
                let mut af = vec!["asetpts=PTS-STARTPTS".into()];
                let pitch = 2f64.powf(self.pitch / 12.);
                if self.pitch != 0. {
                    af.push(format!(
                        "aresample=48000,asetrate={},aresample=48000",
                        (48000. * pitch).round()
                    ))
                }
                if speed != pitch {
                    let ratio = (speed / pitch).sqrt();
                    af.push(format!("atempo={ratio},atempo={ratio}"))
                }
                if self.silence {
                    af.push(crate::workshop::TRIM_SILENCE_FILTER.into())
                }
                if self.parts.len() > 1 {
                    af.push("aformat=sample_rates=48000:channel_layouts=stereo".into())
                }
                graph.push(format!(
                    "[{i}:a:{}]{}[a{i}]",
                    self.audio_index,
                    af.join(",")
                ));
                concat.push_str(&format!("[a{i}]"));
            }
            let _ = p;
        }
        let (mut v, mut a) = ("[v0]", "[a0]");
        if self.parts.len() > 1 {
            v = "[joinedv]";
            a = "[joineda]";
            graph.push(format!(
                "{concat}concat=n={}:v={}:a={}{}{}",
                self.parts.len(),
                video as u8,
                audio as u8,
                if video { v } else { "" },
                if audio { a } else { "" }
            ));
        }
        if self.format == "gif" {
            graph.push(format!(
                "{v}split[one][two];[one]palettegen=max_colors={}[pal];[two][pal]paletteuse[gif]",
                self.palette.unwrap_or(256)
            ));
            v = "[gif]"
        }
        if audio {
            let mut post = vec![];
            if self.normalize {
                post.push(format!("{},aresample=48000", self.loudnorm()))
            }
            if self.fade_in > 0. {
                post.push(format!("afade=t=in:d={}", self.fade_in))
            }
            if self.fade_out > 0. {
                post.push(format!(
                    "afade=t=out:st={}:d={}",
                    (seconds - self.fade_out).max(0.),
                    self.fade_out.min(seconds)
                ))
            }
            if !post.is_empty() {
                graph.push(format!("{a}{}[outa]", post.join(",")));
                a = "[outa]";
            }
        }
        if !graph.is_empty() {
            args.extend(["-filter_complex".into(), graph.join(";")])
        }
        let mut add = |k: &str, val: &str| args.extend([k.to_string(), val.to_string()]);
        if video {
            add("-map", if copy { "0:V:0" } else { v });
            if copy {
                add("-c:v", "copy")
            } else if self.format == "png" {
                add("-frames:v", "1")
            } else if !self.image() {
                let enc = match (self.format.as_str(), self.codec.as_str()) {
                    ("webm", _) => "libvpx-vp9",
                    (_, "hevc") => "libx265",
                    (_, "av1") => "libsvtav1",
                    _ => "libx264",
                };
                add("-c:v", enc);
                add("-pix_fmt", "yuv420p");
                if enc == "libx264" {
                    add("-preset", "veryfast")
                }
                if self.limit.is_none() {
                    add("-crf", "21")
                }
            }
        }
        if audio {
            let enc = match self.format.as_str() {
                "mp3" => "libmp3lame",
                "flac" => "flac",
                "wav" => "pcm_s16le",
                "aiff" => "pcm_s16be",
                "alac" => "alac",
                "webm" | "opus" => "libopus",
                _ => "aac",
            };
            add("-map", a);
            add("-c:a", enc);
            if self.channel > 0 {
                add("-ac", &self.channel.to_string())
            }
            if matches!(enc, "aac" | "libmp3lame" | "libopus") {
                add("-b:a", &format!("{}k", self.bitrate.unwrap_or(160)))
            }
        }
        if self.audio_copy() {
            add("-map", &format!("0:a:{}", self.audio_index));
            add("-c:a", "copy")
        }
        if let Some(index) = self.cover_stream() {
            add("-map", &format!("0:{index}"));
            add("-c:v", "copy");
            add("-disposition:v:0", "attached_pic");
        }
        if self.format == "aiff" {
            add("-write_id3v2", "1")
        }
        if self.format == "mp4" {
            add("-movflags", "+faststart")
        }
        for (k, val) in [
            ("title", &self.title),
            ("artist", &self.artist),
            ("album_artist", &self.album_artist),
            ("album", &self.album),
            ("date", &self.year),
            ("genre", &self.genre),
            ("track", &self.track),
        ] {
            if !val.is_empty() || self.clear_tags.iter().any(|x| x == k) {
                add("-metadata", &format!("{k}={val}"))
            }
        }
        args
    }
}
/// What a plan will make: the kind of conversion and each fact on its own (`describe_plans`).
fn plan_summary(p: &Plan, caps: &crate::bins::FfmpegCapabilities) -> Result<PlanSummary, String> {
    let choice = p.encoder_choice(caps);
    p.validate()?;
    let name = crate::paths::sanitize_windows_component(&p.name)
        .chars()
        .take(138)
        .collect::<String>();
    let note = if p.keep_tracks {
        tr!(
            "Manter faixas e capítulos",
            "Keep tracks and chapters",
            "Conservar pistas y capítulos"
        )
    } else if p.tags_only {
        tr!(
            "Cópia com metadados",
            "Copy with metadata",
            "Copia con metadatos"
        )
    } else if p.format == "srt" {
        tr!(
            "Transcrever com Whisper",
            "Transcribe with Whisper",
            "Transcribir con Whisper"
        )
    } else if p.quick && !p.uncut() && p.video_copy() && !p.audio() {
        tr!(
            "Rápido · pode ajustar ao quadro-chave",
            "Fast · may snap to a keyframe",
            "Rápido · puede ajustar al fotograma clave"
        )
    } else {
        let picture = p.audio() || p.video_copy();
        let sound = !p.has_audio() || p.audio_copy();
        match (picture, sound) {
            (true, true) => tr!("Sem recodificar", "No re-encoding", "Sin recodificar"),
            (true, false) => tr!("Converter áudio", "Convert audio", "Convertir audio"),
            (false, true) => tr!("Converter imagem", "Convert picture", "Convertir imagen"),
            _ => tr!(
                "Converter imagem e som",
                "Convert picture and sound",
                "Convertir imagen y sonido"
            ),
        }
    };
    let seconds = p.duration();
    let estimate_bytes = p
        .bitrate
        .filter(|_| {
            p.limit.is_none()
                && !p.audio_copy()
                && !p.silence
                && matches!(p.format.as_str(), "mp3" | "opus" | "m4a")
        })
        .map(|kbps| (seconds * f64::from(kbps) * 125.) as u64);
    Ok(PlanSummary {
        name: format!("{name}.{}", p.format),
        note,
        seconds,
        limit: p.limit,
        kbps: p.limit.and_then(|_| p.rate().ok()).map(|rate| rate / 1000),
        codec: (!p.codec.is_empty()).then(|| p.codec.clone()),
        height: p.height,
        fps: p.fps,
        estimate_bytes,
        encoder: choice.map(|c| c.encoder.to_string()),
        cpu_reason: choice.and_then(|c| c.cpu_reason),
    })
}
#[tauri::command]
pub async fn queue_media(
    state: State<'_, AppState>,
    mut plans: Vec<Plan>,
    delivery: Option<crate::mobile::Delivery>,
    root: PathBuf,
    at: Option<i64>,
) -> Result<Vec<Uuid>, StudioError> {
    if plans.is_empty()
        || plans.len() > 256
        || !root.is_absolute()
        || (root.exists() && !root.is_dir())
    {
        return Err(invalid().into());
    }
    let mut seen = std::collections::HashMap::new();
    for p in &mut plans {
        if let Some(folder) = &p.destination {
            if !folder.is_absolute()
                || !folder.is_dir()
                || delivery.as_ref().is_some_and(|v| v.temporary || v.remote)
            {
                return Err(invalid().into());
            }
        }
        for part in &mut p.parts {
            let path = part.asset.path.clone();
            if !seen.contains_key(&path) {
                let fresh = probe_checked(&state.bins, path.clone())
                    .await
                    .map_err(|e| e.at(&path))?;
                seen.insert(path.clone(), fresh);
            }
            let a = &seen[&path];
            same_source(part, a)?;
            part.asset = a.clone();
            part.asset.streams = Value::Null;
        }
        p.validate()?;
    }
    state.mobile.validate(&delivery)?;
    Ok(state.queue.add_local(plans, root, delivery, at)?)
}
#[tauri::command]
pub fn schedule_job(state: State<'_, AppState>, id: Uuid, at: Option<i64>) {
    state.queue.schedule(id, at)
}
#[tauri::command]
pub async fn relink_media(
    state: State<'_, AppState>,
    id: Uuid,
    path: PathBuf,
) -> Result<(), String> {
    let mut entry = state.library.get_by_id(id).ok_or_else(invalid)?;
    if entry.file_exists
        || !fs::symlink_metadata(&path).is_ok_and(|m| m.is_file())
        || entry.details.sample_hash.is_some()
            && !crate::library::matches_hash(&path, entry.details.sample_hash.as_deref())
    {
        return Err(invalid());
    }
    if entry.details.sample_hash.is_none() {
        let a = probe(&state.bins, path.clone()).await?;
        if entry
            .details
            .duration_s
            .is_some_and(|s| (s - a.duration).abs() > 0.5)
        {
            return Err(invalid());
        }
    }
    // Relinking does not promote a partial fingerprint to permission to delete.
    if entry.details.file_size_bytes != 0 && stamp(&path)?.0 != entry.details.file_size_bytes {
        return Err(invalid());
    }
    entry.primary_path = path;
    entry.file_exists = true;
    if let Some(dir) = entry.primary_path.parent().map(Path::to_owned) {
        crate::library::relocate_sidecars(&mut entry, &dir);
    }
    entry.waveform_url = None;
    entry.spectrogram_url = None;
    state.library.insert_or_update(&entry)?;
    crate::library::clear_previews(id);
    state.queue.relink(id, entry.primary_path);
    Ok(())
}
pub fn publish(staged: &Path, root: &Path, name: &str, ext: &str) -> Result<PathBuf, String> {
    publish_inner(staged, root, name, ext, None)
}
fn same_output(a: &Path, b: &Path) -> bool {
    if ![a, b]
        .iter()
        .all(|p| fs::symlink_metadata(p).is_ok_and(|m| m.is_file()))
    {
        return false;
    }
    same_file(a, b)
        || crate::library::sample_hash(a).is_some_and(|h| crate::library::matches_hash(b, Some(&h)))
}
pub(crate) fn same_file(a: &Path, b: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        return matches!((fs::metadata(a),fs::metadata(b)),(Ok(x),Ok(y)) if x.dev()==y.dev()&&x.ino()==y.ino());
    }
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Storage::FileSystem::{
            GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
        };
        fn id(p: &Path) -> Option<(u32, u32, u32)> {
            let f = fs::File::open(p).ok()?;
            // The handle lives through this call and the OS fills the structure on success.
            unsafe {
                let mut info: BY_HANDLE_FILE_INFORMATION = std::mem::zeroed();
                (GetFileInformationByHandle(f.as_raw_handle(), &mut info) != 0).then_some((
                    info.dwVolumeSerialNumber,
                    info.nFileIndexHigh,
                    info.nFileIndexLow,
                ))
            }
        }
        id(a).is_some_and(|n| Some(n) == id(b))
    }
}
pub fn release_stage(job: &crate::job::Job) {
    let Some(plan) = &job.local else { return };
    let dir = crate::job::stage_dir(job.id, &job.spec.output_root);
    let ext = if plan.format == "alac" {
        "m4a"
    } else {
        &plan.format
    };
    let file = dir.join(format!("result.{ext}"));
    if job
        .outputs
        .first()
        .is_some_and(|dest| same_output(dest, &file))
    {
        let _ = fs::remove_file(file);
        let _ = fs::remove_file(dir.join("published"));
        // The profile mark goes last, and only from a stage that holds nothing else: a folder
        // with leftovers stays this profile's.
        let mark = dir.join(crate::paths::OWNER_FILE);
        let only_mark = fs::read_dir(&dir).is_ok_and(|entries| {
            entries
                .flatten()
                .all(|e| e.file_name() == crate::paths::OWNER_FILE)
        });
        if only_mark {
            let _ = fs::remove_file(mark);
        }
        let _ = fs::remove_dir(dir);
    }
}
fn publish_inner(
    staged: &Path,
    root: &Path,
    name: &str,
    ext: &str,
    work: Option<&Path>,
) -> Result<PathBuf, String> {
    let stem = crate::paths::sanitize_windows_component(name);
    let stem = stem.chars().take(138).collect::<String>();
    let stem = crate::paths::clip_name(&stem, crate::paths::NAME_TEXT_MAX).trim_end();
    for i in 0..10000 {
        let base = if i == 0 {
            stem.to_owned()
        } else {
            format!("{stem} ({i})")
        };
        let dest = root.join(if ext.is_empty() {
            base
        } else {
            format!("{base}.{ext}")
        });
        if let Some(dir) = work {
            use std::io::Write;
            let mut marker = fs::File::create(dir.join("published")).map_err(|e| e.to_string())?;
            marker
                .write_all(
                    dest.file_name()
                        .ok_or_else(invalid)?
                        .to_string_lossy()
                        .as_bytes(),
                )
                .and_then(|_| marker.sync_all())
                .map_err(|e| e.to_string())?;
        }
        match crate::paths::publish_exclusive(staged, &dest) {
            Ok(()) => return Ok(dest),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.to_string()),
        }
    }
    Err(invalid())
}
/// The GPU form of a CPU recipe: the hardware encoder with its quality flags, without the
/// x264-only `-preset` and `-crf`. The CPU recipe stays as it is for the fallback.
fn gpu_recipe(cpu: &[OsString], encoder: &str) -> Vec<OsString> {
    let mut hw = Vec::with_capacity(cpu.len() + 8);
    let mut iter = cpu.iter();
    while let Some(key) = iter.next() {
        if key == "-preset" || key == "-crf" {
            iter.next();
            continue;
        }
        hw.push(key.clone());
        if key == "-c:v" {
            iter.next();
            hw.push(encoder.into());
            crate::workshop::append_quality_flags(
                &mut hw,
                encoder,
                crate::spec::ReencodeQuality::High,
            );
        }
    }
    hw
}
/// Runs one video recipe.
#[allow(clippy::too_many_arguments)]
async fn encode_video(
    handle: &ActiveJobHandle,
    ffmpeg: &Path,
    recipe: &[OsString],
    hardware: bool,
    seconds: f64,
    prio: ProcessPriority,
    paths: &[&Path],
    progress: impl FnMut(f64),
) -> Result<(), StudioFailure> {
    let result = run_ffmpeg_with_progress(
        &handle.job_group,
        ffmpeg,
        recipe,
        Some(seconds),
        prio,
        progress,
    )
    .await;
    match result {
        Ok(_) => Ok(()),
        Err(e) => Err(encode_failure(&e, hardware, paths)),
    }
}
/// The failure of a video encode. No silent CPU retry: where a GPU is present the CPU must not
/// take the video, and the person keeps the choice (update the driver, or turn the GPU off).
pub(crate) fn encode_failure(stderr: &str, hardware: bool, paths: &[&Path]) -> StudioFailure {
    if hardware {
        gpu_failure(stderr, paths)
    } else {
        ffmpeg_failure(stderr, paths)
    }
}
/// A GPU recipe failed. A cause FFmpeg names (disk, folder, source, filter, memory) keeps its
/// code and action; only the encoder itself, or an unexplained failure, is the GPU's.
pub(crate) fn gpu_failure(stderr: &str, paths: &[&Path]) -> StudioFailure {
    let mut f = ffmpeg_failure(stderr, paths);
    if !matches!(
        f.error.code.as_str(),
        "encoder_unavailable" | "ffmpeg_failed"
    ) {
        return f;
    }
    f.error.code = "gpu_encoder_failed".into();
    f.error.message_pt = tr!(
        "O encoder de vídeo da GPU falhou neste arquivo.",
        "The GPU video encoder failed on this file.",
        "El codificador de video de la GPU falló con este archivo."
    );
    f.error.hint_pt = Some(tr!(
        "Atualize o driver de vídeo ou desligue “Usar GPU” para converter na CPU.",
        "Update the graphics driver, or turn off “Use GPU” to convert on the CPU.",
        "Actualiza el controlador de video o desactiva “Usar GPU” para convertir en la CPU."
    ));
    f.error.action = crate::errors::ErrorAction::ChangeFormat;
    f.error.transient = false;
    f
}
/// A remote montage downloads once into private scratch space. Only the assembly is delivered.
pub async fn assemble<F: FnMut(f64)>(
    source: &Path,
    root: &Path,
    spec: &crate::spec::DownloadSpec,
    bins: &BinManager,
    handle: &ActiveJobHandle,
    priority: ProcessPriority,
    progress: F,
) -> Result<PathBuf, String> {
    assemble_job(source, root, spec, bins, handle, priority, progress)
        .await
        .map_err(|f| f.error.message_pt)
}

/// The plan of a download's montage: the output format and the cuts of the probed source.
fn montage_plan(spec: &crate::spec::DownloadSpec, asset: &Asset) -> Result<Plan, StudioFailure> {
    let edits = spec.edits.as_ref().ok_or_else(invalid)?;
    let audio = spec.mode == crate::classify::MediaMode::Audio;
    use crate::spec::{AudioFormat, VideoProfile};
    let ext = if audio {
        match spec.audio_format {
            AudioFormat::Original => return Err(invalid().into()),
            // Effects and PCM settings run in the existing Workshop pipeline.
            _ if spec.workshop.has_any_step(spec.mode, spec.audio_format) => "flac",
            AudioFormat::Mp3 => "mp3",
            AudioFormat::M4a => "m4a",
            AudioFormat::Opus => "opus",
            _ => "flac",
        }
    } else {
        match spec.video_profile {
            VideoProfile::Compatible => "mp4",
            VideoProfile::MaxQuality => "mkv",
            _ => return Err(invalid().into()),
        }
    };
    let plan = Plan {
        format: ext.into(),
        name: edits.name.clone(),
        parts: edits
            .join_cuts
            .iter()
            .map(|&[start, end]| Segment {
                asset: asset.clone(),
                start,
                end: end.min(asset.duration),
            })
            .collect(),
        bitrate: (ext == "mp3").then_some(320),
        // Same encoder policy as the Workshop: the GPU stays on unless the recipe or
        // "Try on the CPU" turns it off.
        prefer_gpu: spec.workshop.prefers_gpu(),
        ..Default::default()
    };
    if edits
        .join_cuts
        .iter()
        .any(|range| range[1] > asset.duration + 0.25)
    {
        return Err(invalid().into());
    }
    plan.validate()?;
    Ok(plan)
}

/// `assemble` with the classified failure and the FFmpeg log tail.
pub async fn assemble_job<F: FnMut(f64)>(
    source: &Path,
    root: &Path,
    spec: &crate::spec::DownloadSpec,
    bins: &BinManager,
    handle: &ActiveJobHandle,
    priority: ProcessPriority,
    progress: F,
) -> Result<PathBuf, StudioFailure> {
    let edits = spec.edits.as_ref().ok_or_else(invalid)?;
    if !(2..=32).contains(&edits.join_cuts.len()) || edits.name.trim().is_empty() {
        return Err(invalid().into());
    }
    let asset = probe(bins, source.to_owned()).await?;
    let plan = montage_plan(spec, &asset)?;
    let ext = plan.format.as_str();
    let audio = spec.mode == crate::classify::MediaMode::Audio;
    fs::create_dir_all(root).map_err(|_| invalid())?;
    let name = crate::paths::sanitize_windows_component(&edits.name)
        .chars()
        .take(110)
        .collect::<String>();
    let name = crate::paths::clip_name(&name, crate::paths::NAME_TEXT_MAX).trim_end();
    let path = root.join(format!("{name}.{ext}"));
    let mut args: Vec<OsString> = vec![];
    for cut in &plan.parts {
        args.extend([
            "-ss".into(),
            cut.start.to_string().into(),
            "-t".into(),
            (cut.end - cut.start).to_string().into(),
        ]);
        args.extend(input(source));
    }
    args.extend(plan.args().into_iter().map(OsString::from));
    let choice = plan.encoder_choice(&bins.capabilities().await);
    let hardware = choice.is_some_and(|c| c.hardware);
    if let Some(c) = choice.filter(|c| c.hardware) {
        args = gpu_recipe(&args, c.encoder);
    }
    args.push(path.clone().into_os_string());
    encode_video(
        handle,
        &bins.ffmpeg_exe(),
        &args,
        hardware,
        plan.duration(),
        priority,
        &[source, &path, root],
        progress,
    )
    .await?;
    let output = probe(bins, path.clone()).await?;
    if (output.duration - plan.duration()).abs() > 0.4 + plan.parts.len() as f64 * 0.055
        || audio && output.audio.is_empty()
        || !audio && output.video.is_none()
    {
        return Err(invalid().into());
    }
    Ok(path)
}

pub async fn render<F: FnMut(f64)>(
    plan: &Plan,
    bins: &BinManager,
    handle: &ActiveJobHandle,
    prio: ProcessPriority,
    id: Uuid,
    root: &Path,
    progress: F,
) -> Result<PathBuf, String> {
    render_job(plan, bins, handle, prio, id, root, progress)
        .await
        .map_err(|f| f.error.message_pt)
}

/// `render` with the classified failure and the FFmpeg log tail.
pub async fn render_job<F: FnMut(f64)>(
    plan: &Plan,
    bins: &BinManager,
    handle: &ActiveJobHandle,
    prio: ProcessPriority,
    id: Uuid,
    root: &Path,
    mut progress: F,
) -> Result<PathBuf, StudioFailure> {
    plan.validate()?;
    for part in &plan.parts {
        if stamp(&part.asset.path)? != (part.asset.size, part.asset.modified) {
            return fail(invalid());
        }
    }
    // The job row keeps no stream list: read it again to carry the embedded cover.
    let mut probed = None;
    if !plan.tags_only && matches!(plan.format.as_str(), "mp3" | "m4a" | "alac" | "flac") {
        if let Some(first) = plan.parts.first().filter(|p| p.asset.streams.is_null()) {
            // A failed read only loses the cover; the conversion itself still runs.
            if let Ok(asset) = probe(bins, first.asset.path.clone()).await {
                let mut copy = plan.clone();
                if let Some(part) = copy.parts.first_mut() {
                    part.asset.streams = asset.streams;
                }
                probed = Some(copy);
            }
        }
    }
    let plan = probed.as_ref().unwrap_or(plan);
    let work = crate::job::stage_dir(id, root);
    fs::create_dir_all(&work).map_err(|e| e.to_string())?;
    let ext = if plan.format == "alac" {
        "m4a"
    } else {
        &plan.format
    };
    let file = work.join(format!("result.{ext}"));
    // A hard link is a durable witness if the process stopped after publishing but before SQLite committed.
    if let Ok(path) = fs::read_to_string(work.join("published")) {
        let dest = root.join(&path);
        if dest.parent() == Some(root) && same_output(&dest, &file) {
            return Ok(dest);
        }
    }
    let _ = fs::remove_file(work.join("published"));
    if file.exists() {
        fs::remove_file(&file).map_err(|e| e.to_string())?;
    }
    // Paths FFmpeg may print: the log keeps none of them.
    let paths: Vec<&Path> = plan
        .parts
        .iter()
        .map(|p| p.asset.path.as_path())
        .chain([file.as_path(), work.as_path(), root])
        .collect();
    let failed = |e: String| ffmpeg_failure(&e, &paths);
    let result: Result<PathBuf, StudioFailure> = async {
        if plan.tags_only {
            let edits = Edits {
                artist: plan.artist.clone(),
                title: plan.title.clone(),
                album: plan.album.clone(),
                album_artist: plan.album_artist.clone(),
                year: plan.year.clone(),
                genre: plan.genre.clone(),
                track: plan.track.clone(),
                cover: plan.cover.clone(),
                crop: plan.crop,
                clear_tags: plan.clear_tags.clone(),
                ..Default::default()
            };
            write_tags(&edits, &plan.parts[0].asset.path, &file, bins, handle, prio).await?;
            progress(0.95);
            return Ok(publish_inner(&file, root, &plan.name, ext, Some(&work))?);
        }
        let mut args = Vec::new();
        for p in &plan.parts {
            args.extend([
                "-ss".into(),
                p.start.to_string().into(),
                "-t".into(),
                (p.end - p.start).to_string().into(),
            ]);
            args.extend(input(&p.asset.path));
        }
        if plan.format == "srt" {
            if !bins.status().capabilities.has_whisper {
                return fail(tr!(
                    "A transcrição não está disponível: o FFmpeg deste computador não tem o Whisper.",
                    "Transcription isn't available: this computer's FFmpeg doesn't have Whisper.",
                    "La transcripción no está disponible: el FFmpeg de este equipo no tiene Whisper."
                ));
            }
            let model =
                crate::workshop::ensure_whisper_model("base", |_, p| progress(p * 0.2)).await?;
            if handle.canceled_flag.load(Ordering::SeqCst)
                || handle.paused_flag.load(Ordering::SeqCst)
            {
                return fail(invalid());
            }
            let mut audio = plan.clone();
            audio.format = "wav".into();
            audio.channel = 1;
            let mut graph = audio.args();
            // Whisper is the last node on the edited audio graph. No uncompressed intermediate.
            let index = graph
                .iter()
                .position(|v| v == "-filter_complex")
                .ok_or_else(invalid)?
                + 1;
            let map = graph
                .iter()
                .rposition(|v| v == "-map")
                .ok_or_else(invalid)?
                + 1;
            if !graph[map].starts_with('[') {
                return fail(invalid());
            }
            let speech = crate::workshop::SpeechFiles::new(&model, "auto")?;
            let filter = format!(";{}{}[captioned]", graph[map], speech.filter);
            graph[index].push_str(&filter);
            graph[map] = "[captioned]".into();
            args.extend(graph.into_iter().map(OsString::from));
            args.extend(["-f", "null", "-"].map(OsString::from));
            crate::workshop::run_ffmpeg_at(
                Some(&speech.root),
                &handle.job_group,
                &bins.ffmpeg_exe(),
                &args,
                Some(plan.duration()),
                prio,
                |p| progress(0.2 + 0.79 * p),
            )
            .await
            .map_err(|e| {
                let mut f = failed(e);
                if f.error.code == "ffmpeg_failed" {
                    f.error.message_pt = tr!(
                        "Falha ao transcrever com Whisper.",
                        "Whisper transcription failed.",
                        "Error al transcribir con Whisper."
                    );
                }
                f
            })?;
            speech.save(&file)?;
            if !fs::metadata(&file).is_ok_and(|m| m.len() > 0) {
                return fail(tr!(
                    "Nenhuma fala detectada.",
                    "No speech detected.",
                    "No se detectó voz."
                ));
            }
            if handle.canceled_flag.load(Ordering::SeqCst)
                || handle.paused_flag.load(Ordering::SeqCst)
            {
                return fail(invalid());
            }
            return Ok(publish_inner(&file, root, &plan.name, "srt", Some(&work))?);
        }
        let inputs = args.clone();
        let mut graph = plan.args();
        if (plan.normalize || plan.silence && plan.fade_out > 0.) && plan.has_audio() {
            // Measure the actual edited soundtrack, including the selected streams, speed and cuts.
            let mut audio = plan.clone();
            audio.format = "wav".into();
            audio.fade_in = 0.;
            audio.fade_out = 0.;
            let mut scan = inputs.clone();
            let filter = plan.loudnorm();
            let filter = filter.as_str();
            scan.extend(audio.args().into_iter().map(|s| {
                OsString::from(s.replace(filter, &format!("{filter}:print_format=json")))
            }));
            scan.extend(["-f", "null", "-"].map(OsString::from));
            let (out, seconds) = crate::workshop::run_measured(
                None,
                &handle.job_group,
                &bins.ffmpeg_exe(),
                &scan,
                Some(plan.duration()),
                prio,
                |p| progress(p * 0.15),
            )
            .await
            .map_err(failed)?;
            if plan.silence && plan.fade_out > 0. {
                if seconds <= 0. {
                    return fail(invalid());
                }
                graph = plan.args_for_duration(seconds);
            }
            if plan.normalize {
                let (start, end) = (
                    out.rfind('{').ok_or_else(invalid)?,
                    out.rfind('}').ok_or_else(invalid)?,
                );
                let data: Value = serde_json::from_str(out.get(start..=end).ok_or_else(invalid)?)
                    .map_err(|_| invalid())?;
                let mut measured = filter.to_string();
                for (key, field) in [
                    ("measured_I", "input_i"),
                    ("measured_TP", "input_tp"),
                    ("measured_LRA", "input_lra"),
                    ("measured_thresh", "input_thresh"),
                    ("offset", "target_offset"),
                ] {
                    let n = data[field]
                        .as_str()
                        .and_then(|v| v.parse::<f64>().ok())
                        .filter(|n| n.is_finite())
                        .ok_or_else(invalid)?;
                    measured.push_str(&format!(":{key}={n}"))
                }
                measured.push_str(":linear=true");
                for arg in &mut graph {
                    *arg = arg.replace(filter, &measured)
                }
            }
        }
        if plan.captions() {
            let mapped = map_captions(plan, |sub| {
                if stamp(sub)?.0 > 10_000_000
                    || !sub
                        .extension()
                        .is_some_and(|e| e.eq_ignore_ascii_case("srt"))
                {
                    return Err(invalid());
                }
                let mut content = String::new();
                fs::File::open(sub)
                    .map_err(|_| invalid())?
                    .take(10_000_001)
                    .read_to_string(&mut content)
                    .map_err(|_| invalid())?;
                if content.len() > 10_000_000 {
                    return Err(invalid());
                }
                Ok(content)
            })?;
            let dest = work.join("captions.srt");
            fs::write(&dest, mapped).map_err(|_| invalid())?;
            args.extend(["-protocol_whitelist", "file", "-f", "srt", "-i"].map(OsString::from));
            args.push(dest.into());
        }
        args.extend(graph.into_iter().map(OsString::from));
        if plan.captions() {
            args.extend(
                [
                    "-map",
                    &format!("{}:s:0", plan.parts.len()),
                    "-c:s",
                    if ext == "mp4" { "mov_text" } else { "srt" },
                ]
                .map(OsString::from),
            )
        }
        // One encoder policy: the hardware encoder that passed the startup test, or the CPU
        // recipe only for the reason the plan reports (`describe_plans`).
        let choice = plan.encoder_choice(&bins.capabilities().await);
        let hardware = choice.is_some_and(|c| c.hardware);
        let accelerated = choice.filter(|c| c.hardware).map(|c| {
            let mut hw = gpu_recipe(&args, c.encoder);
            hw.push(file.clone().into_os_string());
            hw
        });
        let mut rate = if plan.limit.is_some() {
            plan.rate()?
        } else {
            0
        };
        let rounds = if plan.limit.is_some() { 2 } else { 1 };
        for round in 0..rounds {
            if handle.canceled_flag.load(Ordering::SeqCst)
                || handle.paused_flag.load(Ordering::SeqCst)
            {
                return fail(invalid());
            }
            let mut run = args.clone();
            if plan.limit.is_some() {
                run.extend(["-b:v".into(), rate.to_string().into()])
            }
            let two_pass = plan.limit.is_some()
                && plan.format != "webm"
                && matches!(plan.codec.as_str(), "" | "h264");
            let base = if plan.normalize { 0.15 } else { 0. };
            let scale = (1. - base) / rounds as f64;
            if two_pass {
                let mut first = inputs.clone();
                let mut silent = plan.clone();
                silent.mute = true;
                first.extend(silent.args().into_iter().map(OsString::from));
                first.extend(["-b:v".into(), rate.to_string().into()]);
                let log = work.join("pass").into_os_string();
                first.extend([
                    "-pass".into(),
                    "1".into(),
                    "-passlogfile".into(),
                    log.clone(),
                    "-f".into(),
                    "null".into(),
                    "-".into(),
                ]);
                run_ffmpeg_with_progress(
                    &handle.job_group,
                    &bins.ffmpeg_exe(),
                    &first,
                    Some(plan.duration()),
                    prio,
                    |p| progress(base + scale * (round as f64 + 0.4 * p)),
                )
                .await
                .map_err(failed)?;
                if handle.canceled_flag.load(Ordering::SeqCst)
                    || handle.paused_flag.load(Ordering::SeqCst)
                {
                    return fail(invalid());
                }
                run.extend(["-pass".into(), "2".into(), "-passlogfile".into(), log]);
            }
            run.push(file.clone().into_os_string());
            let recipe = accelerated.as_deref().unwrap_or(&run);
            encode_video(
                handle,
                &bins.ffmpeg_exe(),
                recipe,
                hardware,
                plan.duration(),
                prio,
                &paths,
                |p| {
                    let step = round as f64 + if two_pass { 0.4 + p * 0.6 } else { p };
                    progress((base + scale * step).min(0.99))
                },
            )
            .await?;
            if plan.cover.is_some() {
                apply_tags(
                    &Edits {
                        cover: plan.cover.clone(),
                        crop: plan.crop,
                        ..Default::default()
                    },
                    &file,
                    bins,
                    handle,
                    prio,
                )
                .await?;
            }
            let bytes = fs::metadata(&file).map_err(|_| invalid())?.len();
            if bytes == 0 {
                return fail(invalid());
            }
            if let Some(limit) = plan.limit.filter(|n| bytes > *n) {
                let audio_kbps = if plan.has_audio() {
                    plan.bitrate.unwrap_or(160)
                } else {
                    0
                };
                rate = crate::output::retry_rate(rate, bytes, limit, plan.duration(), audio_kbps);
                if round > 0 || rate < 32000 {
                    return fail(format!("{} · {} B / {} B", budget_error(), bytes, limit));
                }
                continue;
            }
            if !plan.image() {
                let check = probe(bins, file.clone()).await?;
                verify_tags(
                    &check.streams,
                    &plan.format,
                    [
                        ("title", &plan.title),
                        ("artist", &plan.artist),
                        ("album_artist", &plan.album_artist),
                        ("album", &plan.album),
                        ("date", &plan.year),
                        ("track", &plan.track),
                        ("genre", &plan.genre),
                    ],
                    &plan.clear_tags,
                )?;
                if !plan.audio() && check.video.is_none()
                    || plan.has_audio() && check.audio.is_empty()
                {
                    return fail(invalid());
                }
            }
            if handle.canceled_flag.load(Ordering::SeqCst)
                || handle.paused_flag.load(Ordering::SeqCst)
            {
                return fail(invalid());
            }
            return Ok(publish_inner(&file, root, &plan.name, ext, Some(&work))?);
        }
        fail(budget_error())
    }
    .await;
    for name in ["captions.srt", "pass-0.log", "pass-0.log.mbtree"] {
        let _ = fs::remove_file(work.join(name));
    }
    if result.is_err() {
        let _ = fs::remove_file(file);
        let _ = fs::remove_file(work.join("published"));
        let _ = fs::remove_dir(work);
    }
    result
}
/// A player's lease on `path`, as `inspect_media` gives after examining the file.
#[cfg(all(test, target_os = "linux"))]
pub(crate) fn lease(path: &Path) -> Uuid {
    let (size, modified) = stamp(path).unwrap();
    let asset = Asset {
        path: path.to_owned(),
        size,
        modified,
        duration: 1.,
        video: None,
        audio: Vec::new(),
        width: 0,
        height: 0,
        streams: Value::Null,
        token: None,
    };
    PLAY.lock().grant(asset, Instant::now())
}

/// The real engines this checkout fetched, for the tests that run them: in `vendor/bin` on
/// Windows and in the system's own folder inside it on Linux and macOS. `None` without them.
#[cfg(test)]
pub(crate) fn vendor_bins() -> Option<std::sync::Arc<BinManager>> {
    let vendor = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("vendor")
        .join("bin");
    let root = match std::env::consts::OS {
        "linux" => vendor.join(format!("{}-unknown-linux-gnu", std::env::consts::ARCH)),
        "macos" => vendor.join(format!("{}-apple-darwin", std::env::consts::ARCH)),
        _ => vendor,
    };
    let bins = BinManager::with_root(root);
    let there = bins.ffmpeg_exe().is_file() && bins.ffprobe_exe().is_file();
    if !there {
        eprintln!("sem os motores em vendor/bin: o teste pula");
    }
    there.then_some(bins)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn collision_preserves_original() {
        let dir = std::env::temp_dir().join(Uuid::new_v4().to_string());
        fs::create_dir(&dir).unwrap();
        let src = dir.join("s.mp3");
        fs::write(&src, b"original").unwrap();
        let dest = publish(&src, &dir, "s", "mp3").unwrap();
        assert_ne!(dest, src);
        assert_eq!(fs::read(dest).unwrap(), b"original");
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn subtitles_follow_reordered_and_repeated_cuts() {
        let asset = Asset {
            path: "demo.mp4".into(),
            size: 1,
            modified: 0,
            duration: 10.,
            video: Some("h264".into()),
            audio: vec![],
            width: 100,
            height: 100,
            token: None,
            streams: Value::Null,
        };
        let parts = [5., 1., 5.]
            .into_iter()
            .map(|start| Segment {
                start,
                end: start + 2.,
                asset: asset.clone(),
            })
            .collect();
        let p = Plan {
            parts,
            speed: Some(2.),
            format: "mp4".into(),
            subtitle: Some("demo.srt".into()),
            ..Default::default()
        };
        let s=remap_subtitles("\u{feff}1\r\n00:00:00,001 --> 00:00:01,800\r\nA\r\n\r\n2\r\n00:00:06,000 --> 00:00:09,400\r\nB\nC",&p).unwrap();
        assert!(s.contains("00:00:00,500 --> 00:00:01,000\nB\nC"));
        assert!(s.contains("00:00:01,000 --> 00:00:01,400\nA"));
        assert!(s.contains("00:00:02,500 --> 00:00:03,000\nB\nC"));
        let mut mixed = p.clone();
        mixed.subtitle = None;
        mixed.parts[0].asset.path = "a.mp4".into();
        mixed.parts[1].asset.path = "silent.mp4".into();
        mixed.parts[2].asset.path = "b.mp4".into();
        mixed.subtitles.insert("a.mp4".into(), "a.srt".into());
        mixed.subtitles.insert("b.mp4".into(), "b.srt".into());
        let result = map_captions(&mixed, |p| {
            Ok(format!("1\n00:00:05,000 --> 00:00:06,000\n{}", p.display()))
        })
        .unwrap();
        assert!(result.contains("00:00:00,000 --> 00:00:00,500\na.srt"));
        assert!(result.contains("00:00:02,000 --> 00:00:02,500\nb.srt"));
        assert!(remap_subtitles("bad", &p).is_err());
        assert!(remap_subtitles("00:00:08,100 --> 00:00:09,000\nremoved", &p).is_err());
    }
    #[test]
    fn stream_metadata_is_checked_when_container_is_empty() {
        let tags = serde_json::json!({"streams":[{"codec_type":"audio","tags":{"TITLE":"Áudio Ω","artist":"Teste"}}],"format":{}});
        let mut edits = Edits {
            title: "Áudio Ω".into(),
            artist: "Teste".into(),
            ..Default::default()
        };
        assert!(verify_tags(&tags, "opus", edits.tags(), &[]).is_ok());
        edits.artist = "Outro".into();
        assert!(verify_tags(&tags, "opus", edits.tags(), &[]).is_err());
    }
    #[test]
    fn rejects_invalid_requests() {
        assert!(Plan::default().validate().is_err());
        assert!(serde_json::from_str::<Plan>(r#"{"args":"-i"}"#).is_err());
    }

    fn av(duration: f64) -> Asset {
        Asset {
            path: "clip.mp4".into(),
            size: 1,
            modified: 0,
            duration,
            video: Some("h264".into()),
            audio: vec!["aac und".into()],
            width: 1920,
            height: 1080,
            token: None,
            streams: Value::Null,
        }
    }
    fn plan(format: &str, asset: Asset) -> Plan {
        Plan {
            name: "Clipe".into(),
            format: format.into(),
            parts: vec![Segment {
                start: 0.,
                end: asset.duration,
                asset,
            }],
            ..Default::default()
        }
    }
    fn has_run(args: &[String], run: &[&str]) -> bool {
        args.windows(run.len()).any(|w| w == run)
    }

    #[test]
    fn the_download_montage_follows_the_gpu_switch_of_the_spec() {
        let nv = crate::bins::FfmpegCapabilities {
            hw_encoders: vec!["h264_nvenc".into()],
            gpu_checked: true,
            ..Default::default()
        };
        let mut spec = crate::spec::DownloadSpec {
            mode: crate::classify::MediaMode::Video,
            video_profile: crate::spec::VideoProfile::Compatible,
            edits: Some(Edits {
                join_cuts: vec![[0., 4.], [6., 10.]],
                name: "Juntos".into(),
                ..Default::default()
            }),
            ..Default::default()
        };
        // No recipe: the montage keeps the GPU on.
        let c = montage_plan(&spec, &av(12.))
            .unwrap()
            .encoder_choice(&nv)
            .unwrap();
        assert_eq!((c.encoder, c.cpu_reason), ("h264_nvenc", None));
        // "Try on the CPU" turns the recipe's GPU off, and the montage obeys it.
        spec.workshop.video_reencode = Some(crate::spec::VideoReencodeSpec {
            prefer_gpu: false,
            ..Default::default()
        });
        let c = montage_plan(&spec, &av(12.))
            .unwrap()
            .encoder_choice(&nv)
            .unwrap();
        assert_eq!(
            (c.encoder, c.cpu_reason),
            ("libx264", Some(CpuReason::GpuOff))
        );
        // The retry's switch alone, with no recipe, also keeps the montage off the GPU.
        spec.workshop.video_reencode = None;
        spec.workshop.gpu_off = true;
        let c = montage_plan(&spec, &av(12.))
            .unwrap()
            .encoder_choice(&nv)
            .unwrap();
        assert_eq!(
            (c.encoder, c.cpu_reason),
            ("libx264", Some(CpuReason::GpuOff))
        );
    }

    #[test]
    fn audio_conversion_keeps_the_embedded_cover() {
        let mut song = av(30.);
        song.path = "song.flac".into();
        song.video = None;
        song.audio = vec!["flac und".into()];
        song.streams = serde_json::json!({"streams":[
            {"index":0,"codec_type":"audio","codec_name":"flac"},
            {"index":1,"codec_type":"video","codec_name":"mjpeg","disposition":{"attached_pic":1}}]});
        let cover = [
            "-map",
            "0:1",
            "-c:v",
            "copy",
            "-disposition:v:0",
            "attached_pic",
        ];
        for format in ["mp3", "m4a", "alac", "flac"] {
            let mut p = plan(format, song.clone());
            p.normalize = format == "flac";
            assert!(has_run(&p.args(), &cover), "{format}: {:?}", p.args());
        }
        // WAV and Opus can't carry it, and a WebP cover would break the MP4 muxer.
        assert!(!has_run(&plan("wav", song.clone()).args(), &cover));
        song.streams["streams"][1]["codec_name"] = "webp".into();
        assert!(!has_run(&plan("mp3", song).args(), &cover));
    }

    #[test]
    fn album_artist_is_validated_like_the_other_tags() {
        let mut p = plan("mp4", av(10.));
        p.album_artist = "Banda\u{7}".into();
        assert!(p.validate().is_err());
        p.album_artist = "a".repeat(513);
        assert!(p.validate().is_err());
        p.album_artist = "Banda".into();
        assert!(p.validate().is_ok());
    }

    #[test]
    fn a_rotated_phone_video_reports_its_displayed_size() {
        let portrait =
            serde_json::json!({"width":1920,"height":1080,"side_data_list":[{"rotation":-90}]});
        assert_eq!(display_size(&portrait), (1080, 1920));
        let upside =
            serde_json::json!({"width":1920,"height":1080,"side_data_list":[{"rotation":270}]});
        assert_eq!(display_size(&upside), (1080, 1920));
        let flipped =
            serde_json::json!({"width":1920,"height":1080,"side_data_list":[{"rotation":180}]});
        assert_eq!(display_size(&flipped), (1920, 1080));
        assert_eq!(
            display_size(&serde_json::json!({"width":640,"height":480})),
            (640, 480)
        );
    }

    #[test]
    fn loudness_targets_minus_14_16_or_23_lufs() {
        let mut p = plan("mp4", av(10.));
        p.normalize = true;
        assert!(p.args().join(" ").contains("loudnorm=I=-16:TP=-1.5:LRA=11"));
        p.loudness = Some(-14.);
        assert!(p.validate().is_ok());
        assert!(p.args().join(" ").contains("loudnorm=I=-14:TP=-1.5:LRA=11"));
        p.loudness = Some(-23.);
        assert!(p.args().join(" ").contains("loudnorm=I=-23:TP=-1.5:LRA=11"));
        p.loudness = Some(-20.);
        assert!(p.validate().is_err());
    }

    #[test]
    fn a_gif_follows_the_single_duration_rule() {
        let max = crate::output::GIF_MAX_SECONDS;
        assert!(plan("gif", av(max)).validate().is_ok());
        assert!(plan("gif", av(max + 1.)).validate().is_err());
        let mut fast = plan("gif", av(max + 1.));
        fast.speed = Some(2.);
        assert!(fast.validate().is_ok());
    }

    #[tokio::test]
    async fn the_player_proxy_waits_for_the_gpu_test_of_a_first_start() {
        let dir = tempfile::tempdir().unwrap();
        let bins = BinManager::with_root(dir.path().join("bin"));
        fs::create_dir_all(bins.ffmpeg_dir()).unwrap();
        assert!(bins.hold_gpu_test());
        let pending = tokio::spawn({
            let bins = bins.clone();
            async move { proxy_video_for(&bins).await }
        });
        tokio::time::sleep(std::time::Duration::from_millis(150)).await;
        assert!(!pending.is_finished(), "the proxy waits for the GPU test");
        bins.release_gpu_test(vec!["h264_nvenc".into()]);
        let args: Vec<String> = pending
            .await
            .unwrap()
            .into_iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert!(has_run(&args, &["-c:v", "h264_nvenc"]), "{args:?}");
    }

    #[test]
    fn a_video_made_on_the_cpu_leaves_a_note_for_the_queue() {
        let cpu = |reason| EncoderChoice {
            encoder: "libx264",
            hardware: false,
            cpu_reason: Some(reason),
        };
        // Past the wait for the GPU test, the CPU is not silent (W3-m16).
        let note = cpu(CpuReason::Checking).note().unwrap();
        assert!(note.contains("libx264"), "{note}");
        for reason in [
            CpuReason::GpuOff,
            CpuReason::NoHardware,
            CpuReason::SizeLimit,
        ] {
            assert_ne!(cpu(reason).note(), Some(note.clone()));
        }
        let gpu = EncoderChoice {
            encoder: "h264_nvenc",
            hardware: true,
            cpu_reason: None,
        };
        assert_eq!(gpu.note(), None);
    }

    #[test]
    fn a_gpu_job_keeps_the_real_cause_and_blames_the_gpu_only_for_the_encoder() {
        let code = |stderr: &str| gpu_failure(stderr, &[]).error.code;
        // The disk, the folder and the source are not the driver's fault.
        assert_eq!(
            code("Error writing trailer: No space left on device"),
            "disk_full"
        );
        assert_eq!(code("Clipe.mp4: Permission denied"), "access_denied");
        assert_eq!(
            code("Invalid data found when processing input"),
            "input_unreadable"
        );
        // The encoder itself, or an unexplained failure of a GPU recipe, is the GPU's.
        assert_eq!(
            code("[h264_nvenc @ 0] OpenEncodeSessionEx failed: out of memory (10)"),
            "gpu_encoder_failed"
        );
        assert_eq!(code("Conversion failed!"), "gpu_encoder_failed");
        let disk = gpu_failure("No space left on device", &[]);
        assert!(matches!(
            disk.error.action,
            crate::errors::ErrorAction::ChangeDestination
        ));
    }

    #[test]
    fn a_finished_studio_job_releases_its_stage_with_the_profile_mark() {
        let dir = tempfile::tempdir().unwrap();
        let mut job = crate::job::test_job(dir.path(), crate::job::JobState::Done);
        job.local = Some(plan("mp4", av(4.)));
        let stage = crate::job::stage_dir(job.id, dir.path());
        crate::paths::mark_owner(&stage, "perfil-1").unwrap();
        let result = stage.join("result.mp4");
        fs::write(&result, b"video").unwrap();
        fs::write(stage.join("published"), b"").unwrap();
        let dest = dir.path().join("Clipe.mp4");
        fs::hard_link(&result, &dest).unwrap();
        job.outputs = vec![dest.clone()];
        release_stage(&job);
        assert!(!stage.exists(), "the stage folder goes, mark included");
        assert!(dest.is_file());

        // A stage that still holds something else keeps its mark: it is still this profile's.
        let mut other = crate::job::test_job(dir.path(), crate::job::JobState::Done);
        other.local = Some(plan("mp4", av(4.)));
        let stage = crate::job::stage_dir(other.id, dir.path());
        crate::paths::mark_owner(&stage, "perfil-1").unwrap();
        let result = stage.join("result.mp4");
        fs::write(&result, b"video").unwrap();
        fs::write(stage.join("part.tmp"), b"x").unwrap();
        let dest = dir.path().join("Outro.mp4");
        fs::hard_link(&result, &dest).unwrap();
        other.outputs = vec![dest];
        release_stage(&other);
        assert_eq!(crate::paths::owner_of(&stage).as_deref(), Some("perfil-1"));
    }

    #[test]
    fn ffmpeg_failures_become_codes_with_an_action_and_a_private_free_log() {
        let output = Path::new(r"C:\Users\leo\Videos\Clipe.mp4");
        let raw = "FFmpeg retornou erro (1): Input #0\n[out#0/mp4 @ 0000] Error opening output C:\\Users\\leo\\Videos\\Clipe.mp4: No space left on device\nConversion failed!";
        let f = ffmpeg_failure(raw, &[output]);
        assert_eq!(f.error.code, "disk_full");
        assert!(matches!(
            f.error.action,
            crate::errors::ErrorAction::ChangeDestination
        ));
        assert!(!f.log.is_empty() && f.log.len() <= 12);
        assert!(
            f.log
                .iter()
                .all(|l| !l.contains("leo") && !l.contains('\\')),
            "{:?}",
            f.log
        );
        for (stderr, code) in [
            ("Unknown encoder 'libsvtav1'", "encoder_unavailable"),
            (
                "Invalid data found when processing input",
                "input_unreadable",
            ),
            ("Permission denied", "access_denied"),
            ("Error initializing filter 'loudnorm'", "filter_failed"),
            ("Cannot allocate memory", "out_of_memory"),
            ("something else", "ffmpeg_failed"),
        ] {
            assert_eq!(ffmpeg_failure(stderr, &[]).error.code, code, "{stderr}");
        }
        assert!(ffmpeg_failure("something else", &[]).error.transient);
    }

    fn leased(path: &str) -> Asset {
        let mut a = av(10.);
        a.path = path.into();
        a
    }

    #[test]
    fn leases_renew_with_use_expire_when_idle_and_make_room() {
        let t0 = Instant::now();
        let mut l = Leases::default();
        let a = l.grant(leased("a.mp4"), t0);
        let b = l.grant(leased("b.mp4"), t0);
        assert!(l
            .touch(a, t0 + LEASE_IDLE - Duration::from_secs(1))
            .is_some());
        let later = t0 + LEASE_IDLE + Duration::from_secs(1);
        assert!(l.touch(b, later).is_none(), "an idle lease expires");
        assert!(l.touch(a, later).is_some(), "using a lease renews it");
        let mut full = Leases::default();
        let first = full.grant(leased("0.mp4"), t0);
        for i in 1..LEASE_CAP {
            full.grant(
                leased(&format!("{i}.mp4")),
                t0 + Duration::from_millis(i as u64),
            );
        }
        let extra = full.grant(leased("x.mp4"), t0 + Duration::from_secs(5));
        assert!(
            !full.contains(first) && full.contains(extra),
            "the oldest makes room"
        );
        full.clear();
        assert!(!full.contains(extra));
    }

    #[test]
    fn another_track_cancels_the_running_proxy() {
        let r = ProxyRequests::default();
        let (file, other) = (Uuid::new_v4(), Uuid::new_v4());
        let first = r.begin((file, 0));
        let again = r.begin((file, 0));
        assert!(
            !first.load(Ordering::SeqCst),
            "the same request shares the work"
        );
        let track = r.begin((file, 1));
        assert!(first.load(Ordering::SeqCst) && again.load(Ordering::SeqCst));
        let next = r.begin((other, 0));
        assert!(track.load(Ordering::SeqCst) && !next.load(Ordering::SeqCst));
    }

    #[test]
    fn playback_cache_keeps_what_plays_and_the_newest_within_budget() {
        let dir = tempfile::tempdir().unwrap();
        let now = SystemTime::now();
        let put = |name: String, len: usize, hours: u64| {
            let p = dir.path().join(name);
            fs::write(&p, vec![0u8; len]).unwrap();
            fs::File::options()
                .write(true)
                .open(&p)
                .unwrap()
                .set_modified(now - Duration::from_secs(hours * 3600))
                .unwrap();
            p
        };
        let hex = |c: char| c.to_string().repeat(64);
        let interrupted = put(format!("{}.mp4", Uuid::new_v4()), 10, 0);
        let stale = put(format!("{}.mp4", hex('a')), 10, 24 * 8);
        let older = put(format!("{}.mp4", hex('b')), 1000, 2);
        let newer = put(format!("{}.m4a", hex('c')), 1000, 1);
        let playing = put(format!("{}.mp4", hex('d')), 1000, 3);
        let other = put("notes.txt".into(), 10, 24 * 30);
        sweep_playback(
            dir.path(),
            std::slice::from_ref(&playing),
            2000,
            Duration::from_secs(7 * 86400),
            now,
        );
        assert!(!interrupted.exists() && !stale.exists() && !older.exists());
        assert!(newer.exists() && playing.exists() && other.exists());
    }

    #[test]
    fn interrupted_sample_folders_are_removed() {
        let dir = tempfile::tempdir().unwrap();
        let scratch = dir.path().join(Uuid::new_v4().to_string());
        fs::create_dir_all(scratch.join("0")).unwrap();
        fs::write(scratch.join("0").join("sample.mp4"), b"x").unwrap();
        let keep = dir.path().join("keep");
        fs::create_dir(&keep).unwrap();
        sweep_sample_scratch(dir.path());
        assert!(!scratch.exists() && keep.exists());
    }

    #[test]
    fn play_answers_with_a_media_type_and_no_rights_as_a_document() {
        let dir = tempfile::tempdir().unwrap();
        let req = Request::builder()
            .uri("http://boladaomedia.localhost/play/x")
            .body(vec![])
            .unwrap();
        for (name, expected) in [
            ("clip.mp4", "video/mp4"),
            ("song.M4A", "audio/mp4"),
            ("song.mp3", "audio/mpeg"),
            ("page.html", "application/octet-stream"),
            ("script.svg", "application/octet-stream"),
        ] {
            let path = dir.path().join(name);
            fs::write(&path, b"<script>x</script>").unwrap();
            let (size, modified) = stamp(&path).unwrap();
            let mut asset = leased(name);
            asset.path = path;
            asset.size = size;
            asset.modified = modified;
            let token = PLAY.lock().grant(asset, Instant::now());
            let res = play(&req, &token.to_string()).unwrap();
            let header = |k: &str| res.headers().get(k).and_then(|v| v.to_str().ok());
            assert_eq!(header("content-type"), Some(expected), "{name}");
            assert_eq!(
                header("content-security-policy"),
                Some("default-src 'none'")
            );
            assert_eq!(header("x-content-type-options"), Some("nosniff"));
            revoke_media(token);
        }
    }

    #[test]
    fn the_playback_proxy_uses_the_validated_gpu_encoder() {
        use crate::bins::FfmpegCapabilities;
        let caps = |hw: &[&str]| FfmpegCapabilities {
            hw_encoders: hw.iter().map(|s| s.to_string()).collect(),
            ..Default::default()
        };
        let pick = |hw: &[&str]| proxy_encoder(&caps(hw)).to_string();
        if !cfg!(target_os = "macos") {
            assert_eq!(pick(&["h264_amf", "h264_qsv", "h264_nvenc"]), "h264_nvenc");
            assert_eq!(pick(&["h264_amf", "h264_qsv"]), "h264_qsv");
            assert_eq!(pick(&["h264_amf"]), "h264_amf");
        }
        // HEVC-only hardware can't make the H.264 proxy: only then the CPU.
        assert_eq!(pick(&["hevc_nvenc"]), "libx264");
        assert_eq!(pick(&[]), "libx264");
        let has = |v: &[OsString], run: &[&str]| v.windows(run.len()).any(|w| w == run);
        let nvenc = proxy_video("h264_nvenc");
        assert!(has(&nvenc, &["-c:v", "h264_nvenc"]) && has(&nvenc, &["-tune", "ll"]));
        assert!(has(&nvenc, &["-pix_fmt", "yuv420p"]));
        assert!(has(&proxy_video("h264_qsv"), &["-pix_fmt", "nv12"]));
        assert!(has(&proxy_video("h264_amf"), &["-usage", "lowlatency"]));
        for recipe in [nvenc, proxy_video("h264_qsv"), proxy_video("h264_amf")] {
            assert!(!recipe.iter().any(|a| a == "libx264"));
            assert!(has(&recipe, &["-maxrate", "1400k"]));
        }
        assert!(has(
            &proxy_video("libx264"),
            &["-c:v", "libx264", "-preset", "veryfast"]
        ));
    }

    #[tokio::test]
    async fn media_ci_playback_proxy_on_cpu() {
        if std::env::var_os("BOLADAO_MEDIA_CI").is_none() {
            eprintln!("media_ci: só roda na CI");
            return;
        }
        let bins = ci_bins();
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("hd.mp4");
        ci_ffmpeg(
            &bins,
            &[
                "-f",
                "lavfi",
                "-i",
                "testsrc=size=1280x720:rate=25:duration=2",
                "-c:v",
                "libx264",
                "-pix_fmt",
                "yuv420p",
            ],
            &src,
        );
        let out = dir.path().join("proxy.mp4");
        let mut args: Vec<OsString> = input(&src);
        args.extend(proxy_video("libx264"));
        args.extend(["-an", "-movflags", "+faststart"].map(OsString::from));
        args.push(out.clone().into_os_string());
        run_ffmpeg_with_progress(
            &job_handle().job_group,
            &bins.ffmpeg_exe(),
            &args,
            Some(2.),
            ProcessPriority::BelowNormal,
            |_| {},
        )
        .await
        .unwrap();
        let made = probe(&bins, out).await.unwrap();
        assert_eq!(
            (made.video.as_deref(), made.width, made.height),
            (Some("h264"), 960, 540)
        );
    }

    #[test]
    fn workshop_errors_carry_a_code_the_interface_reads() {
        let e = serde_json::to_value(StudioError::new(StudioCode::TooLong)).unwrap();
        assert_eq!(e["code"], "too_long");
        assert!(e["message"].as_str().is_some_and(|m| !m.is_empty()));
        assert!(e.get("path").is_none());
        let changed = StudioError::source_changed(Path::new("/m/a.mp4"));
        let v = serde_json::to_value(&changed).unwrap();
        assert_eq!(
            (v["code"].as_str(), v["path"].as_str()),
            (Some("source_changed"), Some("/m/a.mp4"))
        );
        for (code, name) in [
            (StudioCode::Missing, "missing"),
            (StudioCode::Unreadable, "unreadable"),
            (StudioCode::Unchecked, "unchecked"),
            (StudioCode::NoTracks, "no_tracks"),
            (StudioCode::Busy, "busy"),
            (StudioCode::GameMode, "game_mode"),
            (StudioCode::Changed, "changed"),
            (StudioCode::Invalid, "invalid"),
        ] {
            assert_eq!(serde_json::to_value(code).unwrap(), name);
        }
    }

    #[tokio::test]
    async fn opening_a_file_says_why_it_fails() {
        // No engines in this folder: the checks before ffprobe decide, then it does not start.
        let dir = tempfile::tempdir().unwrap();
        let bins = BinManager::with_root(dir.path().join("bin"));
        let gone = dir.path().join("gone.mp4");
        assert_eq!(
            probe_checked(&bins, gone).await.unwrap_err().code,
            StudioCode::Missing
        );
        let junk = dir.path().join("junk.mp4");
        fs::write(&junk, b"not media").unwrap();
        assert_eq!(
            probe_checked(&bins, junk.clone()).await.unwrap_err().code,
            StudioCode::Unchecked,
            "an engine that does not start says nothing about the file"
        );
        let notes = dir.path().join("notes.txt");
        fs::write(&notes, b"text").unwrap();
        assert_eq!(
            probe_checked(&bins, notes).await.unwrap_err().code,
            StudioCode::Unreadable
        );
        let long = serde_json::json!({"format":{"duration":"200000"},"streams":[{"codec_type":"audio","codec_name":"aac"}]});
        assert_eq!(
            asset_from(junk.clone(), 9, 0, long).unwrap_err().code,
            StudioCode::TooLong
        );
        let data =
            serde_json::json!({"format":{"duration":"10"},"streams":[{"codec_type":"data"}]});
        assert_eq!(
            asset_from(junk.clone(), 9, 0, data).unwrap_err().code,
            StudioCode::NoTracks
        );
        let fine = serde_json::json!({"format":{"duration":"10"},"streams":[{"codec_type":"audio","codec_name":"aac"}]});
        assert_eq!(
            asset_from(junk, 9, 0, fine).unwrap().audio,
            vec!["aac ".to_string()]
        );
    }

    /// A busy machine is not a broken file.
    #[tokio::test]
    async fn an_ffprobe_that_does_not_answer_in_time_never_blames_the_file() {
        #[cfg(windows)]
        let (slow, args) = (
            PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join(r"System32\PING.EXE"),
            ["-n", "120", "127.0.0.1"].as_slice(),
        );
        #[cfg(unix)]
        let (slow, args) = (PathBuf::from("/bin/sleep"), ["120"].as_slice());
        let args: Vec<OsString> = args.iter().map(Into::into).collect();
        let started = Instant::now();
        let e = examine(&slow, &args, Duration::from_millis(200)).await;
        assert_eq!(e.unwrap_err().code, StudioCode::Unchecked);
        assert!(
            started.elapsed() < Duration::from_secs(60),
            "stopped at the limit, not at its end"
        );
        let absent = Path::new("absent").join("ffprobe");
        let e = examine(&absent, &[], EXAMINE_LIMIT).await;
        assert_eq!(e.unwrap_err().code, StudioCode::Unchecked);
    }

    #[test]
    fn queueing_a_changed_source_names_it_for_a_reload() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("clip.mp4");
        fs::write(&path, b"v1").unwrap();
        let mut part = plan("mp4", leased("clip.mp4")).parts.remove(0);
        part.asset.path = path.clone();
        let mut fresh = part.asset.clone();
        assert!(same_source(&part, &fresh).is_ok());
        fresh.size += 1;
        let e = same_source(&part, &fresh).unwrap_err();
        assert_eq!((e.code, e.path), (StudioCode::SourceChanged, Some(path)));
    }

    #[test]
    fn a_gif_preview_says_whether_it_is_waiting_or_the_file_changed() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("clip.mp4");
        fs::write(&path, b"video").unwrap();
        let (size, modified) = stamp(&path).unwrap();
        let mut asset = leased("clip.mp4");
        asset.path = path.clone();
        asset.size = size;
        asset.modified = modified;
        let token = PLAY.lock().grant(asset, Instant::now());
        assert!(gif_source(token, false).is_ok());
        assert_eq!(
            gif_source(token, true).unwrap_err().code,
            StudioCode::GameMode
        );
        assert_eq!(
            gif_source(Uuid::new_v4(), false).unwrap_err().code,
            StudioCode::Changed
        );
        fs::write(&path, b"another video").unwrap();
        assert_eq!(
            gif_source(token, false).unwrap_err().code,
            StudioCode::Changed
        );
        revoke_media(token);
    }

    #[test]
    fn plan_summaries_have_structured_fields() {
        crate::i18n::set(crate::i18n::Lang::Pt);
        let mut p = plan("mp4", av(10.));
        p.limit = Some(25_000_000);
        p.codec = "hevc".into();
        p.height = Some(720);
        p.fps = Some(30);
        let row = plan_summary(&p, &Default::default()).unwrap();
        assert_eq!(row.name, "Clipe.mp4");
        // Only the kind of conversion; every other fact has its own field.
        assert_eq!(row.note, "Converter imagem e som");
        assert_eq!(
            (row.codec.as_deref(), row.height, row.fps),
            (Some("hevc"), Some(720), Some(30))
        );
        assert_eq!(
            (row.seconds, row.limit, row.estimate_bytes),
            (10., Some(25_000_000), None)
        );
        assert_eq!(row.kbps, p.rate().ok().map(|r| r / 1000));
        let v = serde_json::to_value(&row).unwrap();
        for key in [
            "name",
            "note",
            "seconds",
            "limit",
            "kbps",
            "codec",
            "height",
            "fps",
            "estimate_bytes",
        ] {
            assert!(v.get(key).is_some(), "{key}");
        }
        // An MP3 at 192 kb/s for 10 s is about 240 kB; nothing else applies.
        let mut mp3 = plan("mp3", av(10.));
        mp3.bitrate = Some(192);
        let row = plan_summary(&mp3, &Default::default()).unwrap();
        assert_eq!(row.estimate_bytes, Some(240_000));
        assert_eq!(
            (row.codec, row.height, row.fps, row.limit, row.kbps),
            (None, None, None, None, None)
        );
        assert_eq!(row.note, "Converter áudio");
    }

    #[test]
    fn one_encoder_policy_for_every_video_the_app_makes() {
        use crate::bins::FfmpegCapabilities;
        let caps = |hw: &[&str]| FfmpegCapabilities {
            hw_encoders: hw.iter().map(|s| s.to_string()).collect(),
            gpu_checked: true,
            ..Default::default()
        };
        let nv = caps(&["h264_nvenc", "hevc_nvenc", "av1_nvenc"]);
        let pick = |codec: &str, gpu: bool, c: &FfmpegCapabilities| {
            let e = video_encoder_for(codec, gpu, c);
            (e.encoder, e.hardware, e.cpu_reason)
        };
        assert_eq!(pick("h264", true, &nv), ("h264_nvenc", true, None));
        assert_eq!(pick("hevc", true, &nv), ("hevc_nvenc", true, None));
        // WebM carries AV1 when the GPU has no VP9 encoder.
        assert_eq!(pick("vp9", true, &nv), ("av1_nvenc", true, None));
        assert_eq!(
            pick("h264", false, &nv),
            ("libx264", false, Some(CpuReason::GpuOff))
        );
        assert_eq!(
            pick("av1", true, &caps(&[])),
            ("libsvtav1", false, Some(CpuReason::NoHardware))
        );
        assert_eq!(
            serde_json::to_value(CpuReason::SizeLimit).unwrap(),
            "size_limit"
        );
        // Before the GPU test of a first start ends, "no hardware" would be a guess.
        assert_eq!(
            pick("h264", true, &FfmpegCapabilities::default()),
            ("libx264", false, Some(CpuReason::Checking))
        );
        assert_eq!(
            serde_json::to_value(CpuReason::Checking).unwrap(),
            "checking"
        );
        // A plan sent without the field uses the GPU.
        assert!(
            serde_json::from_value::<Plan>(serde_json::json!({}))
                .unwrap()
                .prefer_gpu
        );
        let mut p = plan("mp4", av(10.));
        p.prefer_gpu = true;
        p.height = Some(720);
        let c = p.encoder_choice(&nv).unwrap();
        assert_eq!((c.encoder, c.hardware), ("h264_nvenc", true));
        // Two passes to a size are a CPU recipe, and the plan says so.
        p.limit = Some(5_000_000);
        let c = p.encoder_choice(&nv).unwrap();
        assert_eq!(
            (c.encoder, c.cpu_reason),
            ("libx264", Some(CpuReason::SizeLimit))
        );
        assert!(plan("mkv", av(10.)).encoder_choice(&nv).is_none(), "a copy");
        assert!(
            plan("gif", av(10.)).encoder_choice(&nv).is_none(),
            "an image"
        );
        assert!(plan("mp3", av(10.)).encoder_choice(&nv).is_none(), "sound");
        let row = plan_summary(&p, &nv).unwrap();
        assert_eq!(
            (row.encoder.as_deref(), row.cpu_reason),
            (Some("libx264"), Some(CpuReason::SizeLimit))
        );
    }

    #[tokio::test]
    async fn a_gpu_encoder_that_fails_never_hands_the_job_to_the_cpu() {
        let Some(bins) = vendor_bins() else { return };
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("out.mp4");
        // An encoder name FFmpeg doesn't know fails before any frame is encoded.
        let recipe = |encoder: &str| -> Vec<OsString> {
            let mut r: Vec<OsString> = ["-f", "lavfi", "-i", "testsrc=size=320x180:duration=1"]
                .map(OsString::from)
                .to_vec();
            r.extend(["-c:v", encoder].map(OsString::from));
            r.push(out.clone().into_os_string());
            r
        };
        let handle = job_handle();
        let prio = ProcessPriority::BelowNormal;
        let gpu = encode_video(
            &handle,
            &bins.ffmpeg_exe(),
            &recipe("h264_nvenc_gone"),
            true,
            1.,
            prio,
            &[],
            |_| {},
        )
        .await
        .unwrap_err();
        assert_eq!(gpu.error.code, "gpu_encoder_failed");
        assert!(!out.exists(), "nothing ran on the CPU");
        let cpu = encode_video(
            &handle,
            &bins.ffmpeg_exe(),
            &recipe("cpu_gone"),
            false,
            1.,
            prio,
            &[],
            |_| {},
        )
        .await
        .unwrap_err();
        assert_eq!(cpu.error.code, "encoder_unavailable");
    }

    #[test]
    fn play_serves_ranges_of_a_leased_file_only() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("clip.mp4");
        fs::write(&path, (0u8..=255).collect::<Vec<_>>()).unwrap();
        let (size, modified) = stamp(&path).unwrap();
        let mut asset = leased("clip.mp4");
        asset.path = path;
        asset.size = size;
        asset.modified = modified;
        let token = PLAY.lock().grant(asset, Instant::now());
        let req = Request::builder()
            .uri("http://boladaomedia.localhost/play/x")
            .header("range", "bytes=10-19")
            .body(vec![])
            .unwrap();
        let res = play(&req, &token.to_string()).unwrap();
        assert_eq!(res.status(), 206);
        assert_eq!(res.body(), &(10u8..20).collect::<Vec<_>>());
        revoke_media(token);
        assert!(play(&req, &token.to_string()).is_none());
    }

    fn job_handle() -> ActiveJobHandle {
        ActiveJobHandle {
            job_group: std::sync::Arc::new(crate::winproc::JobGroup::new().unwrap()),
            paused_flag: Default::default(),
            paused_by_rule: Default::default(),
            canceled_flag: Default::default(),
        }
    }
    /// Six seconds of tone with a PNG cover and a title: audio and a still image, no video.
    fn song(bins: &BinManager, path: &Path) {
        let run = |args: &[&str], out: &Path| {
            let ok = std::process::Command::new(bins.ffmpeg_exe())
                .args(["-hide_banner", "-loglevel", "error", "-y"])
                .args(args)
                .arg(out)
                .status()
                .unwrap()
                .success();
            assert!(ok, "{args:?}");
        };
        let dir = path.parent().unwrap();
        let (tone, cover) = (dir.join("tone.flac"), dir.join("cover.png"));
        run(
            &["-f", "lavfi", "-i", "sine=frequency=440:duration=6"],
            &tone,
        );
        run(
            &[
                "-f",
                "lavfi",
                "-i",
                "color=c=0x3060c0:s=64x64",
                "-frames:v",
                "1",
            ],
            &cover,
        );
        let (tone, cover) = (tone.to_string_lossy(), cover.to_string_lossy());
        run(
            &[
                "-i",
                &tone,
                "-i",
                &cover,
                "-map",
                "0:a",
                "-map",
                "1:v",
                "-c",
                "copy",
                "-disposition:v:0",
                "attached_pic",
                "-metadata",
                "title=Teste",
            ],
            path,
        );
    }

    #[tokio::test]
    async fn render_job_and_assemble_job_with_the_real_engine() {
        let Some(bins) = vendor_bins() else { return };
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("song.flac");
        song(&bins, &src);
        let mut asset = probe(&bins, src.clone()).await.unwrap();
        // A job row keeps no stream list; the render reads it again for the cover.
        asset.streams = Value::Null;
        let handle = job_handle();
        let prio = ProcessPriority::BelowNormal;

        let mut mp3 = plan("mp3", asset.clone());
        mp3.name = "Faixa".into();
        mp3.normalize = true;
        mp3.loudness = Some(-14.);
        let out = render_job(
            &mp3,
            &bins,
            &handle,
            prio,
            Uuid::new_v4(),
            dir.path(),
            |_| {},
        )
        .await
        .unwrap();
        let check = probe(&bins, out).await.unwrap();
        assert!(
            check.streams["streams"]
                .as_array()
                .is_some_and(|l| l.iter().any(|s| s["disposition"]["attached_pic"] == 1)),
            "the cover went missing"
        );

        // WAV keeps no album artist: the render still finishes.
        let mut wav = plan("wav", asset.clone());
        wav.name = "Faixa wav".into();
        wav.album_artist = "Banda".into();
        render_job(
            &wav,
            &bins,
            &handle,
            prio,
            Uuid::new_v4(),
            dir.path(),
            |_| {},
        )
        .await
        .unwrap();

        // A file FFmpeg can't read fails with its own code and a log without paths.
        let broken = dir.path().join("broken.mp3");
        fs::write(&broken, vec![7u8; 4096]).unwrap();
        let (size, modified) = stamp(&broken).unwrap();
        let mut bad = asset.clone();
        bad.path = broken;
        bad.size = size;
        bad.modified = modified;
        let failure = render_job(
            &plan("mp3", bad),
            &bins,
            &handle,
            prio,
            Uuid::new_v4(),
            dir.path(),
            |_| {},
        )
        .await
        .unwrap_err();
        assert_eq!(failure.error.code, "input_unreadable", "{:?}", failure.log);
        let folder = dir.path().to_string_lossy().to_string();
        assert!(failure.log.iter().all(|l| !l.contains(&folder)));

        // Joining two cuts of a download.
        let spec = crate::spec::DownloadSpec {
            mode: crate::classify::MediaMode::Audio,
            audio_format: crate::spec::AudioFormat::Mp3,
            edits: Some(Edits {
                join_cuts: vec![[0., 2.], [3., 5.]],
                name: "Mix".into(),
                ..Default::default()
            }),
            ..Default::default()
        };
        let joined = assemble_job(&src, dir.path(), &spec, &bins, &handle, prio, |_| {})
            .await
            .unwrap();
        let joined = probe(&bins, joined).await.unwrap();
        assert!((joined.duration - 4.).abs() < 0.5, "{}", joined.duration);
    }

    #[test]
    fn tags_a_format_cannot_hold_are_not_verified() {
        let wav =
            serde_json::json!({"streams":[{"codec_type":"audio"}],"format":{"tags":{"title":"A"}}});
        let fields = [
            ("title", "A"),
            ("artist", ""),
            ("album_artist", "Banda"),
            ("album", ""),
            ("date", ""),
            ("track", ""),
            ("genre", ""),
        ];
        assert!(verify_tags(&wav, "wav", fields, &[]).is_ok());
        assert!(verify_tags(&wav, "mp3", fields, &[]).is_err());
    }

    #[test]
    fn oficina_formats_for_phone_uploads_all_validate() {
        let formats = phone_formats(true);
        assert!(!phone_formats(false).contains(&"srt"), "nothing to offer");
        for f in ["mp3", "mp4", "gif", "srt", "flac", "wav", "png", "webm"] {
            assert!(formats.contains(&f), "{f}");
        }
        for format in &formats {
            assert!(plan(format, av(10.)).validate().is_ok(), "{format}");
        }
        for other in ["avi", "exe", ""] {
            assert!(!formats.contains(&other));
            assert!(plan(other, av(10.)).validate().is_err());
        }
    }

    #[test]
    fn the_gpu_recipe_changes_only_the_encoder_and_keeps_the_cpu_one_intact() {
        let cpu: Vec<OsString> = [
            "-i", "in.mp4", "-c:v", "libx264", "-pix_fmt", "yuv420p", "-preset", "veryfast",
            "-crf", "21", "-c:a", "aac", "-b:a", "160k",
        ]
        .map(OsString::from)
        .to_vec();
        let before = cpu.clone();
        let gpu = gpu_recipe(&cpu, "h264_nvenc");
        assert_eq!(cpu, before, "the fallback runs the CPU recipe as built");
        let has = |v: &[OsString], run: &[&str]| v.windows(run.len()).any(|w| w == run);
        assert!(has(&gpu, &["-c:v", "h264_nvenc"]));
        assert!(has(&gpu, &["-pix_fmt", "yuv420p"]));
        assert!(has(&gpu, &["-c:a", "aac", "-b:a", "160k"]));
        assert!(!gpu
            .iter()
            .any(|a| a == "libx264" || a == "-crf" || a == "veryfast"));
    }

    // ---- media_ci_: CPU video encoders, run only by the CI's media jobs (owner's rule: no video
    // is encoded on the CPU on the development machine). Clips are synthetic, 2 s at 320x180.

    /// The FFmpeg the CI points at (`BOLADAO_MEDIA_FFMPEG_DIR`), found the way the app finds it.
    fn ci_bins() -> std::sync::Arc<BinManager> {
        let dir = PathBuf::from(
            std::env::var_os("BOLADAO_MEDIA_FFMPEG_DIR").expect("BOLADAO_MEDIA_FFMPEG_DIR"),
        );
        // `ffmpeg_dir()` is `<root>/ffmpeg`, or `<root>/ffmpeg/bin` on Linux.
        let root = if cfg!(target_os = "linux") {
            dir.parent().and_then(Path::parent)
        } else {
            dir.parent()
        }
        .expect("FFmpeg folder")
        .to_owned();
        let bins = BinManager::with_root(root);
        assert!(
            bins.ffmpeg_exe().is_file() && bins.ffprobe_exe().is_file(),
            "{:?}",
            bins.ffmpeg_dir()
        );
        bins
    }
    fn ci_ffmpeg(bins: &BinManager, args: &[&str], out: &Path) {
        let ok = std::process::Command::new(bins.ffmpeg_exe())
            .args(["-hide_banner", "-loglevel", "error", "-y"])
            .args(args)
            .arg(out)
            .status()
            .unwrap()
            .success();
        assert!(ok, "{args:?}");
    }
    /// A 2 s 320x180 clip with a tone, encoded on the CPU (CI only).
    fn ci_clip(bins: &BinManager, out: &Path, filter: &str) {
        let mut args = vec![
            "-f",
            "lavfi",
            "-i",
            "testsrc=size=320x180:rate=25:duration=2",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:duration=2",
        ];
        if !filter.is_empty() {
            args.extend(["-vf", filter]);
        }
        args.extend([
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-shortest",
        ]);
        ci_ffmpeg(bins, &args, out);
    }
    async fn ci_render(bins: &BinManager, plan: &Plan, root: &Path) -> (PathBuf, f64) {
        let handle = job_handle();
        let mut peak = 0f64;
        let out = render_job(
            plan,
            bins,
            &handle,
            ProcessPriority::BelowNormal,
            Uuid::new_v4(),
            root,
            |p| peak = peak.max(p),
        )
        .await
        .unwrap_or_else(|f| panic!("{:?}", f));
        (out, peak)
    }
    fn ci_encoder_tag(bins: &BinManager, file: &Path) -> String {
        let out = std::process::Command::new(bins.ffprobe_exe())
            .args(["-v", "error", "-select_streams", "v:0"])
            .args(["-show_entries", "stream_tags=encoder", "-of", "csv=p=0"])
            .arg(file)
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }
    async fn ci_codec(format: &str, codec: &str, expected: &str) {
        let bins = ci_bins();
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("clip.mp4");
        ci_clip(&bins, &src, "");
        let mut p = plan(format, probe(&bins, src).await.unwrap());
        p.name = format!("{format}-{codec}");
        p.codec = codec.into();
        // A height every encoder takes (multiples of 8 and 16).
        p.height = Some(176);
        let (out, _) = ci_render(&bins, &p, dir.path()).await;
        let made = probe(&bins, out).await.unwrap();
        assert_eq!(made.video.as_deref(), Some(expected));
        assert!(!made.audio.is_empty());
    }

    #[tokio::test]
    async fn media_ci_two_pass_x264_respects_the_size_limit() {
        if std::env::var_os("BOLADAO_MEDIA_CI").is_none() {
            eprintln!("media_ci: só roda na CI");
            return;
        }
        let bins = ci_bins();
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("noise.mp4");
        // Noise leaves nothing to compress, so the encoder really spends the budget.
        ci_clip(&bins, &src, "noise=alls=60:allf=t");
        let asset = probe(&bins, src).await.unwrap();
        // 25 MB is decimal: 25,000,000 bytes.
        let mut p = plan("mp4", asset.clone());
        p.name = "Limite".into();
        p.limit = Some(25_000_000);
        let (out, _) = ci_render(&bins, &p, dir.path()).await;
        assert!(fs::metadata(&out).unwrap().len() <= 25_000_000);
        assert!(ci_encoder_tag(&bins, &out).contains("libx264"));
        // Captions are bytes the first round can't budget: it overshoots, the second fits.
        let srt = dir.path().join("long.srt");
        let line = "a".repeat(50_000);
        let stamp = |ms: u32| format!("00:00:{:02},{:03}", ms / 1000, ms % 1000);
        let text: String = (0..6u32)
            .map(|i| {
                let start = i * 300;
                format!(
                    "{}\n{} --> {}\n{line}\n\n",
                    i + 1,
                    stamp(start),
                    stamp(start + 250)
                )
            })
            .collect();
        fs::write(&srt, text).unwrap();
        let mut tight = plan("mp4", asset);
        tight.name = "Apertado".into();
        tight.mute = true;
        tight.subtitle = Some(srt);
        tight.limit = Some(1_000_000);
        let (out, peak) = ci_render(&bins, &tight, dir.path()).await;
        assert!(peak > 0.55, "the second round ran ({peak})");
        let bytes = fs::metadata(&out).unwrap().len();
        assert!(bytes <= 1_000_000, "{bytes}");
    }

    #[tokio::test]
    async fn media_ci_webm_vp9() {
        if std::env::var_os("BOLADAO_MEDIA_CI").is_none() {
            eprintln!("media_ci: só roda na CI");
            return;
        }
        ci_codec("webm", "", "vp9").await;
    }

    #[tokio::test]
    async fn media_ci_av1_svt() {
        if std::env::var_os("BOLADAO_MEDIA_CI").is_none() {
            eprintln!("media_ci: só roda na CI");
            return;
        }
        ci_codec("mp4", "av1", "av1").await;
    }

    #[tokio::test]
    async fn media_ci_x265() {
        if std::env::var_os("BOLADAO_MEDIA_CI").is_none() {
            eprintln!("media_ci: só roda na CI");
            return;
        }
        ci_codec("mp4", "hevc", "hevc").await;
    }

    #[tokio::test]
    async fn media_ci_concat_with_rotation() {
        if std::env::var_os("BOLADAO_MEDIA_CI").is_none() {
            eprintln!("media_ci: só roda na CI");
            return;
        }
        let bins = ci_bins();
        let dir = tempfile::tempdir().unwrap();
        let (flat, raw, turned) = (
            dir.path().join("flat.mp4"),
            dir.path().join("raw.mp4"),
            dir.path().join("turned.mp4"),
        );
        ci_clip(&bins, &flat, "");
        ci_clip(&bins, &raw, "");
        // A phone recording: landscape pixels with a 90° display matrix, kept by stream copy.
        let raw_s = raw.to_string_lossy().to_string();
        ci_ffmpeg(
            &bins,
            &["-display_rotation:v:0", "90", "-i", &raw_s, "-c", "copy"],
            &turned,
        );
        let flat = probe(&bins, flat).await.unwrap();
        let turned = probe(&bins, turned).await.unwrap();
        assert_eq!(
            (turned.width, turned.height),
            (180, 320),
            "the rotation is read"
        );
        let joined = |first: &Asset, second: &Asset, name: &str| Plan {
            name: name.into(),
            format: "mp4".into(),
            parts: [first, second]
                .map(|a| Segment {
                    start: 0.,
                    end: a.duration,
                    asset: a.clone(),
                })
                .to_vec(),
            ..Default::default()
        };
        // Landscape first: the turned clip fits into the landscape frame.
        let (out, _) = ci_render(&bins, &joined(&flat, &turned, "deitado"), dir.path()).await;
        let made = probe(&bins, out).await.unwrap();
        assert_eq!((made.width, made.height), (320, 180));
        assert!((made.duration - 4.).abs() < 0.3, "{}", made.duration);
        // Portrait first: the frame follows the displayed size of the first clip.
        let (out, _) = ci_render(&bins, &joined(&turned, &flat, "em-pe"), dir.path()).await;
        let made = probe(&bins, out).await.unwrap();
        assert_eq!((made.width, made.height), (180, 320));
    }

    #[tokio::test]
    async fn media_ci_without_hardware_the_cpu_recipe_runs_and_says_why() {
        if std::env::var_os("BOLADAO_MEDIA_CI").is_none() {
            eprintln!("media_ci: só roda na CI");
            return;
        }
        let bins = ci_bins();
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("clip.mp4");
        ci_clip(&bins, &src, "");
        let mut p = plan("mp4", probe(&bins, src).await.unwrap());
        p.prefer_gpu = true;
        p.height = Some(176);
        // The CI runners have no validated GPU encoder: the CPU makes it, and the plan says why.
        let row = plan_summary(&p, &bins.capabilities().await).unwrap();
        assert_eq!(row.encoder.as_deref(), Some("libx264"));
        assert!(matches!(
            row.cpu_reason,
            Some(CpuReason::NoHardware | CpuReason::Checking)
        ));
        let (out, _) = ci_render(&bins, &p, dir.path()).await;
        assert!(ci_encoder_tag(&bins, &out).contains("libx264"));
        let made = probe(&bins, out).await.unwrap();
        assert_eq!((made.video.as_deref(), made.height), (Some("h264"), 176));
    }

    #[test]
    fn second_size_round_discounts_what_the_video_rate_does_not_control() {
        // 10 s at 160 kb/s of sound is 200 kB that the video rate doesn't control.
        assert_eq!(
            crate::output::retry_rate(1_000_000, 1_450_000, 1_000_000, 10., 160),
            600_000
        );
        // Captions or a cover added after encoding are fixed bytes too: 2 s at 3.76 Mb/s is
        // 940 kB of picture, so the other 300 kB stay whatever the rate.
        assert_eq!(
            crate::output::retry_rate(3_760_000, 1_240_000, 1_000_000, 2., 0),
            2_600_000
        );
        assert_eq!(
            crate::output::retry_rate(1_000_000, 0, 1_000_000, 10., 160),
            0
        );
    }
}
