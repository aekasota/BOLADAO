use crate::bins::{BinManager, FfmpegCapabilities};
use crate::classify::MediaMode;
use crate::paths::app_local_dir;
use crate::spec::{
    AudioFormat, DownloadSpec, Mp3Quality, ReencodeQuality, WavBitDepth, WorkshopSpec,
};
use crate::winproc::{run_hidden_output, spawn_in_job, JobGroup, ProcessPriority};
use futures_util::StreamExt;
use serde::Deserialize;
use std::ffi::OsString;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use tokio::io::{AsyncBufReadExt, BufReader};

pub fn whisper_models_dir() -> PathBuf {
    let dir = app_local_dir().join("models");
    let _ = fs::create_dir_all(&dir);
    dir
}

/// Quotes a path as a filter option value (`C:\a\it's.srt` -> `'C\:/a/it\'\''s.srt'`).
/// FFmpeg reads it twice: the option parser takes `\` escapes, then the graph parser takes
/// quotes, inside which a backslash does not escape `'`.
pub fn escape_ffmpeg_filter_path(p: &Path) -> String {
    let raw = p.to_string_lossy();
    #[cfg(windows)]
    let raw = raw.replace('\\', "/");
    let mut value = String::with_capacity(raw.len() + 8);
    for c in raw.chars() {
        if matches!(c, '\\' | '\'' | ':' | '=') {
            value.push('\\');
        }
        value.push(c);
    }
    format!("'{}'", value.replace('\'', r"'\''"))
}

/// Probes duration in seconds of a local media file via `ffprobe`.
pub async fn probe_duration_seconds(ffprobe_exe: &Path, input: &Path) -> Option<f64> {
    let args = vec![
        OsString::from("-v"),
        OsString::from("error"),
        OsString::from("-show_entries"),
        OsString::from("format=duration"),
        OsString::from("-of"),
        OsString::from("default=noprint_wrappers=1:nokey=1"),
        input.as_os_str().to_os_string(),
    ];
    let (code, stdout, _) = run_hidden_output(ffprobe_exe, &args, ProcessPriority::Normal)
        .await
        .ok()?;
    if code != 0 {
        return None;
    }
    stdout.trim().parse::<f64>().ok()
}

/// Runs an FFmpeg command inside the job's `JobGroup` and parses `-progress pipe:1` (`out_time_us`)
/// to report real `0.0 ..= 1.0` stage progress.
pub async fn run_ffmpeg_with_progress<F: FnMut(f64)>(
    job_group: &JobGroup,
    ffmpeg_exe: &Path,
    args_without_progress: &[OsString],
    duration_s: Option<f64>,
    priority: ProcessPriority,
    on_progress: F,
) -> Result<String, String> {
    run_ffmpeg_at(
        None,
        job_group,
        ffmpeg_exe,
        args_without_progress,
        duration_s,
        priority,
        on_progress,
    )
    .await
}

// Whisper.cpp opens the model via a narrow pathname on Windows. Keep both names
// relative to the child process, never changing the app's working directory.
pub(crate) struct SpeechFiles {
    pub root: PathBuf,
    pub filter: String,
    temp: PathBuf,
}
impl SpeechFiles {
    pub fn new(model: &Path, lang: &str) -> Result<Self, String> {
        if lang.is_empty()
            || lang.len() > 12
            || !lang.bytes().all(|v| v.is_ascii_alphabetic() || v == b'-')
        {
            return Err("language".into());
        }
        let root = model.parent().ok_or("model")?.to_owned();
        let name = model.file_name().and_then(|n| n.to_str()).ok_or("model")?;
        if !matches!(name, "ggml-base.bin" | "ggml-small.bin") {
            return Err("model".into());
        }
        let output = format!("{}.srt", uuid::Uuid::new_v4());
        let temp = root.join(&output);
        Ok(Self{root,temp,filter:format!("aresample=16000,whisper=model={name}:language={lang}:format=srt:destination={output}:use_gpu=0")})
    }
    /// Writes the captions next to `dest` without replacing a file that is already there, such
    /// as the SRT of an earlier attempt: `Name.srt`, then `Name (2).srt`. Returns the path used.
    pub fn save(&self, dest: &Path) -> Result<PathBuf, String> {
        let stem = dest.file_stem().ok_or("SRT")?.to_string_lossy();
        for n in 1..100 {
            let path = if n == 1 {
                dest.to_owned()
            } else {
                dest.with_file_name(format!("{stem} ({n}).srt"))
            };
            let mut output = match fs::File::create_new(&path) {
                Ok(f) => f,
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(_) => return Err("SRT".into()),
            };
            let written = fs::File::open(&self.temp)
                .and_then(|mut input| std::io::copy(&mut input, &mut output))
                .and_then(|_| output.sync_all());
            if written.is_err() {
                drop(output);
                let _ = fs::remove_file(&path);
                return Err("SRT".into());
            }
            return Ok(path);
        }
        Err("SRT".into())
    }
}

/// Files a Workshop run creates besides its outputs. Dropped without `finish` (the run
/// failed), it removes them, so a retained original stands alone.
#[derive(Default)]
struct Scratch {
    files: Vec<PathBuf>,
}
impl Scratch {
    /// Call before the file is written. A file that was already there is not this run's.
    fn track(&mut self, path: &Path) {
        if !path.exists() && !self.files.iter().any(|f| f == path) {
            self.files.push(path.to_owned());
        }
    }
    fn finish(mut self, outputs: &[PathBuf]) {
        self.files.retain(|f| !outputs.contains(f));
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        for f in &self.files {
            let _ = fs::remove_file(f);
        }
    }
}
/// Puts a derived file (GIF, PNG frame) rendered at `tmp` in place of `dest`.
/// The person's collision rule decides: Keep both takes the next free name (" (1)"…), Skip
/// keeps what is there, and only Overwrite replaces it. The temporary file always goes.
fn place_derived(
    tmp: &Path,
    dest: &Path,
    policy: crate::paths::CollisionPolicy,
) -> Result<Option<PathBuf>, String> {
    use crate::paths::CollisionPolicy;
    let result = (|| match policy {
        CollisionPolicy::Overwrite => fs::rename(tmp, dest)
            .map(|_| Some(dest.to_owned()))
            .map_err(|e| e.to_string()),
        CollisionPolicy::Skip if dest.exists() => Ok(None),
        _ => {
            let dir = dest.parent().ok_or("folder")?;
            let name = dest
                .file_name()
                .ok_or("name")?
                .to_string_lossy()
                .into_owned();
            let (stem, ext) = name.rsplit_once('.').unwrap_or((name.as_str(), ""));
            crate::studio::publish(tmp, dir, stem, ext).map(Some)
        }
    })();
    let _ = fs::remove_file(tmp);
    result
}

/// The processed file at `tmp` takes the place of the download `current` as `out`. Returns the
/// file the job now has.
fn take_place(
    tmp: &Path,
    current: &Path,
    out: &Path,
    policy: crate::paths::CollisionPolicy,
) -> Result<PathBuf, String> {
    // The download itself (also `X.MP4` against `X.mp4` on Windows): the result replaces the
    // job's own file. Otherwise the name is taken without replacing anything, and a file that is
    // already there, or appears meanwhile, goes to the collision rule.
    let own = current == out || out.exists() && crate::studio::same_file(current, out);
    let placed = if own {
        fs::rename(tmp, out).map_err(|e| e.to_string())?;
        Some(out.to_owned())
    } else {
        match crate::paths::publish_exclusive(tmp, out) {
            Ok(()) => {
                let _ = fs::remove_file(tmp);
                Some(out.to_owned())
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                place_derived(tmp, out, policy)?
            }
            Err(e) => return Err(e.to_string()),
        }
    };
    match placed {
        Some(placed) => {
            if !own {
                let _ = fs::remove_file(current);
            }
            Ok(placed)
        }
        // Skip: the existing file stays and the job keeps its download as it is.
        None => Ok(current.to_owned()),
    }
}

/// The GIF palette, under a name of its own.
fn palette_path(current: &Path) -> PathBuf {
    current.with_extension(format!("ws_palette_{}.png", uuid::Uuid::new_v4().simple()))
}

/// A Workshop intermediate left by an interrupted run: never an output to keep.
pub fn is_intermediate(path: &Path) -> bool {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    name.contains(".ws_tmp.")
        || name.contains(".ws_vid.")
        || name.contains(".ws_gif_")
        || name.contains(".ws_frame_")
        || name.contains(".ws_palette_")
        || name.contains(".passlog")
        || name.ends_with(".palette.png")
}

/// Input of both GIF passes: a GIF covers at most the single length rule.
fn gif_input(source: &Path) -> Vec<OsString> {
    vec![
        "-t".into(),
        crate::output::GIF_MAX_SECONDS.to_string().into(),
        "-i".into(),
        source.as_os_str().to_os_string(),
    ]
}
impl Drop for SpeechFiles {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.temp);
    }
}
pub(crate) async fn run_ffmpeg_at<F>(
    cwd: Option<&Path>,
    job_group: &JobGroup,
    ffmpeg_exe: &Path,
    args_without_progress: &[OsString],
    duration_s: Option<f64>,
    priority: ProcessPriority,
    on_progress: F,
) -> Result<String, String>
where
    F: FnMut(f64),
{
    run_measured(
        cwd,
        job_group,
        ffmpeg_exe,
        args_without_progress,
        duration_s,
        priority,
        on_progress,
    )
    .await
    .map(|v| v.0)
}

