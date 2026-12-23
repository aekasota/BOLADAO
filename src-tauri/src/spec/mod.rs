use crate::classify::MediaMode;
use crate::paths::default_video_root;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AudioFormat {
    Original,
    Mp3,
    M4a,
    Opus,
    Flac,
    Alac,
    Wav,
    Aiff,
}

impl AudioFormat {
    /// Formats converted in our FFmpeg Workshop after extracting Original lossless stream.
    pub fn uses_workshop_conversion(self) -> bool {
        matches!(self, Self::Flac | Self::Alac | Self::Wav | Self::Aiff)
    }

    /// Formats that support square embedded cover art (WAV/AIFF do not reliably display art across players).
    pub fn supports_square_cover(self) -> bool {
        matches!(
            self,
            Self::Mp3 | Self::M4a | Self::Opus | Self::Flac | Self::Alac
        )
    }

    pub fn extension_hint(self) -> &'static str {
        match self {
            Self::Original => "opus",
            Self::Mp3 => "mp3",
            Self::M4a => "m4a",
            Self::Opus => "opus",
            Self::Flac => "flac",
            Self::Alac => "m4a",
            Self::Wav => "wav",
            Self::Aiff => "aiff",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mp3Quality {
    V0,
    Cbr320,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WavBitDepth {
    S16,
    S24,
    F32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VideoProfile {
    Compatible,
    MaxQuality,
    Custom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VideoContainer {
    Mp4,
    Mkv,
    Webm,
    Mov,
}

impl VideoContainer {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Mp4 => "mp4",
            Self::Mkv => "mkv",
            Self::Webm => "webm",
            Self::Mov => "mov",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SponsorBlockAction {
    Off,
    Remove,
    Mark,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SubtitleMode {
    Off,
    Embed,
    SidecarSrt,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LiveDownloadMode {
    FromNow,
    FromStart,
    WaitForPremiere,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReencodeQuality {
    High,
    Medium,
    Small,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct GifSpec {
    pub fps: u8,
    pub width: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct WhisperSpec {
    pub model: String,    // "base" | "small"
    pub language: String, // "auto" | "pt" | "en" | ...
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct VideoReencodeSpec {
    pub codec: String, // "h264" | "hevc" | "av1"
    pub quality: ReencodeQuality,
    pub prefer_gpu: bool,
}

impl Default for ReencodeQuality {
    fn default() -> Self {
        Self::High
    }
}

/// Optional FFmpeg post-processing pipeline executed after `yt-dlp` finishes.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct WorkshopSpec {
    // Audio operations
    pub loudnorm_lufs: Option<f32>, // e.g. Some(-14.0), Some(-16.0), Some(-23.0)
    pub trim_silence: bool,
    pub fade_in_s: Option<f32>,
    pub fade_out_s: Option<f32>,
    pub speed_factor: Option<f32>,    // e.g. 1.25
    pub pitch_semitones: Option<f32>, // requires rubberband
    pub channels: Option<u8>,         // 1 (mono) | 2 (stereo)

    // Video operations
    pub video_reencode: Option<VideoReencodeSpec>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub mute: bool,
    pub target_size_mb: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_bytes: Option<u64>,
    pub scale_height: Option<u32>,
    pub target_fps: Option<u32>,
    pub make_gif: Option<GifSpec>,
    pub extract_frame_at_s: Option<f64>,
    pub burn_subtitles: bool,

    // Experimental Whisper transcription
    pub whisper: Option<WhisperSpec>,

    /// Set by "Try on the CPU" after a GPU encoder failed: every video this download makes
    /// is encoded on the CPU. It is no step of its own (`has_any_step`, `is_heavy`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub gpu_off: bool,
}

impl WorkshopSpec {
    /// Whether the videos of this download may use the GPU encoder (encoder policy).
    pub fn prefers_gpu(&self) -> bool {
        !self.gpu_off && self.video_reencode.as_ref().is_none_or(|r| r.prefer_gpu)
    }

    pub fn has_any_step(&self, mode: MediaMode, audio_format: AudioFormat) -> bool {
        (mode == MediaMode::Audio && audio_format.uses_workshop_conversion())
            || self.loudnorm_lufs.is_some()
            // Silence is trimmed only from audio downloads (see `workshop::audio_filter_chain`).
            || (mode == MediaMode::Audio && self.trim_silence)
            || self.fade_in_s.filter(|&v| v > 0.0).is_some()
            || self.fade_out_s.filter(|&v| v > 0.0).is_some()
            || self.speed_factor.filter(|&v| (v - 1.0).abs() > 0.01).is_some()
            || self.pitch_semitones.filter(|&v| v.abs() > 0.01).is_some()
            || self.channels.is_some()
            || self.mute
            || self.video_reencode.is_some()
            || self.target_size_mb.is_some() || self.target_bytes.is_some()
            || self.scale_height.is_some()
            || self.target_fps.is_some()
            || self.make_gif.is_some()
            || self.extract_frame_at_s.is_some()
            || self.burn_subtitles
            || self.whisper.is_some()
    }

    pub fn is_heavy(&self) -> bool {
        self.video_reencode.is_some()
            || self.target_size_mb.is_some()
            || self.target_bytes.is_some()
            || self.burn_subtitles
            || self.whisper.is_some()
            || self.make_gif.is_some()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DownloadSpec {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edits: Option<crate::studio::Edits>,
    pub mode: MediaMode,

    // Audio
    pub audio_format: AudioFormat,
    pub mp3_quality: Mp3Quality,
    pub wav_bit_depth: WavBitDepth,
    pub sample_rate_hz: Option<u32>, // e.g. 44100, 48000, 96000
    pub embed_square_cover: bool,
    pub embed_metadata: bool,
    pub parse_artist_title: bool,
    pub clean_music_title: bool,

    // Video
    pub video_profile: VideoProfile,
    pub max_height: Option<u32>, // None = unlimited / best
    pub custom_container: VideoContainer,
    pub custom_vcodec: Option<String>, // "h264" | "vp9" | "av01" | "hevc"
    pub audio_language: Option<String>,
    pub subtitle_mode: SubtitleMode,
    pub subtitle_langs: Vec<String>,
    pub include_auto_subs: bool,
    pub embed_chapters: bool,

    // SponsorBlock & sections
    pub sponsorblock_action: SponsorBlockAction,
    pub sponsorblock_categories: Vec<String>,
    pub section_start_s: Option<f64>,
    pub section_end_s: Option<f64>,
    pub force_keyframes_at_cuts: bool,
    pub split_chapters: bool,
    pub concat_playlist: bool,
    pub live_mode: LiveDownloadMode,

    // Output & naming
    pub output_root: PathBuf,
    pub output_template: String,
    pub playlist_numbering: bool,
    pub use_download_archive: bool,

    // Workshop & advanced
    pub workshop: WorkshopSpec,
    pub extra_ytdlp_args: Vec<String>,
}

impl Default for DownloadSpec {
    fn default() -> Self {
        Self {
            edits: None,
            mode: MediaMode::Video,
            audio_format: AudioFormat::Original,
            mp3_quality: Mp3Quality::V0,
            wav_bit_depth: WavBitDepth::S24,
            sample_rate_hz: Some(48_000),
            embed_square_cover: true,
            embed_metadata: true,
            parse_artist_title: true,
            clean_music_title: true,
            video_profile: VideoProfile::Compatible,
            max_height: Some(1080),
            custom_container: VideoContainer::Mp4,
            custom_vcodec: None,
            audio_language: None,
            subtitle_mode: SubtitleMode::Off,
            subtitle_langs: vec!["pt.*".to_string(), "en.*".to_string()],
            include_auto_subs: false,
            embed_chapters: true,
            sponsorblock_action: SponsorBlockAction::Off,
            sponsorblock_categories: vec!["sponsor".to_string()],
            section_start_s: None,
            section_end_s: None,
            force_keyframes_at_cuts: false,
            split_chapters: false,
            concat_playlist: false,
            live_mode: LiveDownloadMode::FromNow,
            output_root: default_video_root(),
            output_template: "{plataforma}\\{canal}\\{titulo} [{id}]".to_string(),
            playlist_numbering: false,
            use_download_archive: false,
            workshop: WorkshopSpec::default(),
            extra_ytdlp_args: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Preset {
    pub id: String,
    pub name: String,
    pub description: String,
    pub builtin: bool,
    pub spec: DownloadSpec,
}

pub fn builtin_presets(music_root: &PathBuf, video_root: &PathBuf) -> Vec<Preset> {
    let audio_tpl = "{artista}\\{album}\\{faixa}".to_string();
    let video_tpl = "{plataforma}\\{canal}\\{titulo} [{id}]".to_string();

    vec![
        Preset {
            id: "audio-original".to_string(),
            name: tr!("Original (áudio)", "Original (audio)", "Original (audio)"),
            description: tr!(
                "Mesma qualidade da fonte, sem reconversão (Opus/AAC).",
                "Same quality as the source, no re-encoding (Opus/AAC).",
                "Misma calidad que la fuente, sin recodificar (Opus/AAC)."
            ),
            builtin: true,
            spec: DownloadSpec {
                mode: MediaMode::Audio,
                audio_format: AudioFormat::Original,
                output_root: music_root.clone(),
                output_template: audio_tpl.clone(),
                ..Default::default()
            },
        },
        Preset {
            id: "audio-mp3-v0".to_string(),
            name: "MP3 V0".to_string(),
            description: tr!(
                "MP3 VBR máxima qualidade com capa quadrada e metadados.",
                "Highest-quality VBR MP3 with a square cover and metadata.",
                "MP3 VBR de máxima calidad con portada cuadrada y metadatos."
            ),
            builtin: true,
            spec: DownloadSpec {
                mode: MediaMode::Audio,
                audio_format: AudioFormat::Mp3,
                mp3_quality: Mp3Quality::V0,
                output_root: music_root.clone(),
                output_template: audio_tpl.clone(),
                ..Default::default()
            },
        },
        Preset {
            id: "audio-wav-24-48".to_string(),
            name: "WAV 24-bit / 48 kHz".to_string(),
            description: tr!(
                "PCM 24-bit/48 kHz reamostrado via SoXR para DAWs e editores.",
                "24-bit/48 kHz PCM resampled with SoXR for DAWs and editors.",
                "PCM 24-bit/48 kHz remuestreado con SoXR para DAW y editores."
            ),
            builtin: true,
            spec: DownloadSpec {
                mode: MediaMode::Audio,
                audio_format: AudioFormat::Wav,
                wav_bit_depth: WavBitDepth::S24,
                sample_rate_hz: Some(48_000),
                embed_square_cover: false,
                output_root: music_root.clone(),
                output_template: audio_tpl,
                ..Default::default()
            },
        },
        Preset {
            id: "video-compat-1080".to_string(),
            name: tr!(
                "Vídeo compatível 1080p",
                "Compatible video 1080p",
                "Video compatible 1080p"
            ),
            description: tr!(
                "MP4 H.264 + AAC até 1080p. Abre no WhatsApp, Premiere e qualquer TV.",
                "MP4 H.264 + AAC up to 1080p. Opens in WhatsApp, Premiere and any TV.",
                "MP4 H.264 + AAC hasta 1080p. Se abre en WhatsApp, Premiere y cualquier TV."
            ),
            builtin: true,
            spec: DownloadSpec {
                mode: MediaMode::Video,
                video_profile: VideoProfile::Compatible,
                max_height: Some(1080),
                output_root: video_root.clone(),
                output_template: video_tpl.clone(),
                ..Default::default()
            },
        },
        Preset {
            id: "video-max-mkv".to_string(),
            name: tr!(
                "Vídeo máxima qualidade",
                "Maximum-quality video",
                "Video de máxima calidad"
            ),
            description: tr!(
                "MKV mantendo AV1/VP9 + Opus até 4K/8K HDR sem reconverter.",
                "MKV keeping AV1/VP9 + Opus up to 4K/8K HDR, no re-encoding.",
                "MKV que conserva AV1/VP9 + Opus hasta 4K/8K HDR sin recodificar."
            ),
            builtin: true,
            spec: DownloadSpec {
                mode: MediaMode::Video,
                video_profile: VideoProfile::MaxQuality,
                max_height: None,
                output_root: video_root.clone(),
                output_template: video_tpl.clone(),
                ..Default::default()
            },
        },
        Preset {
            id: "video-reels-tiktok".to_string(),
            name: "Reels/TikTok (MP4)".to_string(),
            description: tr!(
                "MP4 pronto para compartilhar rápido.",
                "MP4 ready to share quickly.",
                "MP4 listo para compartir rápido."
            ),
            builtin: true,
            spec: DownloadSpec {
                mode: MediaMode::Video,
                video_profile: VideoProfile::Compatible,
                max_height: Some(1080),
                output_root: video_root.clone(),
                output_template: "{plataforma}\\{canal}\\{titulo} [{id}]".to_string(),
                ..Default::default()
            },
        },
        Preset {
            id: "video-clip-section".to_string(),
            name: tr!("Só o trecho", "Just the clip", "Solo el fragmento"),
            description: tr!(
                "Baixa apenas o intervalo marcado, com corte preciso nos quadros-chave.",
                "Downloads only the marked range, cut precisely on keyframes.",
                "Descarga solo el intervalo marcado, con corte preciso en los fotogramas clave."
            ),
            builtin: true,
            spec: DownloadSpec {
                mode: MediaMode::Video,
                video_profile: VideoProfile::Compatible,
                max_height: Some(1080),
                section_start_s: Some(0.0),
                section_end_s: Some(30.0),
                force_keyframes_at_cuts: true,
                output_root: video_root.clone(),
                output_template: video_tpl,
                ..Default::default()
            },
        },
    ]
}

impl DownloadSpec {
    pub fn format_badge(&self) -> String {
        match self.mode {
            MediaMode::Audio => match self.audio_format {
                AudioFormat::Original => tr!("Áudio original", "Original audio", "Audio original"),
                AudioFormat::Mp3 => "MP3".to_string(),
                AudioFormat::M4a => "M4A".to_string(),
                AudioFormat::Opus => "Opus".to_string(),
                AudioFormat::Flac => "FLAC".to_string(),
                AudioFormat::Alac => "ALAC".to_string(),
                AudioFormat::Wav => "WAV".to_string(),
                AudioFormat::Aiff => "AIFF".to_string(),
            },
            MediaMode::Video => {
                let res = self
                    .max_height
                    .map(|h| format!("{h}p "))
                    .unwrap_or_else(|| tr!("Máx ", "Max ", "Máx "));
                match self.video_profile {
                    VideoProfile::Compatible => format!("{res}MP4"),
                    VideoProfile::MaxQuality => format!("{res}MKV"),
                    VideoProfile::Custom => {
                        format!("{res}{}", self.custom_container.as_str().to_uppercase())
                    }
                }
            }
        }
    }

    pub fn normalize_download(&mut self) {
        if self.mode == MediaMode::Audio {
            self.workshop.mute = false;
            self.workshop.video_reencode = None;
            self.workshop.scale_height = None;
            self.workshop.target_fps = None;
            self.workshop.make_gif = None;
            self.workshop.extract_frame_at_s = None;
            self.workshop.burn_subtitles = false;
            self.workshop.target_bytes = None;
            self.workshop.target_size_mb = None;
        }
    }
}

/// Where a download request comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    Desktop,
    Phone,
}

/// What FFmpeg on this PC can do, as probed by the engine manager.
pub type Capabilities = crate::bins::FfmpegCapabilities;

#[derive(Debug, Clone, Copy)]
pub struct EnqueueContext<'a> {
    pub origin: Origin,
    pub capabilities: &'a Capabilities,
}

/// Why a request can't be queued. `code` is one of `extra_args`, `capability`, `conflict`
/// or `out_of_range`; `message` is the translated sentence for the person.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpecIssue {
    pub code: &'static str,
    pub message: String,
}

impl std::fmt::Display for SpecIssue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl From<SpecIssue> for String {
    fn from(issue: SpecIssue) -> Self {
        issue.message
    }
}

/// The only gate a `DownloadSpec` passes before it enters the queue, for the desktop and the
/// phone alike. It normalizes what has a single meaning and rejects what would fail later.
pub fn normalize_for_enqueue(
    mut spec: DownloadSpec,
    ctx: EnqueueContext,
) -> Result<DownloadSpec, SpecIssue> {
    spec.normalize_download();
    spec.extra_ytdlp_args = spec
        .extra_ytdlp_args
        .iter()
        .map(|a| a.trim().to_string())
        .filter(|a| !a.is_empty())
        .collect();
    crate::args::validate_extra_args(&spec.extra_ytdlp_args).map_err(|message| SpecIssue {
        code: "extra_args",
        message,
    })?;
    if ctx.origin == Origin::Phone {
        // The archive only knows URLs, so it could skip a different format the phone asked for.
        spec.use_download_archive = false;
        // A preset's extras may carry the PC's own headers or logins; the queue already keeps
        // accounts and global extras away from phone jobs.
        spec.extra_ytdlp_args.clear();
    }
    // AIFF is offered without float; the Workshop writes 24-bit for it.
    if spec.audio_format == AudioFormat::Aiff && spec.wav_bit_depth == WavBitDepth::F32 {
        spec.wav_bit_depth = WavBitDepth::S24;
    }
    let ws = &mut spec.workshop;
    if ws.mute {
        ws.loudnorm_lufs = None;
        ws.pitch_semitones = None;
        ws.channels = None;
        ws.fade_in_s = None;
        ws.fade_out_s = None;
    }
    if crate::output::limit(ws).is_some() {
        // A size budget is always met by the two-pass H.264 encoder.
        ws.video_reencode = None;
    }
    if let Some(gif) = &mut ws.make_gif {
        gif.fps = gif.fps.clamp(5, 30);
        gif.width = gif.width.clamp(160, 1080);
    }
    check_values(&spec)?;
    check_capabilities(&spec, ctx.capabilities)?;
    check_combinations(spec)
}

fn out_of_range(field: &str) -> SpecIssue {
    SpecIssue {
        code: "out_of_range",
        message: tr!(
            "O valor de {field} está fora do permitido. Ajuste e tente de novo.",
            "The {field} value is out of range. Adjust it and try again.",
            "El valor de {field} está fuera de lo permitido. Ajústalo e inténtalo de nuevo."
        ),
    }
}

fn in_range<T: PartialOrd>(v: Option<T>, range: std::ops::RangeInclusive<T>) -> bool {
    v.is_none_or(|v| range.contains(&v))
}

fn plain_code(v: &str, max: usize, extra: &[char]) -> bool {
    v.len() <= max
        && v.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_') || extra.contains(&c))
}

const SPONSOR_CATEGORIES: &[&str] = &[
    "sponsor",
    "intro",
    "outro",
    "selfpromo",
    "preview",
    "filler",
    "interaction",
    "music_offtopic",
    "poi_highlight",
];
const TAG_KEYS: &[&str] = &[
    "title",
    "artist",
    "album_artist",
    "album",
    "date",
    "track",
    "genre",
];

fn valid_cut(start: f64, end: f64) -> bool {
    start.is_finite() && end.is_finite() && start >= 0. && end - start >= 0.01
}

fn check_values(s: &DownloadSpec) -> Result<(), SpecIssue> {
    let ws = &s.workshop;
    let finite = |v: Option<f32>| v.is_none_or(f32::is_finite);
    let field = if !finite(ws.speed_factor) || !in_range(ws.speed_factor, 0.25..=3.) {
        Some(tr!("velocidade", "speed", "velocidad"))
    } else if !finite(ws.pitch_semitones) || !in_range(ws.pitch_semitones, -12. ..=12.) {
        Some(tr!("tom", "pitch", "tono"))
    } else if ws
        .loudnorm_lufs
        .is_some_and(|v| ![-14., -16., -23.].iter().any(|t| (v - t).abs() < 0.01))
    {
        Some(tr!("Loudness (LUFS)", "loudness (LUFS)", "Loudness (LUFS)"))
    } else if !in_range(ws.channels, 1..=2) {
        Some(tr!("canais", "channels", "canales"))
    } else if [ws.fade_in_s, ws.fade_out_s]
        .into_iter()
        .any(|v| !finite(v) || !in_range(v, 0. ..=30.))
    {
        Some(tr!(
            "entrada ou saída gradual",
            "fade in or fade out",
            "entrada o salida gradual"
        ))
    } else if !in_range(crate::output::limit(ws), 100_000..=1_000_000_000_000) {
        Some(tr!("limite de tamanho", "size limit", "límite de tamaño"))
    } else if !in_range(ws.scale_height, 144..=4320) {
        Some(tr!("altura", "height", "altura"))
    } else if !in_range(ws.target_fps, 1..=120) {
        Some("FPS".to_string())
    } else if ws
        .extract_frame_at_s
        .is_some_and(|t| !t.is_finite() || t < 0.)
    {
        Some(tr!("quadro", "frame", "fotograma"))
    } else if ws
        .video_reencode
        .as_ref()
        .is_some_and(|r| !matches!(r.codec.as_str(), "" | "h264" | "hevc" | "av1"))
    {
        Some(tr!("codec", "codec", "códec"))
    } else if ws.whisper.as_ref().is_some_and(|w| {
        !matches!(w.model.as_str(), "base" | "small")
            || w.language != "auto"
                && (w.language.is_empty()
                    || w.language.len() > 12
                    || !w
                        .language
                        .bytes()
                        .all(|b| b.is_ascii_alphabetic() || b == b'-'))
    }) {
        Some(tr!(
            "transcrição (Whisper)",
            "transcription (Whisper)",
            "transcripción (Whisper)"
        ))
    } else if s
        .sample_rate_hz
        .is_some_and(|hz| !matches!(hz, 44_100 | 48_000 | 96_000))
    {
        Some(tr!(
            "taxa de amostragem",
            "sample rate",
            "frecuencia de muestreo"
        ))
    } else if s.sponsorblock_categories.len() > SPONSOR_CATEGORIES.len()
        || s.sponsorblock_categories
            .iter()
            .any(|c| !SPONSOR_CATEGORIES.contains(&c.as_str()))
    {
        Some("SponsorBlock".to_string())
    } else if s.subtitle_langs.len() > 16
        || s.subtitle_langs
            .iter()
            .any(|l| l.is_empty() || !plain_code(l, 32, &['.', '*']))
        || s.audio_language
            .as_deref()
            .is_some_and(|l| !plain_code(l, 24, &[]))
        || s.custom_vcodec
            .as_deref()
            .is_some_and(|c| !plain_code(c, 16, &[]))
    {
        Some(tr!("idioma", "language", "idioma"))
    } else if s.section_start_s.is_some() || s.section_end_s.is_some() {
        let start = s.section_start_s.unwrap_or(0.);
        let valid = start.is_finite()
            && start >= 0.
            && s.section_end_s.is_none_or(|end| valid_cut(start, end));
        (!valid).then(|| tr!("trecho", "clip", "fragmento"))
    } else {
        None
    };
    if let Some(field) = field {
        return Err(out_of_range(&field));
    }
    if let Some(e) = &s.edits {
        let text = |v: &str| v.chars().count() <= 512 && !v.chars().any(char::is_control);
        let crop_ok = e
            .crop
            .is_none_or(|[zoom, x, y]| (100..=300).contains(&zoom) && x <= 100 && y <= 100);
        if !(e.join_cuts.is_empty() || (2..=32).contains(&e.join_cuts.len()))
            || e.join_cuts.iter().any(|&[a, b]| !valid_cut(a, b))
        {
            return Err(out_of_range(&tr!("trechos", "clips", "fragmentos")));
        }
        if !crop_ok
            || e.name.chars().count() > 255
            || e.name.contains(['/', '\\'])
            || ![
                &e.name,
                &e.title,
                &e.artist,
                &e.album,
                &e.album_artist,
                &e.year,
                &e.track,
                &e.genre,
            ]
            .iter()
            .all(|v| text(v))
            || e.clear_tags.iter().any(|k| !TAG_KEYS.contains(&k.as_str()))
        {
            return Err(out_of_range(&tr!("metadados", "metadata", "metadatos")));
        }
    }
    // The single GIF rule, when the length is already known from the request.
    if ws.make_gif.is_some() {
        let speed = f64::from(ws.speed_factor.unwrap_or(1.));
        let joined = s
            .edits
            .as_ref()
            .filter(|e| !e.join_cuts.is_empty())
            .map(|e| e.join_cuts.iter().map(|[a, b]| b - a).sum::<f64>());
        let section = s
            .section_end_s
            .map(|end| end - s.section_start_s.unwrap_or(0.));
        if joined
            .or(section)
            .is_some_and(|len| len / speed > crate::output::GIF_MAX_SECONDS + 0.001)
        {
            return Err(out_of_range(&tr!(
                "duração do GIF",
                "GIF length",
                "duración del GIF"
            )));
        }
    }
    Ok(())
}

fn check_capabilities(s: &DownloadSpec, c: &Capabilities) -> Result<(), SpecIssue> {
    let ws = &s.workshop;
    let missing = if ws.pitch_semitones.is_some_and(|v| v.abs() > 0.01) && !c.has_rubberband {
        Some("rubberband")
    } else if ws.loudnorm_lufs.is_some() && !c.has_loudnorm {
        Some("loudnorm")
    } else if s.mode == MediaMode::Audio && ws.trim_silence && !c.has_silenceremove {
        Some("silenceremove")
    } else if ws.burn_subtitles && !c.has_libass {
        Some("libass")
    } else if ws.whisper.is_some() && !c.has_whisper {
        Some("Whisper")
    } else if ws.make_gif.is_some() && !c.has_palettegen {
        Some("palettegen")
    } else {
        None
    };
    match missing {
        Some(filter) => Err(SpecIssue {
            code: "capability",
            message: tr!(
                "O FFmpeg deste computador não tem {filter}. Desative essa opção ou atualize os motores.",
                "This computer's FFmpeg lacks {filter}. Turn that option off or update the engines.",
                "El FFmpeg de este equipo no tiene {filter}. Desactiva esa opción o actualiza los motores."
            ),
        }),
        None => Ok(()),
    }
}

fn check_combinations(s: DownloadSpec) -> Result<DownloadSpec, SpecIssue> {
    let ws = &s.workshop;
    let audio = s.mode == MediaMode::Audio;
    let joined = s.edits.as_ref().is_some_and(|e| !e.join_cuts.is_empty());
    let webm = !audio
        && s.video_profile == VideoProfile::Custom
        && s.custom_container == VideoContainer::Webm;
    let conflict = ws.mute && ws.whisper.is_some()
        || ws.burn_subtitles && s.subtitle_mode == SubtitleMode::Embed
        || joined
            && (audio && s.audio_format == AudioFormat::Original
                || !audio && s.video_profile == VideoProfile::Custom)
        // H.264 and AAC never go into WebM; a size budget is written as MP4.
        || webm
            && crate::output::limit(ws).is_none()
            && (ws.video_reencode.is_some()
                || ws.burn_subtitles
                || ws.target_fps.is_some()
                || ws.scale_height.is_some()
                || ws.speed_factor.is_some_and(|v| (v - 1.).abs() > 0.01)
                || ws.channels.is_some()
                || ws.loudnorm_lufs.is_some()
                || ws.pitch_semitones.is_some_and(|v| v.abs() > 0.01)
                || ws.fade_in_s.is_some_and(|v| v > 0.)
                || ws.fade_out_s.is_some_and(|v| v > 0.));
    if conflict {
        return Err(SpecIssue {
            code: "conflict",
            message: tr!(
                "Essas opções não funcionam juntas. Desative uma delas e tente de novo.",
                "These options don't work together. Turn one of them off and try again.",
                "Estas opciones no funcionan juntas. Desactiva una e inténtalo de nuevo."
            ),
        });
    }
    Ok(s)
}

#[cfg(test)]
mod enqueue_tests {
    use super::*;

    #[test]
    fn the_cpu_switch_of_a_retry_is_no_step_and_turns_the_gpu_off() {
        let off = WorkshopSpec {
            gpu_off: true,
            ..Default::default()
        };
        assert!(!off.has_any_step(MediaMode::Video, AudioFormat::Mp3));
        assert!(!off.is_heavy());
        assert!(!off.prefers_gpu());
        assert!(WorkshopSpec::default().prefers_gpu());
        let recipe_off = WorkshopSpec {
            video_reencode: Some(VideoReencodeSpec {
                prefer_gpu: false,
                ..Default::default()
            }),
            ..Default::default()
        };
        assert!(!recipe_off.prefers_gpu());
        // Older queues have no field; a spec without the switch writes none.
        let json = serde_json::to_value(WorkshopSpec::default()).unwrap();
        assert!(json.get("gpu_off").is_none());
        let back: WorkshopSpec = serde_json::from_value(json).unwrap();
        assert!(!back.gpu_off);
    }

    fn all_caps() -> Capabilities {
        Capabilities {
            has_whisper: true,
            has_rubberband: true,
            has_soxr: true,
            has_libass: true,
            has_loudnorm: true,
            has_silenceremove: true,
            has_palettegen: true,
            ..Default::default()
        }
    }
    fn check(spec: DownloadSpec, caps: &Capabilities) -> Result<DownloadSpec, SpecIssue> {
        normalize_for_enqueue(
            spec,
            EnqueueContext {
                origin: Origin::Desktop,
                capabilities: caps,
            },
        )
    }
    fn video() -> DownloadSpec {
        DownloadSpec {
            output_root: PathBuf::from("out"),
            ..Default::default()
        }
    }
    fn audio(format: AudioFormat) -> DownloadSpec {
        DownloadSpec {
            mode: MediaMode::Audio,
            audio_format: format,
            ..video()
        }
    }

    #[test]
    fn forbidden_extra_arguments_are_refused_before_the_queue() {
        let mut spec = video();
        spec.extra_ytdlp_args = vec!["--exec=calc.exe".into()];
        assert_eq!(check(spec, &all_caps()).unwrap_err().code, "extra_args");
        let mut spec = video();
        spec.extra_ytdlp_args = vec!["  --embed-thumbnail ".into(), " ".into()];
        assert_eq!(
            check(spec, &all_caps()).unwrap().extra_ytdlp_args,
            vec!["--embed-thumbnail".to_string()]
        );
    }

    #[test]
    fn filters_the_engine_lacks_are_refused() {
        let none = Capabilities::default();
        let cases: [fn(&mut WorkshopSpec); 5] = [
            |w| w.pitch_semitones = Some(2.),
            |w| w.loudnorm_lufs = Some(-14.),
            |w| w.burn_subtitles = true,
            |w| {
                w.whisper = Some(WhisperSpec {
                    model: "base".into(),
                    language: "auto".into(),
                })
            },
            |w| {
                w.make_gif = Some(GifSpec {
                    fps: 15,
                    width: 480,
                })
            },
        ];
        for set in cases {
            let mut spec = video();
            set(&mut spec.workshop);
            assert_eq!(check(spec.clone(), &none).unwrap_err().code, "capability");
            assert!(check(spec, &all_caps()).is_ok());
        }
        let mut trim = audio(AudioFormat::Mp3);
        trim.workshop.trim_silence = true;
        assert_eq!(check(trim, &none).unwrap_err().code, "capability");
    }

    #[test]
    fn values_outside_what_the_workshop_supports_are_refused() {
        let caps = all_caps();
        let cases: [fn(&mut DownloadSpec); 12] = [
            |s| s.workshop.speed_factor = Some(10.),
            |s| s.workshop.speed_factor = Some(f32::NAN),
            |s| s.workshop.loudnorm_lufs = Some(-20.),
            |s| s.workshop.pitch_semitones = Some(13.),
            |s| s.workshop.channels = Some(6),
            |s| s.workshop.fade_in_s = Some(-1.),
            |s| s.workshop.target_bytes = Some(10),
            |s| s.workshop.scale_height = Some(100_000),
            |s| s.sample_rate_hz = Some(12345),
            |s| s.sponsorblock_categories = vec!["sponsor,intro".into()],
            |s| s.subtitle_langs = vec!["pt;rm".into()],
            |s| {
                s.section_start_s = Some(30.);
                s.section_end_s = Some(10.);
            },
        ];
        for (i, set) in cases.into_iter().enumerate() {
            let mut spec = video();
            set(&mut spec);
            assert_eq!(
                check(spec, &caps).map(|_| ()).unwrap_err().code,
                "out_of_range",
                "case {i}"
            );
        }
    }

    #[test]
    fn combinations_that_fail_in_the_workshop_are_refused() {
        let caps = all_caps();
        let mut muted_speech = video();
        muted_speech.workshop.mute = true;
        muted_speech.workshop.whisper = Some(WhisperSpec {
            model: "base".into(),
            language: "auto".into(),
        });
        let mut webm = video();
        webm.video_profile = VideoProfile::Custom;
        webm.custom_container = VideoContainer::Webm;
        webm.workshop.scale_height = Some(720);
        let mut joined_original = audio(AudioFormat::Original);
        joined_original.edits = Some(crate::studio::Edits {
            join_cuts: vec![[0., 5.], [10., 15.]],
            name: "Mix".into(),
            ..Default::default()
        });
        let mut burn_embedded = video();
        burn_embedded.workshop.burn_subtitles = true;
        burn_embedded.subtitle_mode = SubtitleMode::Embed;
        for spec in [muted_speech, webm, joined_original, burn_embedded] {
            assert_eq!(check(spec, &caps).unwrap_err().code, "conflict");
        }
    }

    #[test]
    fn one_meaning_per_request_for_both_origins() {
        let caps = all_caps();
        let mut aiff = audio(AudioFormat::Aiff);
        aiff.wav_bit_depth = WavBitDepth::F32;
        aiff.workshop.make_gif = Some(GifSpec {
            fps: 15,
            width: 480,
        });
        let aiff = check(aiff, &caps).unwrap();
        // AIFF has no float option; audio drops video steps.
        assert_eq!(aiff.wav_bit_depth, WavBitDepth::S24);
        assert!(aiff.workshop.make_gif.is_none());

        let mut muted = video();
        muted.workshop.mute = true;
        muted.workshop.loudnorm_lufs = Some(-14.);
        muted.workshop.target_bytes = Some(10_000_000);
        muted.workshop.video_reencode = Some(VideoReencodeSpec {
            codec: "hevc".into(),
            quality: ReencodeQuality::High,
            prefer_gpu: true,
        });
        let muted = check(muted, &caps).unwrap();
        // A silent file has no loudness, and a size limit always encodes H.264.
        assert!(muted.workshop.loudnorm_lufs.is_none());
        assert!(muted.workshop.video_reencode.is_none());

        let mut archived = video();
        archived.use_download_archive = true;
        archived.extra_ytdlp_args = vec!["--embed-thumbnail".into()];
        let phone = normalize_for_enqueue(
            archived.clone(),
            EnqueueContext {
                origin: Origin::Phone,
                capabilities: &caps,
            },
        )
        .unwrap();
        assert!(!phone.use_download_archive);
        // Phone jobs never run with the PC's own arguments (accounts and globals are cleared too).
        assert!(phone.extra_ytdlp_args.is_empty());
        let desktop = check(archived, &caps).unwrap();
        assert!(desktop.use_download_archive && desktop.extra_ytdlp_args.len() == 1);
    }

    #[test]
    fn an_out_of_range_message_names_the_field_in_the_app_language() {
        use crate::i18n::{set, Lang};
        let mut speed = video();
        speed.workshop.speed_factor = Some(10.);
        let mut fade = video();
        fade.workshop.fade_in_s = Some(-1.);
        for (lang, word, english) in [
            (Lang::Pt, "velocidade", true),
            (Lang::Es, "velocidad", true),
            (Lang::En, "speed", false),
        ] {
            set(lang);
            let message = check(speed.clone(), &all_caps()).unwrap_err().message;
            assert!(message.contains(word), "{message}");
            assert!(!english || !message.contains("speed"), "{message}");
        }
        set(Lang::Pt);
        let message = check(fade, &all_caps()).unwrap_err().message;
        assert!(
            message.contains("gradual") && !message.contains("fade"),
            "{message}"
        );
    }

    #[test]
    fn a_gif_follows_the_single_duration_rule_when_the_length_is_known() {
        let caps = all_caps();
        let mut spec = video();
        spec.workshop.make_gif = Some(GifSpec {
            fps: 15,
            width: 480,
        });
        spec.section_start_s = Some(0.);
        spec.section_end_s = Some(crate::output::GIF_MAX_SECONDS + 1.);
        assert_eq!(check(spec.clone(), &caps).unwrap_err().code, "out_of_range");
        // Twice the speed halves the length.
        spec.workshop.speed_factor = Some(2.);
        assert!(check(spec, &caps).is_ok());
    }

    #[test]
    fn every_builtin_preset_passes_the_gate() {
        let root = PathBuf::from("out");
        for p in builtin_presets(&root, &root) {
            assert!(check(p.spec, &Capabilities::default()).is_ok(), "{}", p.id);
        }
    }
}

#[test]
fn switching_to_audio_drops_both_video_budgets() {
    let root = std::path::PathBuf::new();
    let mut s = builtin_presets(&root, &root)
        .into_iter()
        .find(|p| p.spec.mode == MediaMode::Audio)
        .unwrap()
        .spec;
    s.workshop.target_bytes = Some(1000000);
    s.workshop.target_size_mb = Some(42.);
    s.normalize_download();
    assert!(s.workshop.target_bytes.is_none() && s.workshop.target_size_mb.is_none());
}