/// Video the processor encodes keeps every core for minutes, so it gives way to the other programs.
/// Any other step (copying streams, sound, the GPU) is short work someone is waiting for: below
/// normal, a busy processor holds a tenth of a second of it for half a minute. Game Mode's idle
/// stays idle.
fn step_priority(asked: ProcessPriority, args: &[OsString]) -> ProcessPriority {
    let on_cpu = args.iter().any(|a| {
        ["libx264", "libx265", "libsvtav1", "libvpx-vp9"]
            .iter()
            .any(|encoder| a == encoder)
    });
    if asked == ProcessPriority::BelowNormal && !on_cpu {
        ProcessPriority::Normal
    } else {
        asked
    }
}

pub(crate) async fn run_measured<F>(
    cwd: Option<&Path>,
    job_group: &JobGroup,
    ffmpeg_exe: &Path,
    args_without_progress: &[OsString],
    duration_s: Option<f64>,
    priority: ProcessPriority,
    mut on_progress: F,
) -> Result<(String, f64), String>
where
    F: FnMut(f64),
{
    let mut full_args = vec![
        OsString::from("-hide_banner"),
        OsString::from("-y"),
        OsString::from("-nostats"),
        OsString::from("-progress"),
        OsString::from("pipe:1"),
    ];
    full_args.extend_from_slice(args_without_progress);
    let priority = step_priority(priority, args_without_progress);

    let mut child =
        spawn_in_job(job_group, ffmpeg_exe, &full_args, priority, cwd).map_err(|e| {
            tr!(
                "Falha ao iniciar o FFmpeg: {e}",
                "Couldn't start FFmpeg: {e}",
                "No se pudo iniciar FFmpeg: {e}"
            )
        })?;

    let (Some(stdout), Some(stderr)) = (child.stdout.take(), child.stderr.take()) else {
        let _ = child.start_kill();
        return Err("FFmpeg retornou erro (-1): stdio".into());
    };

    let stderr_handle = tokio::spawn(async move {
        let mut lines = BufReader::new(stderr).lines();
        let mut collected = Vec::new();
        while let Ok(Some(line)) = lines.next_line().await {
            collected.push(line);
            if collected.len() > 200 {
                collected.remove(0);
            }
        }
        collected.join("\n")
    });

    let mut out_lines = BufReader::new(stdout).lines();
    let total_us = duration_s.filter(|&d| d > 0.1).map(|d| d * 1_000_000.0);

    let mut seconds = 0.;
    while let Ok(Some(line)) = out_lines.next_line().await {
        if let Some(val) = line
            .strip_prefix("out_time_us=")
            .or_else(|| line.strip_prefix("out_time_ms="))
        {
            if let (Some(tot), Ok(cur)) = (total_us, val.trim().parse::<f64>()) {
                if cur >= 0.0 {
                    seconds = cur / 1000000.;
                    on_progress((cur / tot).clamp(0.0, 0.99));
                }
            }
        } else if line.trim() == "progress=end" {
            on_progress(1.0);
        }
    }

    let status = child.wait().await.map_err(|e| {
        tr!(
            "Erro ao aguardar o FFmpeg: {e}",
            "Error waiting for FFmpeg: {e}",
            "Error al esperar a FFmpeg: {e}"
        )
    })?;
    let stderr_text = stderr_handle.await.unwrap_or_default();

    if !status.success() {
        return Err(format!(
            "FFmpeg retornou erro ({}): {stderr_text}",
            status.code().unwrap_or(-1)
        ));
    }
    Ok((stderr_text, seconds))
}

/// Builds chained `atempo` filters for arbitrary speed factors (`atempo` supports `0.5..=2.0` per stage).
fn build_atempo_chain(mut factor: f32) -> Vec<String> {
    let mut stages = Vec::new();
    while factor > 2.0 {
        stages.push("atempo=2.0".to_string());
        factor /= 2.0;
    }
    while factor < 0.5 {
        stages.push("atempo=0.5".to_string());
        factor /= 0.5;
    }
    if (factor - 1.0).abs() > 0.005 {
        stages.push(format!("atempo={factor:.4}"));
    }
    stages
}

#[derive(Debug, Deserialize)]
struct LoudnormMeasurement {
    input_i: String,
    input_tp: String,
    input_lra: String,
    input_thresh: String,
    target_offset: String,
}

async fn measure_loudnorm_first_pass(
    job_group: &JobGroup,
    ffmpeg_exe: &Path,
    input: &Path,
    target_lufs: f32,
    edits: &[String],
    priority: ProcessPriority,
) -> Result<LoudnormMeasurement, String> {
    let mut filters = edits.to_vec();
    filters.push(format!(
        "loudnorm=I={target_lufs:.1}:TP=-1.0:LRA=11:print_format=json"
    ));
    let filter = filters.join(",");
    let args = vec![
        OsString::from("-hide_banner"),
        OsString::from("-nostats"),
        OsString::from("-i"),
        input.as_os_str().to_os_string(),
        OsString::from("-vn"),
        OsString::from("-af"),
        OsString::from(filter),
        OsString::from("-f"),
        OsString::from("null"),
        OsString::from("-"),
    ];
    let priority = step_priority(priority, &args);
    let child = spawn_in_job(job_group, ffmpeg_exe, &args, priority, None).map_err(|e| {
        tr!(
            "Falha ao medir o loudnorm: {e}",
            "Couldn't measure loudnorm: {e}",
            "No se pudo medir loudnorm: {e}"
        )
    })?;
    let out = child.wait_with_output().await.map_err(|e| {
        tr!(
            "Erro no loudnorm 1ª passada: {e}",
            "Error in the loudnorm 1st pass: {e}",
            "Error en la 1.ª pasada de loudnorm: {e}"
        )
    })?;
    let stderr = String::from_utf8_lossy(&out.stderr);

    // Extract the JSON object at the end of loudnorm output
    let start = stderr.rfind('{').ok_or_else(|| {
        tr!(
            "JSON de medição loudnorm não encontrado.",
            "loudnorm measurement JSON not found.",
            "No se encontró el JSON de medición de loudnorm."
        )
    })?;
    let end = stderr.rfind('}').ok_or_else(|| {
        tr!(
            "JSON de medição loudnorm incompleto.",
            "Incomplete loudnorm measurement JSON.",
            "JSON de medición de loudnorm incompleto."
        )
    })?;
    serde_json::from_str::<LoudnormMeasurement>(stderr.get(start..=end).ok_or_else(|| {
        tr!(
            "Medição inválida.",
            "Invalid measurement.",
            "Medición no válida."
        )
    })?)
    .map_err(|e| {
        tr!(
            "Falha ao ler a medição do loudnorm: {e}",
            "Couldn't read the loudnorm measurement: {e}",
            "No se pudo leer la medición de loudnorm: {e}"
        )
    })
}

fn model_identity(name: &str) -> (u64, &'static str) {
    if name == "small" {
        (
            487601967,
            "1be3a9b2063867b937e64e2ec7483364a79917e157fa98c5d94b5c1fffea987b",
        )
    } else {
        (
            147951465,
            "60ed5bc3dd14eea856493d334349b405782ddcaf0028d4b5df4088345fba2efe",
        )
    }
}
fn check_model(path: &Path, name: &str) -> bool {
    use sha2::{Digest, Sha256};
    let (n, hash) = model_identity(name);
    if !fs::symlink_metadata(path).is_ok_and(|m| m.is_file() && m.len() == n) {
        return false;
    }
    let Ok(mut file) = fs::File::open(path) else {
        return false;
    };
    let mut digest = Sha256::new();
    std::io::copy(&mut file, &mut digest).is_ok() && hex::encode(digest.finalize()) == hash
}
#[tauri::command]
pub async fn speech_model(
    state: tauri::State<'_, crate::ipc::AppState>,
    model: String,
    action: String,
) -> Result<bool, String> {
    if !matches!(model.as_str(), "base" | "small") {
        return Err("model".into());
    }
    let path = whisper_models_dir().join(format!("ggml-{model}.bin"));
    match action.as_str() {
        "install" => {
            ensure_whisper_model(&model, |_, _| {}).await?;
            Ok(true)
        }
        "remove" if !state.queue.has_active_jobs() && !state.mobile.busy() => {
            fs::remove_file(path).map_err(|_| "file")?;
            Ok(false)
        }
        "status" => Ok(path.is_file()),
        _ => Err("busy".into()),
    }
}
/// Ensures the requested Whisper GGML model (`base` or `small`) exists locally, downloading on demand with progress.
pub(crate) async fn ensure_whisper_model<F>(
    model_name: &str,
    mut on_progress: F,
) -> Result<PathBuf, String>
where
    F: FnMut(&str, f64),
{
    static MODEL_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _permit = MODEL_LOCK.lock().await;
    let clean = match model_name {
        "small" => "small",
        _ => "base",
    };
    let filename = format!("ggml-{clean}.bin");
    let dest = whisper_models_dir().join(&filename);
    let (length, hash) = model_identity(clean);
    if dest.is_file() {
        let candidate = dest.clone();
        if tokio::task::spawn_blocking(move || check_model(&candidate, clean))
            .await
            .unwrap_or(false)
        {
            return Ok(dest);
        }
        return Err(tr!(
            "Modelo corrompido. Remova-o em Ajustes e instale de novo.",
            "Damaged model. Remove it in Settings and reinstall.",
            "Modelo dañado. Elimínalo en Ajustes e instálalo de nuevo."
        ));
    }
    if crate::paths::free_disk_bytes(&whisper_models_dir()).is_none_or(|n| n < length + 268435456) {
        return Err("Whisper · disk".into());
    }
    use sha2::{Digest, Sha256};
    let mut digest = Sha256::new();

    let url = format!(
        "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/{filename}?download=true"
    );
    let tmp = dest.with_extension("bin.part");
    on_progress(
        &tr!(
            "Baixando o modelo Whisper ({clean})…",
            "Downloading the Whisper model ({clean})…",
            "Descargando el modelo Whisper ({clean})…"
        ),
        0.0,
    );

    let client = reqwest::Client::builder()
        .user_agent("Boladao-Desktop/1.0")
        .build()
        .map_err(|e| e.to_string())?;
    let resp = client
        .get(&url)
        .send()
        .await
        .map_err(|e| {
            tr!(
                "Erro ao baixar o modelo Whisper: {e}",
                "Error downloading the Whisper model: {e}",
                "Error al descargar el modelo Whisper: {e}"
            )
        })?
        .error_for_status()
        .map_err(|e| {
            tr!(
                "O servidor de modelos respondeu com erro: {e}",
                "The model server returned an error: {e}",
                "El servidor de modelos devolvió un error: {e}"
            )
        })?;

    let total = resp.content_length().unwrap_or(148 * 1024 * 1024);
    let mut file = fs::File::create(&tmp).map_err(|e| {
        tr!(
            "Erro ao criar {filename}: {e}",
            "Error creating {filename}: {e}",
            "Error al crear {filename}: {e}"
        )
    })?;
    let mut stream = resp.bytes_stream();
    let mut downloaded = 0u64;

    while let Some(chunk_res) = stream.next().await {
        let chunk = chunk_res.map_err(|e| {
            tr!(
                "Download do modelo interrompido: {e}",
                "Model download interrupted: {e}",
                "Descarga del modelo interrumpida: {e}"
            )
        })?;
        if downloaded + chunk.len() as u64 > length {
            return Err("Whisper · size".into());
        }
        digest.update(&chunk);
        file.write_all(&chunk).map_err(|e| e.to_string())?;
        downloaded += chunk.len() as u64;
        on_progress(
            &tr!(
                "Baixando o modelo Whisper ({clean})…",
                "Downloading the Whisper model ({clean})…",
                "Descargando el modelo Whisper ({clean})…"
            ),
            (downloaded as f64 / total as f64).clamp(0.0, 0.99),
        );
    }
    file.flush().map_err(|e| e.to_string())?;
    drop(file);
    if downloaded != length || hex::encode(digest.finalize()) != hash {
        let _ = fs::remove_file(&tmp);
        return Err("Whisper · SHA-256".into());
    }
    fs::rename(&tmp, &dest).map_err(|e| {
        tr!(
            "Erro ao salvar o modelo Whisper: {e}",
            "Error saving the Whisper model: {e}",
            "Error al guardar el modelo Whisper: {e}"
        )
    })?;
    Ok(dest)
}

/// The video encoder the Workshop uses for this download, when it encodes the picture: the
/// app's single policy, with two passes to a size on the CPU (`CpuReason::SizeLimit`).
pub fn workshop_encoder(
    spec: &DownloadSpec,
    caps: &FfmpegCapabilities,
) -> Option<crate::studio::EncoderChoice> {
    let ws = &spec.workshop;
    if spec.mode != MediaMode::Video {
        return None;
    }
    if crate::output::limit(ws).is_some() {
        return Some(crate::studio::size_limited("h264", caps));
    }
    // The same filters `video_filter_chain` writes: any of them recodes the picture.
    let filters = ws.scale_height.is_some()
        || ws.target_fps.is_some()
        || active_speed(ws).is_some()
        || (ws.burn_subtitles && caps.has_libass);
    if !filters && ws.video_reencode.is_none() {
        return None;
    }
    let family = ws
        .video_reencode
        .as_ref()
        .map(|r| r.codec.as_str())
        .filter(|c| !c.is_empty())
        .unwrap_or("h264");
    Some(crate::studio::video_encoder_for(
        family,
        ws.prefers_gpu(),
        caps,
    ))
}

pub(crate) fn append_quality_flags(args: &mut Vec<OsString>, encoder: &str, q: ReencodeQuality) {
    let (cq_or_crf, preset) = match q {
        ReencodeQuality::High => ("19", "slow"),
        ReencodeQuality::Medium => ("23", "medium"),
        ReencodeQuality::Small => ("28", "fast"),
    };
    if encoder.ends_with("_videotoolbox") {
        // VideoToolbox has no constant-quality mode on Intel Macs: a target bitrate works on all.
        let bitrate = match q {
            ReencodeQuality::High => "12M",
            ReencodeQuality::Medium => "7M",
            ReencodeQuality::Small => "3M",
        };
        args.push(OsString::from("-b:v"));
        args.push(OsString::from(bitrate));
    } else if encoder.contains("nvenc") {
        args.push(OsString::from("-cq"));
        args.push(OsString::from(cq_or_crf));
        args.push(OsString::from("-preset"));
        args.push(OsString::from("p5"));
    } else if encoder.contains("qsv") {
        args.push(OsString::from("-global_quality"));
        args.push(OsString::from(cq_or_crf));
    } else if encoder.contains("amf") {
        args.push(OsString::from("-rc"));
        args.push(OsString::from("cqp"));
        args.push(OsString::from("-qp_i"));
        args.push(OsString::from(cq_or_crf));
        args.push(OsString::from("-qp_p"));
        args.push(OsString::from(cq_or_crf));
    } else if encoder == "libsvtav1" {
        let av1_crf = match q {
            ReencodeQuality::High => "26",
            ReencodeQuality::Medium => "32",
            ReencodeQuality::Small => "38",
        };
        args.push(OsString::from("-crf"));
        args.push(OsString::from(av1_crf));
        args.push(OsString::from("-preset"));
        args.push(OsString::from("8"));
    } else {
        args.push(OsString::from("-crf"));
        args.push(OsString::from(cq_or_crf));
        args.push(OsString::from("-preset"));
        args.push(OsString::from(preset));
    }
}

pub(crate) const TRIM_SILENCE_FILTER: &str = "silenceremove=start_periods=1:start_duration=0.05:start_silence=0.05:start_threshold=-50dB,areverse,silenceremove=start_periods=1:start_duration=0.05:start_silence=0.05:start_threshold=-50dB,areverse";
const OPUS_CODEC: [&str; 4] = ["-c:a", "libopus", "-b:a", "160k"];
const AAC_CODEC: [&str; 4] = ["-c:a", "aac", "-b:a", "256k"];

/// Speed factor, when it really changes the tempo.
fn active_speed(ws: &WorkshopSpec) -> Option<f32> {
    ws.speed_factor.filter(|&v| (v - 1.0).abs() > 0.01)
}

/// Audio filters shared by the audio and video chains, in the order they run. Loudness
/// normalization goes after them, once its measuring pass is done. Silence trimming is audio
/// only: cutting just the soundtrack of a video would pull it out of sync with the picture.
fn audio_filter_chain(
    ws: &WorkshopSpec,
    caps: &FfmpegCapabilities,
    mode: MediaMode,
    duration_s: Option<f64>,
) -> Vec<String> {
    let mut af = Vec::new();
    if mode == MediaMode::Audio && ws.trim_silence && caps.has_silenceremove {
        af.push(TRIM_SILENCE_FILTER.to_string());
    }
    if let Some(semi) = ws.pitch_semitones.filter(|&v| v.abs() > 0.01) {
        if caps.has_rubberband {
            let ratio = 2.0_f32.powf(semi / 12.0);
            af.push(format!("rubberband=pitch={ratio:.6}"));
        }
    }
    let speed = active_speed(ws);
    if let Some(spd) = speed {
        af.extend(build_atempo_chain(spd));
    }
    if let Some(fi) = ws.fade_in_s.filter(|&v| v > 0.0) {
        af.push(format!("afade=t=in:st=0:d={fi:.2}"));
    }
    if let (Some(fo), Some(dur)) = (ws.fade_out_s.filter(|&v| v > 0.0), duration_s) {
        // The fade runs after the speed change, on the shortened (or stretched) timeline.
        let out_dur = dur / f64::from(speed.unwrap_or(1.0));
        let st = (out_dur - fo as f64).max(0.0);
        af.push(format!("afade=t=out:st={st:.2}:d={fo:.2}"));
    }
    af
}

/// Video filters in the order they run: subtitles are burned on the original timeline, the
/// speed change follows (the same factor as the audio `atempo`), and the frame rate comes last.
fn video_filter_chain(ws: &WorkshopSpec, burn_srt: Option<&Path>) -> Vec<String> {
    let mut vf = Vec::new();
    if let Some(h) = ws.scale_height {
        vf.push(format!("scale=-2:{h}:flags=lanczos"));
    }
    if let Some(srt) = burn_srt {
        vf.push(format!("subtitles={}", escape_ffmpeg_filter_path(srt)));
    }
    if let Some(spd) = active_speed(ws) {
        vf.push(format!("setpts=PTS/{spd:.4}"));
    }
    if let Some(fps) = ws.target_fps {
        vf.push(format!("fps={fps}"));
    }
    vf
}

/// AAC soundtrack arguments for the video chain, with its filters and channel count.
fn aac_soundtrack_args(af: &[String], channels: Option<u8>, bitrate: &str) -> Vec<OsString> {
    let mut args = Vec::new();
    if !af.is_empty() {
        args.push(OsString::from("-af"));
        args.push(OsString::from(af.join(",")));
    }
    if let Some(ch) = channels {
        args.push(OsString::from("-ac"));
        args.push(OsString::from(ch.clamp(1, 2).to_string()));
    }
    args.extend(["-c:a", "aac", "-b:a", bitrate].map(OsString::from));
    args
}

fn mp3_codec(quality: Mp3Quality) -> Vec<&'static str> {
    match quality {
        Mp3Quality::V0 => vec!["-c:a", "libmp3lame", "-q:a", "0"],
        Mp3Quality::Cbr320 => vec!["-c:a", "libmp3lame", "-b:a", "320k"],
    }
}

fn pcm_le(depth: WavBitDepth) -> &'static str {
    match depth {
        WavBitDepth::S16 => "pcm_s16le",
        WavBitDepth::S24 => "pcm_s24le",
        WavBitDepth::F32 => "pcm_f32le",
    }
}

fn pcm_be(depth: WavBitDepth) -> &'static str {
    match depth {
        WavBitDepth::S16 => "pcm_s16be",
        WavBitDepth::S24 | WavBitDepth::F32 => "pcm_s24be",
    }
}

/// Extension and FFmpeg codec arguments for the audio chain's output. "Original" keeps the
/// downloaded container and takes a codec it accepts: Opus does not fit in `.mp3`, `.m4a` or `.flac`.
fn audio_encoding(spec: &DownloadSpec, current_ext: &str) -> (String, Vec<&'static str>) {
    match spec.audio_format {
        AudioFormat::Wav => ("wav".into(), vec!["-c:a", pcm_le(spec.wav_bit_depth)]),
        AudioFormat::Aiff => (
            "aiff".into(),
            vec!["-c:a", pcm_be(spec.wav_bit_depth), "-write_id3v2", "1"],
        ),
        AudioFormat::Flac => ("flac".into(), vec!["-c:a", "flac"]),
        AudioFormat::Alac => ("m4a".into(), vec!["-c:a", "alac"]),
        AudioFormat::Mp3 => ("mp3".into(), mp3_codec(spec.mp3_quality)),
        AudioFormat::M4a => ("m4a".into(), AAC_CODEC.to_vec()),
        AudioFormat::Opus => ("opus".into(), OPUS_CODEC.to_vec()),
        AudioFormat::Original => {
            let codec = match current_ext.to_ascii_lowercase().as_str() {
                "mp3" => mp3_codec(spec.mp3_quality),
                "m4a" | "mp4" | "aac" => AAC_CODEC.to_vec(),
                "flac" => vec!["-c:a", "flac"],
                "wav" => vec!["-c:a", pcm_le(spec.wav_bit_depth)],
                "aiff" | "aif" => vec!["-c:a", pcm_be(spec.wav_bit_depth), "-write_id3v2", "1"],
                "opus" | "ogg" | "oga" | "webm" | "mka" => OPUS_CODEC.to_vec(),
                // A container that may not take Opus becomes `.opus`.
                _ => return ("opus".into(), OPUS_CODEC.to_vec()),
            };
            // Same spelling as on disk: on Windows `a.MP3` and `a.mp3` are one file, and the
            // original is deleted whenever the output path differs from it.
            (current_ext.to_string(), codec)
        }
    }
}

/// Runs all configured FFmpeg Workshop operations in deterministic order on `primary_file`,
/// returning the updated primary file + any sidecar outputs (`.gif`, `.png`, `.srt`).
/// A derived file never replaces one already there (Keep both).
pub async fn run_workshop_pipeline<F>(
    job_group: &JobGroup,
    bins: &BinManager,
    primary_file: PathBuf,
    spec: &DownloadSpec,
    priority: ProcessPriority,
    on_stage_progress: F,
) -> Result<Vec<PathBuf>, String>
where
    F: FnMut(&str, f64),
{
    run_workshop_pipeline_with(
        job_group,
        bins,
        primary_file,
        spec,
        priority,
        crate::paths::CollisionPolicy::KeepBoth,
        on_stage_progress,
    )
    .await
}

/// A Workshop run that failed (W2-I1): the message, and the files the job has now: the
/// download or what replaced it, plus the extras already placed. Only files that exist.
#[derive(Debug)]
pub struct WorkshopFailure {
    pub message: String,
    pub current: Vec<PathBuf>,
    /// The classified error of a failed video encode (code, action, log without paths): a GPU
    /// encoder failure is `gpu_encoder_failed`, a full disk stays `disk_full` (W3-m15).
    pub failure: Option<crate::studio::StudioFailure>,
}

/// `run_workshop_pipeline` where the derived GIF and PNG follow the person's collision rule.
pub async fn run_workshop_pipeline_with<F>(
    job_group: &JobGroup,
    bins: &BinManager,
    primary_file: PathBuf,
    spec: &DownloadSpec,
    priority: ProcessPriority,
    collision: crate::paths::CollisionPolicy,
    on_stage_progress: F,
) -> Result<Vec<PathBuf>, String>
where
    F: FnMut(&str, f64),
{
    run_workshop_pipeline_kept(
        job_group,
        bins,
        primary_file,
        spec,
        priority,
        collision,
        on_stage_progress,
    )
    .await
    .map_err(|f| f.message)
}

/// `run_workshop_pipeline_with` that also says which files remain when a step fails, so a
/// retained original never points at a file a finished step already replaced (W2-I1).
pub async fn run_workshop_pipeline_kept<F>(
    job_group: &JobGroup,
    bins: &BinManager,
    primary_file: PathBuf,
    spec: &DownloadSpec,
    priority: ProcessPriority,
    collision: crate::paths::CollisionPolicy,
    on_stage_progress: F,
) -> Result<Vec<PathBuf>, WorkshopFailure>
where
    F: FnMut(&str, f64),
{
    let mut kept = Kept {
        current: primary_file.clone(),
        extras: Vec::new(),
        failure: None,
    };
    let result = workshop_steps(
        job_group,
        bins,
        primary_file,
        spec,
        priority,
        collision,
        on_stage_progress,
        &mut kept,
    )
    .await;
    result.map_err(|message| WorkshopFailure {
        message,
        failure: kept.failure.take(),
        current: std::iter::once(&kept.current)
            .chain(&kept.extras)
            .filter(|p| p.is_file())
            .cloned()
            .collect(),
    })
}

/// The job's files as the steps go: the download or what replaced it, and the extras placed.
struct Kept {
    current: PathBuf,
    extras: Vec<PathBuf>,
    /// The classified failure of a video encode, when that is what stopped the run.
    failure: Option<crate::studio::StudioFailure>,
}
impl Kept {
    /// Classifies a failed video encode by its FFmpeg log (W3-m15) and passes the message on.
    fn encode_failed(&mut self, stderr: String, hardware: bool, paths: &[&Path]) -> String {
        self.failure = Some(crate::studio::encode_failure(&stderr, hardware, paths));
        stderr
    }
}

#[allow(clippy::too_many_arguments)]
async fn workshop_steps<F>(
    job_group: &JobGroup,
    bins: &BinManager,
    primary_file: PathBuf,
    spec: &DownloadSpec,
    priority: ProcessPriority,
    collision: crate::paths::CollisionPolicy,
    mut on_stage_progress: F,
    kept: &mut Kept,
) -> Result<Vec<PathBuf>, String>
where
    F: FnMut(&str, f64),
{
    let ws: &WorkshopSpec = &spec.workshop;
    // Waits for the GPU test of a first start, so the encoder choice is not a guess.
    let caps = bins.capabilities().await;
    let ff = bins.ffmpeg_exe();
    let fp = bins.ffprobe_exe();

    let mut current_path = primary_file;
    let mut extra_outputs: Vec<PathBuf> = Vec::new();
    // Removed if any step fails, so only the original (or the last finished step) remains.
    let mut scratch = Scratch::default();
    let mut duration_s = probe_duration_seconds(&fp, &current_path).await;
    // A speed change shortens (or stretches) the output; progress and the target-size bitrate
    // follow the new length.
    let out_duration_s = duration_s.map(|d| d / f64::from(active_speed(ws).unwrap_or(1.0)));

    let mut audio_filters = audio_filter_chain(ws, &caps, spec.mode, duration_s);
    if spec.mode == MediaMode::Audio
        && ws.trim_silence
        && caps.has_silenceremove
        && ws.fade_out_s.is_some_and(|d| d > 0.)
    {
        let preliminary = audio_filter_chain(ws, &caps, spec.mode, None);
        let scan = vec![
            OsString::from("-i"),
            current_path.as_os_str().to_owned(),
            "-vn".into(),
            "-af".into(),
            preliminary.join(",").into(),
            "-f".into(),
            "null".into(),
            "-".into(),
        ];
        let (_, seconds) = run_measured(
            None,
            job_group,
            &ff,
            &scan,
            Some(duration_s.unwrap_or(1.)),
            priority,
            |_| {},
        )
        .await?;
        if seconds <= 0. {
            return Err(tr!(
                "Sem áudio após o corte.",
                "No sound after trimming.",
                "Sin audio después del corte."
            ));
        }
        let fade = f64::from(ws.fade_out_s.unwrap_or_default()).min(seconds);
        audio_filters = preliminary;
        audio_filters.push(format!("afade=t=out:st={:.6}:d={fade:.6}", seconds - fade));
    }
    // Normalizing and changing channels also re-encode the audio.
    let has_audio_filters =
        !audio_filters.is_empty() || ws.loudnorm_lufs.is_some() || ws.channels.is_some();

    // 1. Audio chain (format conversion + trim_silence + speed + pitch + fade + loudnorm + channels + sample_rate/bit_depth)
    let needs_audio_format_conv =
        spec.mode == MediaMode::Audio && spec.audio_format.uses_workshop_conversion();

    if needs_audio_format_conv || (spec.mode == MediaMode::Audio && has_audio_filters) {
        let mut af_parts = audio_filters.clone();

        if let Some(target_lufs) = ws.loudnorm_lufs {
            on_stage_progress(
                &tr!(
                    "Medindo volume (1ª passada)…",
                    "Measuring loudness (1st pass)…",
                    "Midiendo el volumen (1.ª pasada)…"
                ),
                0.15,
            );
            let m = measure_loudnorm_first_pass(
                job_group,
                &ff,
                &current_path,
                target_lufs,
                &af_parts,
                priority,
            )
            .await?;
            af_parts.push(format!(
                "loudnorm=I={target_lufs:.1}:TP=-1.0:LRA=11:measured_I={}:measured_TP={}:measured_LRA={}:measured_thresh={}:offset={}:linear=true",
                m.input_i, m.input_tp, m.input_lra, m.input_thresh, m.target_offset
            ));
        }

        // High-precision SoXR resampling + triangular_hp dither when reducing bit depth to 16-bit
        let target_sr = if needs_audio_format_conv {
            spec.sample_rate_hz
        } else {
            None
        };
        let reducing_to_16bit = matches!(
            (spec.audio_format, spec.wav_bit_depth),
            (AudioFormat::Wav | AudioFormat::Aiff, WavBitDepth::S16)
        );
        if let Some(sr) = target_sr {
            if caps.has_soxr {
                if reducing_to_16bit {
                    af_parts.push(format!(
                        "aresample=resampler=soxr:precision=28:osr={sr}:dither_method=triangular_hp"
                    ));
                } else {
                    af_parts.push(format!("aresample=resampler=soxr:precision=28:osr={sr}"));
                }
            } else {
                af_parts.push(format!("aresample={sr}"));
            }
        } else if reducing_to_16bit && caps.has_soxr {
            af_parts.push("aresample=dither_method=triangular_hp".to_string());
        }

        let current_ext = current_path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_string();
        let (target_ext, codec_args) = audio_encoding(spec, &current_ext);

        let stage_label = if ws.loudnorm_lufs.is_some() && !needs_audio_format_conv {
            tr!(
                "Normalizando volume",
                "Normalizing loudness",
                "Normalizando el volumen"
            )
        } else {
            let ext = target_ext.to_ascii_uppercase();
            tr!(
                "Convertendo para {ext}",
                "Converting to {ext}",
                "Convirtiendo a {ext}"
            )
        };

        let out_final = current_path.with_extension(&target_ext);
        let out_tmp = current_path.with_extension(format!("ws_tmp.{target_ext}"));
        scratch.track(&out_tmp);

        // Check if yt-dlp wrote a square sidecar thumbnail (.png or .jpg) for FLAC/ALAC
        let sidecar_img = if current_path.with_extension("png").is_file() {
            current_path.with_extension("png")
        } else {
            current_path.with_extension("jpg")
        };
        let embed_sidecar_cover = spec.embed_square_cover
            && matches!(spec.audio_format, AudioFormat::Flac | AudioFormat::Alac)
            && sidecar_img.is_file();

        let mut args = vec![
            OsString::from("-i"),
            current_path.as_os_str().to_os_string(),
        ];
        if embed_sidecar_cover {
            args.push(OsString::from("-i"));
            args.push(sidecar_img.as_os_str().to_os_string());
            args.push(OsString::from("-map"));
            args.push(OsString::from("0:a:0"));
            args.push(OsString::from("-map"));
            args.push(OsString::from("1:v:0"));
            args.push(OsString::from("-c:v"));
            args.push(OsString::from("mjpeg"));
            args.push(OsString::from("-disposition:v:0"));
            args.push(OsString::from("attached_pic"));
        } else if matches!(target_ext.as_str(), "mp3" | "m4a" | "flac") {
            args.extend(["-map", "0:a:0"].map(OsString::from));
            if let Ok(asset) = crate::studio::probe(bins, current_path.clone()).await {
                if let Some(index) = asset.streams["streams"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .find(|x| x["disposition"]["attached_pic"] == 1)
                    .and_then(|x| x["index"].as_u64())
                {
                    args.extend([
                        "-map".into(),
                        format!("0:{index}").into(),
                        "-c:v".into(),
                        "copy".into(),
                        "-disposition:v:0".into(),
                        "attached_pic".into(),
                    ]);
                }
            }
        } else {
            args.push(OsString::from("-vn"));
        }

        if !af_parts.is_empty() {
            args.push(OsString::from("-af"));
            args.push(OsString::from(af_parts.join(",")));
        }

        if let Some(ch) = ws.channels {
            args.push(OsString::from("-ac"));
            args.push(OsString::from(ch.clamp(1, 2).to_string()));
        }

        args.extend(codec_args.into_iter().map(OsString::from));

        args.push(out_tmp.as_os_str().to_os_string());
        run_ffmpeg_with_progress(job_group, &ff, &args, out_duration_s, priority, |p| {
            on_stage_progress(&stage_label, p);
        })
        .await?;

        if sidecar_img.is_file() {
            let _ = fs::remove_file(&sidecar_img);
        }
        // The processed file takes its place before the original is deleted, so a failed rename
        // never costs the download.
        current_path = take_place(&out_tmp, &current_path, &out_final, collision).map_err(|e| {
            tr!(
                "Erro ao finalizar o arquivo de áudio: {e}",
                "Error finishing the audio file: {e}",
                "Error al finalizar el archivo de audio: {e}"
            )
        })?;
        kept.current = current_path.clone();
        duration_s = out_duration_s;
    }

    // 2. Video Workshop operations (Re-encode / Compress to X MB / Scale / FPS / Burn subtitles + Audio filters on video)
    let needs_video_transform = spec.mode == MediaMode::Video
        && (ws.mute
            || ws.video_reencode.is_some()
            || ws.target_size_mb.is_some()
            || ws.target_bytes.is_some()
            || ws.scale_height.is_some()
            || ws.target_fps.is_some()
            || (ws.burn_subtitles && caps.has_libass)
            || has_audio_filters);

    if needs_video_transform {
        let burn_srt = if ws.burn_subtitles && caps.has_libass {
            find_sidecar_srt(&current_path)
        } else {
            None
        };
        if ws.burn_subtitles && burn_srt.is_none() {
            return Err(tr!(
                "A origem não forneceu a legenda para gravar no vídeo.",
                "The source supplied no subtitles to burn into the video.",
                "La fuente no proporcionó subtítulos para incrustar en el video."
            ));
        }
        let vf_parts = video_filter_chain(ws, burn_srt.as_deref());
        let choice = workshop_encoder(spec, &caps);
        let hardware = choice.is_some_and(|c| c.hardware);

        let mut af_parts = audio_filters;
        if let Some(target_lufs) = ws.loudnorm_lufs {
            let m = measure_loudnorm_first_pass(
                job_group,
                &ff,
                &current_path,
                target_lufs,
                &af_parts,
                priority,
            )
            .await?;
            af_parts.push(format!(
                "loudnorm=I={target_lufs:.1}:TP=-1.0:LRA=11:measured_I={}:measured_TP={}:measured_LRA={}:measured_thresh={}:offset={}:linear=true",
                m.input_i, m.input_tp, m.input_lra, m.input_thresh, m.target_offset
            ));
        }

        let out_ext = if ws.target_size_mb.is_some() || ws.target_bytes.is_some() {
            "mp4"
        } else {
            current_path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("mp4")
        };
        let out_final = current_path.with_extension(out_ext);
        let out_tmp = current_path.with_extension(format!("ws_vid.{out_ext}"));
        scratch.track(&out_tmp);

        let target = crate::output::limit(ws);
        if target.is_some() && out_duration_s.is_none_or(|s| s <= 0.5) {
            return Err(tr!(
                "Duração insuficiente.",
                "Duration too short.",
                "Duración insuficiente."
            ));
        }
        if let (Some(target), Some(dur)) = (target, out_duration_s) {
            let audio = if ws.mute { 0 } else { 128 };
            let audio_kbps = f64::from(audio);
            let mut video_kbps = (crate::output::rate(target, dur, audio) / 1000) as u32;
            for round in 0..2 {
                if video_kbps < 32 {
                    return Err(tr!(
                        "Limite baixo demais.",
                        "Size limit too low.",
                        "Límite demasiado bajo."
                    ));
                }
                // Two passes to a size are the CPU's (encoder policy, `CpuReason::SizeLimit`).
                let enc = choice.map_or("libx264", |c| c.encoder);
                let passlog = current_path.with_extension("passlog");
                for suffix in ["-0.log", "-0.log.mbtree"] {
                    let mut log = passlog.clone().into_os_string();
                    log.push(suffix);
                    scratch.track(Path::new(&log));
                }

                let mut p1 = vec![
                    OsString::from("-i"),
                    current_path.as_os_str().to_os_string(),
                    OsString::from("-c:v"),
                    OsString::from(enc),
                    OsString::from("-b:v"),
                    OsString::from(format!("{video_kbps}k")),
                    OsString::from("-pass"),
                    OsString::from("1"),
                    OsString::from("-passlogfile"),
                    passlog.as_os_str().to_os_string(),
                    OsString::from("-an"),
                ];
                if !vf_parts.is_empty() {
                    p1.push(OsString::from("-vf"));
                    p1.push(OsString::from(vf_parts.join(",")));
                }
                p1.push(OsString::from("-f"));
                p1.push(OsString::from("null"));
                // "-" works on every system (`NUL` is a Windows device name).
                p1.push(OsString::from("-"));

                run_ffmpeg_with_progress(job_group, &ff, &p1, Some(dur), priority, |p| {
                    on_stage_progress(
                        &tr!(
                            "Comprimindo vídeo (1ª passada)…",
                            "Compressing video (1st pass)…",
                            "Comprimiendo video (1.ª pasada)…"
                        ),
                        p * 0.45,
                    );
                })
                .await
                .map_err(|e| kept.encode_failed(e, hardware, &[&current_path, &out_tmp]))?;

                let mut p2 = vec![
                    OsString::from("-i"),
                    current_path.as_os_str().to_os_string(),
                    OsString::from("-c:v"),
                    OsString::from(enc),
                    OsString::from("-b:v"),
                    OsString::from(format!("{video_kbps}k")),
                    OsString::from("-pass"),
                    OsString::from("2"),
                    OsString::from("-passlogfile"),
                    passlog.as_os_str().to_os_string(),
                    OsString::from("-movflags"),
                    OsString::from("+faststart"),
                ];
                if !vf_parts.is_empty() {
                    p2.push(OsString::from("-vf"));
                    p2.push(OsString::from(vf_parts.join(",")));
                }
                if ws.mute {
                    p2.push("-an".into());
                } else {
                    p2.extend(aac_soundtrack_args(&af_parts, ws.channels, "128k"));
                }
                p2.push(out_tmp.as_os_str().to_os_string());

                let res = run_ffmpeg_with_progress(job_group, &ff, &p2, Some(dur), priority, |p| {
                    on_stage_progress(
                        &tr!(
                            "Comprimindo vídeo (2ª passada)…",
                            "Compressing video (2nd pass)…",
                            "Comprimiendo video (2.ª pasada)…"
                        ),
                        0.45 + p * 0.55,
                    );
                })
                .await;

                for suffix in ["-0.log", "-0.log.mbtree"] {
                    let mut log = passlog.clone().into_os_string();
                    log.push(suffix);
                    let _ = fs::remove_file(log);
                }
                res.map_err(|e| kept.encode_failed(e, hardware, &[&current_path, &out_tmp]))?;
                let actual = fs::metadata(&out_tmp).map_err(|e| e.to_string())?.len();
                if actual > 0 && actual <= target {
                    break;
                }
                if actual > target && round == 0 {
                    video_kbps =
                        (((video_kbps as f64 + audio_kbps) * target as f64 / actual as f64 * 0.95)
                            - audio_kbps) as u32;
                    let _ = fs::remove_file(&out_tmp);
                    continue;
                }
                {
                    let _ = fs::remove_file(&out_tmp);
                    return Err(tr!(
                        "O arquivo ultrapassou o limite.",
                        "The file exceeds the size limit.",
                        "El archivo supera el límite."
                    ));
                }
            }
        } else {
            let re_spec = ws.video_reencode.clone().unwrap_or_default();
            // Encoder policy: a scale, FPS or subtitle change without a chosen recipe uses the GPU
            // too; only an explicit "no GPU" sends it to the CPU.
            let enc = choice.map_or("libx264", |c| c.encoder);

            let mut args = vec![
                OsString::from("-i"),
                current_path.as_os_str().to_os_string(),
            ];
            if !vf_parts.is_empty() || ws.video_reencode.is_some() {
                args.push(OsString::from("-c:v"));
                args.push(OsString::from(enc));
                append_quality_flags(&mut args, enc, re_spec.quality);
                if !vf_parts.is_empty() {
                    args.push(OsString::from("-vf"));
                    args.push(OsString::from(vf_parts.join(",")));
                }
            } else {
                args.push(OsString::from("-c:v"));
                args.push(OsString::from("copy"));
            }

            if ws.mute {
                args.push("-an".into());
            } else if af_parts.is_empty() && ws.channels.is_none() {
                args.push(OsString::from("-c:a"));
                args.push(OsString::from("copy"));
            } else {
                args.extend(aac_soundtrack_args(&af_parts, ws.channels, "192k"));
            }
            args.push(out_tmp.as_os_str().to_os_string());

            run_ffmpeg_with_progress(job_group, &ff, &args, out_duration_s, priority, |p| {
                on_stage_progress(
                    &tr!(
                        "Recodificando vídeo…",
                        "Re-encoding video…",
                        "Recodificando video…"
                    ),
                    p,
                );
            })
            .await
            .map_err(|e| kept.encode_failed(e, hardware, &[&current_path, &out_tmp]))?;
        }

        current_path = take_place(&out_tmp, &current_path, &out_final, collision).map_err(|e| {
            tr!(
                "Erro ao salvar o vídeo processado: {e}",
                "Error saving the processed video: {e}",
                "Error al guardar el video procesado: {e}"
            )
        })?;
        kept.current = current_path.clone();
        duration_s = out_duration_s;
    }

    // 3. GIF generation (`palettegen` + `paletteuse` in 2 stages)
    if let Some(gif) = &ws.make_gif {
        if caps.has_palettegen {
            let fps = gif.fps.clamp(5, 30);
            let width = gif.width.clamp(160, 1080);
            let palette_path = palette_path(&current_path);
            let gif_path = current_path.with_extension("gif");
            // Rendered under a name of its own, then placed by the collision rule.
            let gif_tmp = current_path
                .with_extension(format!("ws_gif_{}.gif", uuid::Uuid::new_v4().simple()));
            scratch.track(&palette_path);
            scratch.track(&gif_tmp);
            let gif_seconds = duration_s.map(|d| d.min(crate::output::GIF_MAX_SECONDS));

            let mut p1 = gif_input(&current_path);
            p1.extend([
                OsString::from("-vf"),
                OsString::from(format!(
                    "fps={fps},scale={width}:-1:flags=lanczos,palettegen"
                )),
                palette_path.as_os_str().to_os_string(),
            ]);
            run_ffmpeg_with_progress(job_group, &ff, &p1, gif_seconds, priority, |p| {
                on_stage_progress(
                    &tr!(
                        "Gerando paleta do GIF…",
                        "Building the GIF palette…",
                        "Generando la paleta del GIF…"
                    ),
                    p * 0.4,
                );
            })
            .await?;

            let mut p2 = gif_input(&current_path);
            p2.extend([
                OsString::from("-i"),
                palette_path.as_os_str().to_os_string(),
                OsString::from("-lavfi"),
                OsString::from(format!(
                    "fps={fps},scale={width}:-1:flags=lanczos [x]; [x][1:v] paletteuse=dither=bayer:bayer_scale=5"
                )),
                gif_tmp.as_os_str().to_os_string(),
            ]);
            let res = run_ffmpeg_with_progress(job_group, &ff, &p2, gif_seconds, priority, |p| {
                on_stage_progress(
                    &tr!("Renderizando GIF…", "Rendering GIF…", "Renderizando GIF…"),
                    0.4 + p * 0.6,
                );
            })
            .await;
            let _ = fs::remove_file(&palette_path);
            res?;
            if let Some(placed) = place_derived(&gif_tmp, &gif_path, collision)? {
                extra_outputs.push(placed);
                kept.extras.clone_from(&extra_outputs);
            }
        }
    }

    // 4. Extract PNG frame (`-ss <t> -frames:v 1`)
    if let Some(ts) = ws.extract_frame_at_s {
        let png_path = current_path.with_extension("frame.png");
        let png_tmp =
            current_path.with_extension(format!("ws_frame_{}.png", uuid::Uuid::new_v4().simple()));
        scratch.track(&png_tmp);
        let args = vec![
            OsString::from("-ss"),
            OsString::from(format!("{ts:.3}")),
            OsString::from("-i"),
            current_path.as_os_str().to_os_string(),
            OsString::from("-frames:v"),
            OsString::from("1"),
            png_tmp.as_os_str().to_os_string(),
        ];
        run_ffmpeg_with_progress(job_group, &ff, &args, Some(1.0), priority, |p| {
            on_stage_progress(
                &tr!(
                    "Extraindo quadro PNG…",
                    "Extracting PNG frame…",
                    "Extrayendo fotograma PNG…"
                ),
                p,
            );
        })
        .await?;
        if let Some(placed) = place_derived(&png_tmp, &png_path, collision)? {
            extra_outputs.push(placed);
            kept.extras.clone_from(&extra_outputs);
        }
    }

    // 5. Experimental Whisper transcription (`whisper` filter in FFmpeg 9.0.2)
    if let Some(wh) = &ws.whisper {
        if caps.has_whisper {
            let model_file = ensure_whisper_model(&wh.model, |st, p| {
                on_stage_progress(st, p * 0.35);
            })
            .await?;
            let srt_path = current_path.with_extension("srt");
            let lang = if wh.language.trim().is_empty() {
                "auto"
            } else {
                wh.language.trim()
            };
            let speech = SpeechFiles::new(&model_file, lang)?;
            let filter = speech.filter.clone();
            let args = vec![
                OsString::from("-i"),
                current_path.as_os_str().to_os_string(),
                OsString::from("-vn"),
                OsString::from("-af"),
                OsString::from(filter),
                OsString::from("-f"),
                OsString::from("null"),
                OsString::from("-"),
            ];
            run_ffmpeg_at(
                Some(&speech.root),
                job_group,
                &ff,
                &args,
                duration_s,
                priority,
                |p| {
                    on_stage_progress(
                        &tr!(
                            "Transcrevendo áudio (Whisper)…",
                            "Transcribing audio (Whisper)…",
                            "Transcribiendo audio (Whisper)…"
                        ),
                        0.35 + p * 0.65,
                    );
                },
            )
            .await?;
            let srt_path = speech.save(&srt_path)?;
            if srt_path.is_file() {
                extra_outputs.push(srt_path);
                kept.extras.clone_from(&extra_outputs);
            }
        }
    }

    let mut all_outputs = vec![current_path];
    all_outputs.extend(extra_outputs);
    scratch.finish(&all_outputs);
    Ok(all_outputs)
}

fn find_sidecar_srt(video_path: &Path) -> Option<PathBuf> {
    let direct = video_path.with_extension("srt");
    if direct.is_file() {
        return Some(direct);
    }
    let parent = video_path.parent()?;
    let stem = video_path.file_stem()?.to_string_lossy();
    let entries = fs::read_dir(parent).ok()?;
    for e in entries.flatten() {
        let p = e.path();
        if p.extension().and_then(|x| x.to_str()) == Some("srt")
            && p.file_name()
                .map(|n| n.to_string_lossy().starts_with(stem.as_ref()))
                .unwrap_or(false)
        {
            return Some(p);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_video_encoded_by_the_processor_gives_way() {
        let step = |asked, args: &[&str]| {
            let args: Vec<OsString> = args.iter().map(OsString::from).collect();
            step_priority(asked, &args)
        };
        use ProcessPriority::{BelowNormal, Idle, Normal};
        assert_eq!(step(BelowNormal, &["-c", "copy"]), Normal);
        assert_eq!(step(BelowNormal, &["-c:v", "h264_nvenc"]), Normal);
        assert_eq!(step(BelowNormal, &["-c:v", "libx264"]), BelowNormal);
        assert_eq!(step(BelowNormal, &["-c:v", "libsvtav1"]), BelowNormal);
        assert_eq!(step(Idle, &["-c", "copy"]), Idle);
    }

    #[test]
    fn the_workshop_encoder_follows_the_single_policy() {
        use crate::studio::CpuReason;
        let nv = FfmpegCapabilities {
            hw_encoders: vec!["h264_nvenc".into(), "hevc_nvenc".into()],
            gpu_checked: true,
            has_libass: true,
            ..Default::default()
        };
        let pick = |mode: MediaMode, workshop: WorkshopSpec| {
            let spec = DownloadSpec {
                mode,
                workshop,
                ..Default::default()
            };
            workshop_encoder(&spec, &nv).map(|c| (c.encoder, c.cpu_reason))
        };
        let video = |ws| pick(MediaMode::Video, ws);
        assert_eq!(video(WorkshopSpec::default()), None);
        // The picture is copied when only the sound changes.
        let mute = WorkshopSpec {
            mute: true,
            ..Default::default()
        };
        assert_eq!(video(mute), None);
        let scale = WorkshopSpec {
            scale_height: Some(720),
            ..Default::default()
        };
        assert_eq!(video(scale.clone()), Some(("h264_nvenc", None)));
        let hevc = WorkshopSpec {
            video_reencode: Some(crate::spec::VideoReencodeSpec {
                codec: "hevc".into(),
                prefer_gpu: true,
                ..Default::default()
            }),
            ..Default::default()
        };
        assert_eq!(video(hevc), Some(("hevc_nvenc", None)));
        // Two passes to a size are the CPU's, and it says so.
        let size = WorkshopSpec {
            target_bytes: Some(10_000_000),
            ..Default::default()
        };
        assert_eq!(video(size), Some(("libx264", Some(CpuReason::SizeLimit))));
        let off = WorkshopSpec {
            target_fps: Some(30),
            gpu_off: true,
            ..Default::default()
        };
        assert_eq!(video(off), Some(("libx264", Some(CpuReason::GpuOff))));
        // An audio download encodes no picture.
        assert_eq!(pick(MediaMode::Audio, scale), None);
    }

    #[test]
    fn a_failed_video_step_keeps_its_cause_and_blames_the_gpu_only_for_the_encoder() {
        let gpu = |stderr: &str| crate::studio::encode_failure(stderr, true, &[]).error.code;
        assert_eq!(gpu("muxing: No space left on device"), "disk_full");
        assert_eq!(gpu("Conversion failed!"), "gpu_encoder_failed");
        let cpu = crate::studio::encode_failure("Conversion failed!", false, &[]);
        assert_eq!(cpu.error.code, "ffmpeg_failed");
    }

    fn caps_with_filters() -> FfmpegCapabilities {
        FfmpegCapabilities {
            has_rubberband: true,
            has_silenceremove: true,
            has_libass: true,
            ..Default::default()
        }
    }

    fn audio_spec(format: AudioFormat) -> DownloadSpec {
        DownloadSpec {
            mode: MediaMode::Audio,
            audio_format: format,
            mp3_quality: Mp3Quality::V0,
            ..Default::default()
        }
    }

    #[test]
    fn original_audio_is_reencoded_with_a_codec_its_container_takes() {
        let spec = audio_spec(AudioFormat::Original);
        let encoding = |ext: &str| audio_encoding(&spec, ext);
        let lame_v0 = vec!["-c:a", "libmp3lame", "-q:a", "0"];

        assert_eq!(encoding("mp3"), ("mp3".to_string(), lame_v0.clone()));
        assert_eq!(encoding("m4a"), ("m4a".to_string(), AAC_CODEC.to_vec()));
        assert_eq!(encoding("flac"), ("flac".to_string(), vec!["-c:a", "flac"]));
        assert_eq!(encoding("opus"), ("opus".to_string(), OPUS_CODEC.to_vec()));
        assert_eq!(encoding("ogg"), ("ogg".to_string(), OPUS_CODEC.to_vec()));
        // The extension keeps its case: on Windows `a.MP3` and `a.mp3` are the same file, and
        // the original is deleted when the output path differs from it.
        assert_eq!(encoding("MP3"), ("MP3".to_string(), lame_v0));
        // A container that may not take Opus becomes `.opus`.
        assert_eq!(encoding("xyz"), ("opus".to_string(), OPUS_CODEC.to_vec()));
        assert_eq!(encoding(""), ("opus".to_string(), OPUS_CODEC.to_vec()));
    }

    #[test]
    fn mp3_keeps_the_chosen_quality_after_the_workshop() {
        let mut spec = audio_spec(AudioFormat::Mp3);
        assert_eq!(
            audio_encoding(&spec, "mp3").1,
            vec!["-c:a", "libmp3lame", "-q:a", "0"]
        );
        spec.mp3_quality = Mp3Quality::Cbr320;
        assert_eq!(
            audio_encoding(&spec, "mp3").1,
            vec!["-c:a", "libmp3lame", "-b:a", "320k"]
        );
    }

    #[test]
    fn video_speed_change_retimes_the_picture_with_the_sound() {
        let ws = WorkshopSpec {
            speed_factor: Some(1.5),
            ..Default::default()
        };
        assert_eq!(video_filter_chain(&ws, None), vec!["setpts=PTS/1.5000"]);
        let af = audio_filter_chain(&ws, &caps_with_filters(), MediaMode::Video, Some(60.0));
        assert_eq!(af, vec!["atempo=1.5000"]);
    }

    #[test]
    fn video_applies_pitch_fades_and_channels_but_never_trims_silence() {
        let ws = WorkshopSpec {
            trim_silence: true,
            pitch_semitones: Some(2.0),
            fade_in_s: Some(1.0),
            fade_out_s: Some(2.0),
            channels: Some(1),
            ..Default::default()
        };
        let caps = caps_with_filters();

        let video = audio_filter_chain(&ws, &caps, MediaMode::Video, Some(60.0));
        assert!(
            !video.iter().any(|f| f.starts_with("silenceremove")),
            "{video:?}"
        );
        assert!(
            video.iter().any(|f| f.starts_with("rubberband=pitch=")),
            "{video:?}"
        );
        assert!(
            video.contains(&"afade=t=in:st=0:d=1.00".to_string()),
            "{video:?}"
        );
        assert!(
            video.contains(&"afade=t=out:st=58.00:d=2.00".to_string()),
            "{video:?}"
        );

        let soundtrack: Vec<String> = aac_soundtrack_args(&video, ws.channels, "192k")
            .iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        let ac = soundtrack
            .iter()
            .position(|a| a == "-ac")
            .expect("no channel change");
        assert_eq!(soundtrack[ac + 1], "1");

        // Audio downloads still trim it.
        let audio = audio_filter_chain(&ws, &caps, MediaMode::Audio, Some(60.0));
        assert!(audio[0].starts_with("silenceremove"), "{audio:?}");

        // A video with only silence trimming on does not go through the Workshop at all.
        let only_trim = WorkshopSpec {
            trim_silence: true,
            ..Default::default()
        };
        assert!(!only_trim.has_any_step(MediaMode::Video, AudioFormat::Original));
        assert!(only_trim.has_any_step(MediaMode::Audio, AudioFormat::Original));
    }

    #[test]
    fn fade_out_starts_on_the_sped_up_timeline() {
        let ws = WorkshopSpec {
            speed_factor: Some(1.5),
            fade_out_s: Some(3.0),
            ..Default::default()
        };
        let af = audio_filter_chain(
            &ws,
            &FfmpegCapabilities::default(),
            MediaMode::Audio,
            Some(60.0),
        );
        // 60 s at 1.5x last 40 s, so the fade starts at 37 s.
        assert_eq!(
            af.last().map(String::as_str),
            Some("afade=t=out:st=37.00:d=3.00")
        );
    }

    #[test]
    fn subtitles_burn_before_the_speed_change_and_fps_is_set_after() {
        let ws = WorkshopSpec {
            scale_height: Some(720),
            target_fps: Some(30),
            speed_factor: Some(2.0),
            ..Default::default()
        };
        let srt = Path::new(r"C:\v\clip.pt.srt");
        let vf = video_filter_chain(&ws, Some(srt));
        assert_eq!(
            vf,
            vec![
                "scale=-2:720:flags=lanczos".to_string(),
                format!("subtitles={}", escape_ffmpeg_filter_path(srt)),
                "setpts=PTS/2.0000".to_string(),
                "fps=30".to_string(),
            ]
        );
    }

    #[cfg(windows)]
    #[test]
    fn subtitle_paths_survive_both_ffmpeg_parsers() {
        assert_eq!(
            escape_ffmpeg_filter_path(Path::new(r"C:\v\clip.pt.srt")),
            r"'C\:/v/clip.pt.srt'"
        );
        // Inside quotes a backslash does not escape `'`: close, escape, reopen.
        assert_eq!(
            escape_ffmpeg_filter_path(Path::new(r"C:\Música\Don't Stop.srt")),
            r"'C\:/Música/Don\'\''t Stop.srt'"
        );
    }

    #[cfg(unix)]
    #[test]
    fn subtitle_paths_survive_both_ffmpeg_parsers() {
        assert_eq!(
            escape_ffmpeg_filter_path(Path::new("/home/a/It's a=b.srt")),
            r"'/home/a/It\'\''s a\=b.srt'"
        );
    }

    #[test]
    fn a_retried_transcription_never_fails_on_its_earlier_srt() {
        let dir = tempfile::tempdir().unwrap();
        let speech = SpeechFiles::new(&dir.path().join("ggml-base.bin"), "auto").unwrap();
        fs::write(&speech.temp, "1\n00:00:00,000 --> 00:00:01,000\nOi\n").unwrap();
        let dest = dir.path().join("Clipe.srt");
        fs::write(&dest, "antigo").unwrap();
        let saved = speech.save(&dest).unwrap();
        assert_eq!(saved, dir.path().join("Clipe (2).srt"));
        assert_eq!(fs::read_to_string(&dest).unwrap(), "antigo");
        assert!(fs::read_to_string(&saved).unwrap().contains("Oi"));
    }

    #[test]
    fn a_failed_run_leaves_the_original_alone() {
        let dir = tempfile::tempdir().unwrap();
        let original = dir.path().join("Clipe.mkv");
        fs::write(&original, b"original").unwrap();
        // A file of the same name that was already there is never removed.
        let earlier = dir.path().join("Clipe.gif");
        fs::write(&earlier, b"user").unwrap();
        let tmp = original.with_extension("ws_vid.mp4");
        let palette = original.with_extension("palette.png");
        {
            let mut scratch = Scratch::default();
            for p in [&tmp, &palette, &earlier] {
                scratch.track(p);
                fs::write(p, b"partial").unwrap();
            }
            // The run fails here: dropped without `finish`.
        }
        assert!(original.exists() && earlier.exists());
        assert!(!tmp.exists() && !palette.exists());
        // A run that ends keeps its outputs.
        let gif = dir.path().join("Novo.gif");
        let mut scratch = Scratch::default();
        scratch.track(&gif);
        fs::write(&gif, b"gif").unwrap();
        scratch.finish(std::slice::from_ref(&gif));
        assert!(gif.exists());
        // Leftovers of a run a crash interrupted are recognizable.
        for p in [&tmp, &palette, &original.with_extension("passlog-0.log")] {
            assert!(is_intermediate(p), "{p:?}");
        }
        assert!(!is_intermediate(&original) && !is_intermediate(&gif));
    }

    #[test]
    fn a_derived_file_never_replaces_one_already_there() {
        use crate::paths::CollisionPolicy;
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("Clipe.gif");
        fs::write(&dest, b"user").unwrap();
        let rendered = |body: &[u8]| {
            let t = dir.path().join(format!(
                "Clipe.ws_gif_{}.gif",
                uuid::Uuid::new_v4().simple()
            ));
            fs::write(&t, body).unwrap();
            t
        };
        // Keep both: the new one takes the next free name.
        let tmp = rendered(b"new");
        let placed = place_derived(&tmp, &dest, CollisionPolicy::KeepBoth).unwrap();
        assert_eq!(placed, Some(dir.path().join("Clipe (1).gif")));
        assert_eq!(fs::read(&dest).unwrap(), b"user");
        assert!(!tmp.exists());
        // Skip: the existing file stays and the new one goes.
        let tmp = rendered(b"skip");
        assert_eq!(
            place_derived(&tmp, &dest, CollisionPolicy::Skip).unwrap(),
            None
        );
        assert_eq!(fs::read(&dest).unwrap(), b"user");
        assert!(!tmp.exists());
        // Replace, only when the person chose it.
        let tmp = rendered(b"replace");
        assert_eq!(
            place_derived(&tmp, &dest, CollisionPolicy::Overwrite).unwrap(),
            Some(dest.clone())
        );
        assert_eq!(fs::read(&dest).unwrap(), b"replace");
        // A free name is used as is.
        let free = dir.path().join("Outro.frame.png");
        let tmp = rendered(b"png");
        assert_eq!(
            place_derived(&tmp, &free, CollisionPolicy::Skip).unwrap(),
            Some(free.clone())
        );
        assert_eq!(fs::read(&free).unwrap(), b"png");
        assert!(is_intermediate(&tmp));
    }

    #[test]
    fn a_conversion_that_changes_the_extension_spares_a_file_already_there() {
        use crate::paths::CollisionPolicy;
        let dir = tempfile::tempdir().unwrap();
        let download = dir.path().join("Faixa.webm");
        let other = dir.path().join("Faixa.mp3");
        let setup = || {
            fs::write(&download, b"download").unwrap();
            fs::write(&other, b"user").unwrap();
            let tmp = download.with_extension("ws_tmp.mp3");
            fs::write(&tmp, b"converted").unwrap();
            tmp
        };
        let tmp = setup();
        let kept = take_place(&tmp, &download, &other, CollisionPolicy::KeepBoth).unwrap();
        assert_eq!(kept, dir.path().join("Faixa (1).mp3"));
        assert_eq!(fs::read(&other).unwrap(), b"user");
        assert!(!download.exists() && !tmp.exists(), "the download gave way");
        // Skip: nothing is replaced; the download stays as it is.
        let tmp = setup();
        let kept = take_place(&tmp, &download, &other, CollisionPolicy::Skip).unwrap();
        assert_eq!(kept, download);
        assert_eq!(fs::read(&other).unwrap(), b"user");
        assert!(download.exists() && !tmp.exists());
        // Same name as the download (its own file) or Overwrite: replaced.
        let tmp = setup();
        let kept = take_place(&tmp, &download, &other, CollisionPolicy::Overwrite).unwrap();
        assert_eq!(kept, other);
        assert_eq!(fs::read(&other).unwrap(), b"converted");
        let same = dir.path().join("Faixa.m4a");
        fs::write(&same, b"download").unwrap();
        let tmp = same.with_extension("ws_tmp.m4a");
        fs::write(&tmp, b"normalized").unwrap();
        assert_eq!(
            take_place(&tmp, &same, &same, CollisionPolicy::Skip).unwrap(),
            same
        );
        assert_eq!(fs::read(&same).unwrap(), b"normalized");
    }

    #[test]
    fn a_result_that_differs_from_the_download_only_in_case_is_kept() {
        use crate::paths::CollisionPolicy;
        let dir = tempfile::tempdir().unwrap();
        // On Windows and macOS `Clipe.MP4` and `Clipe.mp4` are one file: removing "the
        // download" after the rename would remove the result. Elsewhere they are two.
        for policy in [CollisionPolicy::Overwrite, CollisionPolicy::Skip] {
            let download = dir.path().join("Clipe.MP4");
            fs::write(&download, b"download").unwrap();
            let tmp = download.with_extension("ws_vid.mp4");
            fs::write(&tmp, b"converted").unwrap();
            let out = download.with_extension("mp4");
            let kept = take_place(&tmp, &download, &out, policy).unwrap();
            assert_eq!(fs::read(&kept).unwrap(), b"converted", "{policy:?}");
            let _ = fs::remove_file(kept);
        }
    }

    #[test]
    fn the_gif_palette_has_a_name_of_its_own() {
        let clip = Path::new("Clipe.mkv");
        let (a, b) = (palette_path(clip), palette_path(clip));
        assert_ne!(a, b);
        assert!(is_intermediate(&a) && a.extension().is_some_and(|e| e == "png"));
    }

    #[tokio::test]
    async fn a_failed_step_after_a_conversion_reports_the_files_that_exist() {
        let Some(bins) = crate::studio::vendor_bins() else {
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        let download = dir.path().join("Faixa.m4a");
        // Audio only: the tone is encoded to AAC, no video.
        let ok = std::process::Command::new(bins.ffmpeg_exe())
            .args(["-hide_banner", "-loglevel", "error", "-y"])
            .args([
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=3",
                "-c:a",
                "aac",
            ])
            .arg(&download)
            .status()
            .unwrap()
            .success();
        assert!(ok);
        let mut spec = audio_spec(AudioFormat::Mp3);
        // Mono re-encodes the sound: M4A → MP3 succeeds. The next step then fails (a song has
        // no frame to extract), as a transcription without network would.
        spec.workshop.channels = Some(1);
        spec.workshop.extract_frame_at_s = Some(1.);
        let group = JobGroup::new().unwrap();
        let failure = run_workshop_pipeline_kept(
            &group,
            &bins,
            download.clone(),
            &spec,
            ProcessPriority::BelowNormal,
            crate::paths::CollisionPolicy::KeepBoth,
            |_, _| {},
        )
        .await
        .unwrap_err();
        let converted = dir.path().join("Faixa.mp3");
        assert!(!download.exists(), "the conversion replaced the download");
        assert_eq!(failure.current, vec![converted.clone()]);
        assert!(converted.is_file());
        assert!(!failure.message.is_empty());
    }

    #[test]
    fn a_gif_covers_at_most_the_single_rule_length() {
        let args: Vec<String> = gif_input(Path::new("clip.mp4"))
            .into_iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            args,
            [
                "-t",
                &crate::output::GIF_MAX_SECONDS.to_string(),
                "-i",
                "clip.mp4"
            ]
        );
    }
}
