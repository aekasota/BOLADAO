use crate::paths::app_local_dir;
use crate::winproc::{run_hidden_output, ProcessPriority};
use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use tauri::{AppHandle, Emitter};

/// A download of the engines that receives nothing for this long is dropped.
const ENGINE_READ_TIMEOUT: Duration = Duration::from_secs(60);
/// Whole-request limit of the small GitHub API calls and of `SHA2-256SUMS`.
const API_TIMEOUT: Duration = Duration::from_secs(30);

include!(concat!(env!("OUT_DIR"), "/embedded_manifest.rs"));
pub(crate) fn bundled_ytdlp() -> String {
    EMBEDDED_YTDLP_META.version.to_string()
}

const YTDLP_EXE: &str = if cfg!(windows) {
    "yt-dlp.exe"
} else {
    "yt-dlp"
};
const DENO_EXE: &str = if cfg!(windows) { "deno.exe" } else { "deno" };
const FFMPEG_EXE: &str = if cfg!(windows) {
    "ffmpeg.exe"
} else {
    "ffmpeg"
};
const FFPROBE_EXE: &str = if cfg!(windows) {
    "ffprobe.exe"
} else {
    "ffprobe"
};
/// FFmpeg's main executable inside its folder: the Linux build keeps its shared libraries in
/// `lib/`, next to `bin/` (the executables find them through `$ORIGIN/../lib`).
const FFMPEG_MAIN: &str = if cfg!(target_os = "linux") {
    "bin/ffmpeg"
} else {
    FFMPEG_EXE
};
/// yt-dlp release asset for this system: the "onedir" zips on Windows and Linux (they start
/// faster than the single-file builds), the single universal file on macOS.
const YTDLP_ASSET: &str = if cfg!(windows) {
    "yt-dlp_win.zip"
} else if cfg!(target_os = "macos") {
    "yt-dlp_macos"
} else if cfg!(target_arch = "aarch64") {
    "yt-dlp_linux_aarch64.zip"
} else {
    "yt-dlp_linux.zip"
};
/// Name of the executable inside the zip, renamed to `YTDLP_EXE` once installed.
const YTDLP_IN_ZIP: &str = if cfg!(windows) {
    "yt-dlp.exe"
} else if cfg!(target_arch = "aarch64") {
    "yt-dlp_linux_aarch64"
} else {
    "yt-dlp_linux"
};

static YTDLP_TAR_ZST: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/ytdlp.tar.zst"));
static DENO_TAR_ZST: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/deno.tar.zst"));
static FFMPEG_TAR_ZST: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/ffmpeg.tar.zst"));

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstalledManifest {
    pub key: String,
    pub version: String,
    pub archive_sha256: String,
    pub file_count: usize,
    pub total_bytes: u64,
    pub main_exe_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct FfmpegCapabilities {
    pub ffmpeg_version: String,
    pub has_whisper: bool,
    pub has_rubberband: bool,
    pub has_soxr: bool,
    pub has_libass: bool,
    pub has_loudnorm: bool,
    pub has_silenceremove: bool,
    pub has_showwavespic: bool,
    pub has_showspectrumpic: bool,
    pub has_palettegen: bool,
    pub hw_encoders: Vec<String>,
    pub sw_encoders: Vec<String>,
    /// `hw_encoders` is final: every GPU encoder was tested. The test runs in the background
    /// after the engines are ready, so this is `false` for a few seconds on a first start.
    #[serde(default)]
    pub gpu_checked: bool,
    /// Display adapters and drivers the GPU test ran on (empty where the system has no list).
    #[serde(default)]
    pub gpu_identity: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BinsStatusPayload {
    pub ready: bool,
    pub extracting: bool,
    pub stage: String,
    pub component: Option<String>,
    pub progress_pct: f32,
    pub ytdlp_version: String,
    pub ytdlp_previous_version: Option<String>,
    pub ytdlp_channel: String,
    pub deno_version: String,
    pub ffmpeg_version: String,
    pub update_available: Option<String>,
    pub capabilities: FfmpegCapabilities,
    pub error: Option<String>,
}

pub struct BinManager {
    root_dir: PathBuf,
    state: RwLock<BinsStatusPayload>,
    /// The bandwidth limiter's local proxy, once it is running.
    proxy: RwLock<Option<String>>,
    /// Whether the GPU encoder test is still running (conversions wait for it).
    gpu: tokio::sync::watch::Sender<GpuTest>,
    /// Encoders whose test passed its deadline, and how many times they were tested again.
    gpu_retest: parking_lot::Mutex<(Vec<String>, u8)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GpuTest {
    NotStarted,
    Running,
    Done,
}

/// Deadline of each GPU encoder test. An idle GPU answers in under a second and a busy one in a
/// few; past this the encoder counts as unavailable for this session, and nothing is cached.
const GPU_TEST_DEADLINE: Duration = Duration::from_secs(6);
/// GPU encoder tests running at once (NVENC takes several sessions even on consumer cards).
const GPU_TESTS_AT_ONCE: usize = 3;
/// Longest a conversion waits for the GPU test before going on with what is known.
const GPU_WAIT_LIMIT: Duration = Duration::from_secs(30);
/// Times an encoder past its deadline is tested again in a session, when a conversion asks.
const GPU_RETESTS: u8 = 2;

/// Outcome of the GPU encoder test: the encoders that encoded, in the order tested, and the ones
/// whose test passed its deadline or could not start (unknown: neither found nor missing).
struct GpuProbe {
    encoders: Vec<String>,
    unknown: Vec<String>,
}

/// Tests every candidate with `test`, at most `GPU_TESTS_AT_ONCE` at a time and each within
/// `deadline`. A test past its deadline is dropped, which kills its process (its Job Object or
/// process group goes with it). `None` is a test that could not run.
async fn probe_gpu_encoders<F, Fut>(
    candidates: Vec<String>,
    deadline: Duration,
    test: F,
) -> GpuProbe
where
    F: Fn(String) -> Fut,
    Fut: std::future::Future<Output = Option<bool>>,
{
    use futures_util::stream::{self, StreamExt};
    let results: Vec<(String, Option<bool>)> = stream::iter(candidates)
        .map(|encoder| {
            let run = tokio::time::timeout(deadline, test(encoder.clone()));
            async move { (encoder, run.await.ok().flatten()) }
        })
        .buffered(GPU_TESTS_AT_ONCE)
        .collect()
        .await;
    let mut probe = GpuProbe {
        encoders: Vec::new(),
        unknown: Vec::new(),
    };
    for (encoder, answer) in results {
        match answer {
            Some(true) => probe.encoders.push(encoder),
            Some(false) => {}
            None => probe.unknown.push(encoder),
        }
    }
    probe
}

/// Encodes 0.1 s of a blank frame with `encoder` (a GPU one; `-encoders` alone is not proof).
/// `None` when FFmpeg did not start: a busy machine says nothing about the GPU. Conversions wait
/// for this, so it runs at normal priority.
async fn gpu_encoder_works(ffmpeg: &Path, encoder: &str) -> Option<bool> {
    let args = [
        "-hide_banner",
        "-loglevel",
        "error",
        "-f",
        "lavfi",
        "-i",
        "color=s=256x256:d=0.1",
        "-c:v",
        encoder,
        "-f",
        "null",
        "-",
    ]
    .map(OsString::from);
    let (code, _, _) = run_hidden_output(ffmpeg, &args, ProcessPriority::Normal)
        .await
        .ok()?;
    Some(code == 0)
}

/// Display adapters and their driver versions, so a new GPU or driver tests the encoders again.
fn gpu_identity() -> String {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Registry::{
            RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ,
        };
        let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
        let read = |key: &str, value: &str| -> Option<String> {
            let (key, value) = (wide(key), wide(value));
            let mut buf = [0u16; 512];
            let mut size = (buf.len() * 2) as u32;
            // SAFETY: both names end in NUL, and the buffer and its size in bytes match.
            let status = unsafe {
                RegGetValueW(
                    HKEY_LOCAL_MACHINE,
                    key.as_ptr(),
                    value.as_ptr(),
                    RRF_RT_REG_SZ,
                    std::ptr::null_mut(),
                    buf.as_mut_ptr().cast(),
                    &mut size,
                )
            };
            let len = (size as usize / 2).saturating_sub(1).min(buf.len());
            (status == 0).then(|| String::from_utf16_lossy(&buf[..len]))
        };
        let class =
            r"SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}";
        (0..16)
            .filter_map(|i| {
                let key = format!(r"{class}\{i:04}");
                let name = read(&key, "DriverDesc")?;
                Some(format!(
                    "{name}={}",
                    read(&key, "DriverVersion").unwrap_or_default()
                ))
            })
            .collect::<Vec<_>>()
            .join(";")
    }
    #[cfg(target_os = "linux")]
    {
        linux_gpu_identity(Path::new("/"))
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    String::new()
}

/// Linux has no single list, so this joins what changes with a GPU or its driver: the kernel (the
/// Mesa and Intel drivers come with it), NVIDIA's own driver, the GPUs themselves (PCI ones, or
/// the ones built into an ARM chip) and the date of the loader's cache, which is rewritten when a
/// driver library is installed on its own (`libnvidia-encode`, Intel's runtime).
#[cfg(target_os = "linux")]
fn linux_gpu_identity(root: &Path) -> String {
    let first_line = |path: &str| {
        let text = fs::read_to_string(root.join(path)).unwrap_or_default();
        text.lines().next().unwrap_or_default().trim().to_string()
    };
    let mut parts = vec![
        first_line("proc/sys/kernel/osrelease"),
        first_line("proc/driver/nvidia/version"),
        fs::metadata(root.join("etc/ld.so.cache"))
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs().to_string())
            .unwrap_or_default(),
    ];
    // Sorted by content: the renderD numbers can swap between two starts.
    let mut gpus: Vec<String> = fs::read_dir(root.join("sys/class/drm"))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with("renderD"))
        .map(|e| {
            fs::read_to_string(e.path().join("device/uevent"))
                .unwrap_or_default()
                .lines()
                .filter(|l| {
                    ["DRIVER=", "PCI_ID=", "OF_COMPATIBLE_0="]
                        .iter()
                        .any(|k| l.starts_with(k))
                })
                .collect::<Vec<_>>()
                .join(",")
        })
        .collect();
    gpus.sort();
    parts.extend(gpus);
    parts.retain(|p| !p.is_empty());
    parts.join(";")
}

/// The cached capabilities, when this FFmpeg made them on these GPUs and drivers and every GPU
/// test answered.
fn cached_capabilities(
    raw: &str,
    ffmpeg_version: &str,
    gpu_identity: &str,
) -> Option<FfmpegCapabilities> {
    let cached: FfmpegCapabilities = serde_json::from_str(raw).ok()?;
    (cached.ffmpeg_version == ffmpeg_version
        && cached.gpu_checked
        && cached.gpu_identity == gpu_identity)
        .then_some(cached)
}

/// HTTP client of the engine updates: timeouts, so a stuck connection never hangs the update,
/// and the limiter's proxy, so the global bandwidth limit and Game Mode also apply here.
fn engine_client(
    proxy_url: Option<&str>,
    read_timeout: Duration,
) -> Result<reqwest::Client, String> {
    let mut builder = reqwest::Client::builder()
        .user_agent(concat!("Boladao/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(15))
        .read_timeout(read_timeout);
    if let Some(proxy) = proxy_url {
        builder = builder.proxy(reqwest::Proxy::all(proxy).map_err(|e| e.to_string())?);
    }
    builder.build().map_err(|e| e.to_string())
}

impl BinManager {
    pub fn new() -> Arc<Self> {
        Self::with_root(app_local_dir().join("bin"))
    }

    /// Manager for engines kept in `root_dir` instead of the app folder (used by the tests).
    pub fn with_root(root_dir: PathBuf) -> Arc<Self> {
        let _ = fs::create_dir_all(&root_dir);
        let initial = BinsStatusPayload {
            ready: false,
            extracting: false,
            stage: tr!(
                "Verificando motores…",
                "Checking the engines…",
                "Comprobando los motores…"
            ),
            component: None,
            progress_pct: 0.0,
            ytdlp_version: EMBEDDED_YTDLP_META.version.to_string(),
            ytdlp_previous_version: None,
            ytdlp_channel: "stable".to_string(),
            deno_version: EMBEDDED_DENO_META.version.to_string(),
            ffmpeg_version: EMBEDDED_FFMPEG_META.version.to_string(),
            update_available: None,
            capabilities: FfmpegCapabilities::default(),
            error: None,
        };
        Arc::new(Self {
            root_dir,
            state: RwLock::new(initial),
            proxy: RwLock::new(None),
            gpu: tokio::sync::watch::channel(GpuTest::NotStarted).0,
            gpu_retest: parking_lot::Mutex::new((Vec::new(), 0)),
        })
    }

    /// Marks the GPU test as running, in one step with the check: `false` when one already runs.
    fn start_gpu_test(&self) -> bool {
        self.gpu.send_if_modified(|test| {
            if *test == GpuTest::Running {
                return false;
            }
            *test = GpuTest::Running;
            true
        })
    }

    /// Tests elsewhere in the crate: holds the GPU test as running, as on a first start, so a
    /// caller of `capabilities()` waits (`false` when one already runs).
    #[cfg(test)]
    pub(crate) fn hold_gpu_test(&self) -> bool {
        self.start_gpu_test()
    }

    /// Tests elsewhere in the crate: ends the held GPU test with `encoders` found.
    #[cfg(test)]
    pub(crate) fn release_gpu_test(&self, encoders: Vec<String>) {
        self.finish_gpu_test(
            GpuProbe {
                encoders,
                unknown: Vec::new(),
            },
            None,
        );
    }

    /// The encoders to test again, while this session has retests left.
    fn take_retest(&self) -> Vec<String> {
        let mut retest = self.gpu_retest.lock();
        if retest.0.is_empty() || retest.1 >= GPU_RETESTS {
            return Vec::new();
        }
        retest.1 += 1;
        std::mem::take(&mut retest.0)
    }

    /// The FFmpeg capabilities for a conversion. While the GPU test of a first start is still
    /// running it waits for it (at most `GPU_WAIT_LIMIT`), so a conversion right after the window
    /// opens still gets the GPU encoders instead of falling back to the CPU.
    pub async fn capabilities(&self) -> FfmpegCapabilities {
        let mut running = self.gpu.subscribe();
        let _ = tokio::time::timeout(
            GPU_WAIT_LIMIT,
            running.wait_for(|test| *test != GpuTest::Running),
        )
        .await;
        // An encoder whose test passed its deadline gets another chance, now that a conversion
        // needs the answer (at most `GPU_RETESTS` times a session).
        let retest = self.take_retest();
        if !retest.is_empty() {
            if self.start_gpu_test() {
                let ffmpeg = self.ffmpeg_exe();
                let probe = probe_gpu_encoders(retest, GPU_TEST_DEADLINE, |encoder| {
                    let ffmpeg = ffmpeg.clone();
                    async move { gpu_encoder_works(&ffmpeg, &encoder).await }
                })
                .await;
                self.finish_gpu_test(probe, None);
            } else {
                self.gpu_retest.lock().0.extend(retest);
            }
        }
        self.state.read().capabilities.clone()
    }

    /// Records a GPU test (the first or a retest), lets the waiting conversions go and caches
    /// the result once every encoder answered: one past its deadline is unknown, so it is
    /// tested again later instead of cached as missing.
    fn finish_gpu_test(&self, probe: GpuProbe, app: Option<&AppHandle>) {
        let complete = probe.unknown.is_empty();
        self.gpu_retest.lock().0 = probe.unknown;
        let caps = {
            let mut st = self.state.write();
            for encoder in probe.encoders {
                if !st.capabilities.hw_encoders.contains(&encoder) {
                    st.capabilities.hw_encoders.push(encoder);
                }
            }
            st.capabilities.gpu_checked = true;
            st.capabilities.clone()
        };
        self.gpu.send_replace(GpuTest::Done);
        self.emit_state(app);
        if complete {
            self.save_capabilities(&caps);
        }
    }

    fn save_capabilities(&self, caps: &FfmpegCapabilities) {
        if let Ok(json) = serde_json::to_string_pretty(caps) {
            let _ = fs::write(self.ffmpeg_dir().join(".capabilities.json"), json);
        }
    }

    /// Sends the yt-dlp checks and updates through the bandwidth limiter (`limiter.proxy_url()`).
    pub fn set_proxy(&self, proxy_url: Option<String>) {
        *self.proxy.write() = proxy_url;
    }

    fn client(&self) -> Result<reqwest::Client, String> {
        engine_client(self.proxy.read().as_deref(), ENGINE_READ_TIMEOUT)
    }

    pub fn status(&self) -> BinsStatusPayload {
        self.state.read().clone()
    }

    pub fn ytdlp_exe(&self) -> PathBuf {
        let current_ptr = self.root_dir.join("ytdlp").join("current.txt");
        if let Ok(ver) = fs::read_to_string(&current_ptr) {
            let ver = ver.trim();
            if !ver.is_empty() {
                let versioned = self
                    .root_dir
                    .join("ytdlp")
                    .join("versions")
                    .join(ver)
                    .join(YTDLP_EXE);
                if versioned.is_file() {
                    return versioned;
                }
            }
        }
        self.root_dir
            .join("ytdlp")
            .join("versions")
            .join(EMBEDDED_YTDLP_META.version)
            .join(YTDLP_EXE)
    }

    pub fn deno_exe(&self) -> PathBuf {
        self.root_dir.join("deno").join(DENO_EXE)
    }

    /// Folder with `ffmpeg` and `ffprobe` (handed to yt-dlp as `--ffmpeg-location`).
    pub fn ffmpeg_dir(&self) -> PathBuf {
        let dir = self.root_dir.join("ffmpeg");
        if cfg!(target_os = "linux") {
            dir.join("bin")
        } else {
            dir
        }
    }

    pub fn ffmpeg_exe(&self) -> PathBuf {
        self.ffmpeg_dir().join(FFMPEG_EXE)
    }

    pub fn ffprobe_exe(&self) -> PathBuf {
        self.ffmpeg_dir().join(FFPROBE_EXE)
    }

    fn emit_state(&self, app: Option<&AppHandle>) {
        if let Some(h) = app {
            let snapshot = self.state.read().clone();
            let _ = h.emit("bins:status", snapshot);
        }
    }

    /// Checks whether every component is already extracted and valid without hashing 360 MB on boot.
    pub fn needs_extraction(&self) -> bool {
        !self.is_ytdlp_ready()
            || !self.is_simple_component_ready(&EMBEDDED_DENO_META, DENO_EXE)
            || !self.is_simple_component_ready(&EMBEDDED_FFMPEG_META, FFMPEG_MAIN)
    }

    fn is_simple_component_ready(&self, meta: &EmbeddedComponentMeta, main_exe: &str) -> bool {
        let dir = self.root_dir.join(meta.key);
        let manifest_path = dir.join(".manifest.json");
        let exe_path = dir.join(main_exe);
        if !manifest_path.is_file() || !exe_path.is_file() {
            return false;
        }
        let Ok(raw) = fs::read_to_string(&manifest_path) else {
            return false;
        };
        let Ok(installed) = serde_json::from_str::<InstalledManifest>(&raw) else {
            return false;
        };
        let Ok(exe_meta) = fs::metadata(&exe_path) else {
            return false;
        };
        installed.version == meta.version
            && installed.file_count == meta.file_count
            && installed.total_bytes == meta.total_bytes
            && exe_meta.len() == installed.main_exe_bytes
    }

    fn is_ytdlp_ready(&self) -> bool {
        let base = self.root_dir.join("ytdlp");
        let current_ptr = base.join("current.txt");
        if let Ok(cur_ver) = fs::read_to_string(&current_ptr) {
            let cur_ver = cur_ver.trim();
            if !cur_ver.is_empty() {
                let exe = base.join("versions").join(cur_ver).join(YTDLP_EXE);
                // Never overwrite a newer user-updated yt-dlp!
                if exe.is_file() && compare_versions(cur_ver, EMBEDDED_YTDLP_META.version) >= 0 {
                    return true;
                }
            }
        }
        false
    }

    /// Ensures all embedded binaries are extracted atomically and FFmpeg capabilities are probed.
    pub async fn ensure_ready(
        self: &Arc<Self>,
        app: Option<AppHandle>,
        ytdlp_channel: String,
    ) -> Result<(), String> {
        {
            let mut st = self.state.write();
            st.ytdlp_channel = ytdlp_channel;
        }

        let need_ytdlp = !self.is_ytdlp_ready();
        let need_deno = !self.is_simple_component_ready(&EMBEDDED_DENO_META, DENO_EXE);
        let need_ffmpeg = !self.is_simple_component_ready(&EMBEDDED_FFMPEG_META, FFMPEG_MAIN);

        if need_ytdlp || need_deno || need_ffmpeg {
            {
                let mut st = self.state.write();
                st.extracting = true;
                st.ready = false;
                st.stage = tr!(
                    "Preparando os motores…",
                    "Preparing the engines…",
                    "Preparando los motores…"
                );
                st.progress_pct = 0.02;
            }
            self.emit_state(app.as_ref());

            let total_to_extract = (if need_ytdlp {
                EMBEDDED_YTDLP_META.total_bytes
            } else {
                0
            }) + (if need_deno {
                EMBEDDED_DENO_META.total_bytes
            } else {
                0
            }) + (if need_ffmpeg {
                EMBEDDED_FFMPEG_META.total_bytes
            } else {
                0
            });
            let mut extracted_so_far = 0u64;

            let root_clone = self.root_dir.clone();
            let app_clone = app.clone();
            // Perform heavy zstd+tar extraction on a blocking thread with live progress updates.
            // The thread holds its own reference: it keeps running even if this future is dropped.
            let mgr = Arc::clone(self);

            tokio::task::spawn_blocking(move || -> Result<(), String> {
                if need_ytdlp {
                    let target = root_clone
                        .join("ytdlp")
                        .join("versions")
                        .join(EMBEDDED_YTDLP_META.version);
                    extract_tar_zst_atomic(
                        YTDLP_TAR_ZST,
                        &EMBEDDED_YTDLP_META,
                        &target,
                        YTDLP_EXE,
                        &tr!(
                            "Extraindo yt-dlp…",
                            "Extracting yt-dlp…",
                            "Extrayendo yt-dlp…"
                        ),
                        &mut extracted_so_far,
                        total_to_extract,
                        &mgr,
                        app_clone.as_ref(),
                    )?;
                    let ytdlp_base = root_clone.join("ytdlp");
                    let _ = fs::create_dir_all(&ytdlp_base);
                    write_atomic_text(
                        &ytdlp_base.join("current.txt"),
                        EMBEDDED_YTDLP_META.version,
                    )?;
                }

                if need_deno {
                    let target = root_clone.join("deno");
                    extract_tar_zst_atomic(
                        DENO_TAR_ZST,
                        &EMBEDDED_DENO_META,
                        &target,
                        DENO_EXE,
                        &tr!(
                            "Extraindo o Deno…",
                            "Extracting the Deno runtime…",
                            "Extrayendo el runtime de Deno…"
                        ),
                        &mut extracted_so_far,
                        total_to_extract,
                        &mgr,
                        app_clone.as_ref(),
                    )?;
                }

                if need_ffmpeg {
                    let target = root_clone.join("ffmpeg");
                    extract_tar_zst_atomic(
                        FFMPEG_TAR_ZST,
                        &EMBEDDED_FFMPEG_META,
                        &target,
                        FFMPEG_MAIN,
                        &tr!(
                            "Extraindo FFmpeg e FFprobe…",
                            "Extracting FFmpeg and FFprobe…",
                            "Extrayendo FFmpeg y FFprobe…"
                        ),
                        &mut extracted_so_far,
                        total_to_extract,
                        &mgr,
                        app_clone.as_ref(),
                    )?;
                }

                Ok(())
            })
            .await
            .map_err(|e| {
                tr!(
                    "Falha interna na extração: {e}",
                    "Internal extraction failure: {e}",
                    "Fallo interno en la extracción: {e}"
                )
            })??;
        }

        // Read installed versions & rollback availability
        let current_ytdlp = fs::read_to_string(self.root_dir.join("ytdlp").join("current.txt"))
            .map(|s| s.trim().to_string())
            .ok()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| EMBEDDED_YTDLP_META.version.to_string());

        let prev_ytdlp = fs::read_to_string(self.root_dir.join("ytdlp").join("previous.txt"))
            .map(|s| s.trim().to_string())
            .ok()
            .filter(|s| {
                !s.is_empty()
                    && *s != current_ytdlp
                    && self
                        .root_dir
                        .join("ytdlp")
                        .join("versions")
                        .join(s)
                        .join(YTDLP_EXE)
                        .is_file()
            });

        {
            let mut st = self.state.write();
            st.stage = tr!(
                "Conferindo os filtros do FFmpeg…",
                "Checking FFmpeg's filters…",
                "Comprobando los filtros de FFmpeg…"
            );
            st.progress_pct = 0.94;
            st.ytdlp_version = current_ytdlp;
            st.ytdlp_previous_version = prev_ytdlp;
        }
        self.emit_state(app.as_ref());

        // Filters and the encoder list take well under a second. The GPU encoders are tested
        // after the app is ready: on a busy GPU each test can take seconds, and nothing but the
        // conversions needs the answer.
        let (caps, gpu_candidates) = self.load_or_probe_ffmpeg_capabilities().await;
        let test_gpu = !caps.gpu_checked && self.start_gpu_test();
        if caps.gpu_checked {
            self.gpu.send_replace(GpuTest::Done);
        }

        {
            let mut st = self.state.write();
            st.capabilities = caps;
            st.extracting = false;
            st.ready = true;
            st.stage = tr!("Pronto", "Ready", "Listo");
            st.progress_pct = 1.0;
            st.error = None;
        }
        self.emit_state(app.as_ref());

        if test_gpu {
            let bins = Arc::clone(self);
            tokio::spawn(async move {
                let ffmpeg = bins.ffmpeg_exe();
                let probe = probe_gpu_encoders(gpu_candidates, GPU_TEST_DEADLINE, |encoder| {
                    let ffmpeg = ffmpeg.clone();
                    async move { gpu_encoder_works(&ffmpeg, &encoder).await }
                })
                .await;
                bins.finish_gpu_test(probe, app.as_ref());
            });
        }
        Ok(())
    }

    /// The capabilities from the cache, or probed now without the GPU test, with the GPU
    /// encoders that still need it (none when the cache answered).
    async fn load_or_probe_ffmpeg_capabilities(&self) -> (FfmpegCapabilities, Vec<String>) {
        let identity = gpu_identity();
        if let Ok(raw) = fs::read_to_string(self.ffmpeg_dir().join(".capabilities.json")) {
            if let Some(cached) = cached_capabilities(&raw, EMBEDDED_FFMPEG_META.version, &identity)
            {
                return (cached, Vec::new());
            }
        }

        let ff = self.ffmpeg_exe();
        let mut caps = FfmpegCapabilities {
            ffmpeg_version: EMBEDDED_FFMPEG_META.version.to_string(),
            gpu_identity: identity,
            ..Default::default()
        };
        let mut gpu_candidates = Vec::new();
        let mut encoders_listed = false;

        if let Ok((_, stdout, stderr)) = run_hidden_output(
            &ff,
            &[OsString::from("-hide_banner"), OsString::from("-filters")],
            ProcessPriority::BelowNormal,
        )
        .await
        {
            let text = format!("{stdout}\n{stderr}");
            caps.has_whisper = has_token(&text, "whisper");
            caps.has_rubberband = has_token(&text, "rubberband");
            caps.has_libass = has_token(&text, "subtitles") && has_token(&text, "ass");
            caps.has_loudnorm = has_token(&text, "loudnorm");
            caps.has_silenceremove = has_token(&text, "silenceremove");
            caps.has_showwavespic = has_token(&text, "showwavespic");
            caps.has_showspectrumpic = has_token(&text, "showspectrumpic");
            caps.has_palettegen = has_token(&text, "palettegen") && has_token(&text, "paletteuse");
        }

        // `aresample` exists in every build; the SoX resampler only when FFmpeg was built with it.
        let soxr_test = [
            "-hide_banner",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "sine=duration=0.1",
            "-af",
            "aresample=resampler=soxr",
            "-f",
            "null",
            "-",
        ]
        .map(OsString::from);
        caps.has_soxr = matches!(
            run_hidden_output(&ff, &soxr_test, ProcessPriority::BelowNormal).await,
            Ok((0, _, _))
        );

        if let Ok((code, stdout, stderr)) = run_hidden_output(
            &ff,
            &[OsString::from("-hide_banner"), OsString::from("-encoders")],
            ProcessPriority::BelowNormal,
        )
        .await
        {
            encoders_listed = code == 0;
            let text = format!("{stdout}\n{stderr}");
            for sw in [
                "libx264",
                "libx265",
                "libsvtav1",
                "libmp3lame",
                "libopus",
                "flac",
                "alac",
            ] {
                if has_token(&text, sw) {
                    caps.sw_encoders.push(sw.to_string());
                }
            }

            // Do NOT merely trust `-encoders` for GPU encoders; run a 0.1s test encode!
            let candidates = [
                // Apple's own encoder on macOS (Apple Silicon and Intel).
                "h264_videotoolbox",
                "hevc_videotoolbox",
                "h264_nvenc",
                "hevc_nvenc",
                "av1_nvenc",
                "h264_qsv",
                "hevc_qsv",
                "av1_qsv",
                "h264_amf",
                "hevc_amf",
                "av1_amf",
            ];
            gpu_candidates = candidates
                .into_iter()
                .filter(|enc| has_token(&text, enc))
                .map(String::from)
                .collect();
        }

        // Without a GPU encoder in this build there is nothing to test: final and cached now,
        // unless FFmpeg failed to list them, which says nothing about this machine.
        if gpu_candidates.is_empty() {
            caps.gpu_checked = true;
            if encoders_listed {
                self.save_capabilities(&caps);
            }
        }
        (caps, gpu_candidates)
    }

    /// Runs `yt-dlp -v` proving FFmpeg + Deno JS runtime integration.
    pub async fn run_diagnostic(&self) -> Result<String, String> {
        let args = vec![
            OsString::from("-v"),
            OsString::from("--ignore-config"),
            OsString::from("--encoding"),
            OsString::from("utf-8"),
            OsString::from("--color"),
            OsString::from("never"),
            OsString::from("--ffmpeg-location"),
            self.ffmpeg_dir().into_os_string(),
            OsString::from("--js-runtimes"),
            OsString::from(format!("deno:{}", self.deno_exe().display())),
        ];
        let (_, stdout, stderr) =
            run_hidden_output(&self.ytdlp_exe(), &args, ProcessPriority::BelowNormal)
                .await
                .map_err(|e| {
                    tr!(
                        "Falha ao executar yt-dlp -v: {e}",
                        "Couldn't run yt-dlp -v: {e}",
                        "No se pudo ejecutar yt-dlp -v: {e}"
                    )
                })?;
        let combined = format!("{stdout}\n{stderr}");
        let relevant: Vec<&str> = combined
            .lines()
            .filter(|l| l.starts_with("[debug]") || l.contains("version"))
            .collect();
        Ok(relevant.join("\n"))
    }

    /// Returns cached searchable list of extractors from `yt-dlp --list-extractors`.
    pub async fn list_supported_sites(&self) -> Result<Vec<String>, String> {
        let ver = self.state.read().ytdlp_version.clone();
        let cache_path = self
            .root_dir
            .join("ytdlp")
            .join(format!("extractors-{ver}.json"));
        if let Ok(raw) = fs::read_to_string(&cache_path) {
            if let Ok(list) = serde_json::from_str::<Vec<String>>(&raw) {
                return Ok(list);
            }
        }

        let args = vec![
            OsString::from("--ignore-config"),
            OsString::from("--list-extractors"),
        ];
        let (code, stdout, stderr) =
            run_hidden_output(&self.ytdlp_exe(), &args, ProcessPriority::BelowNormal)
                .await
                .map_err(|e| {
                    tr!(
                        "Falha ao listar os extratores: {e}",
                        "Couldn't list the extractors: {e}",
                        "No se pudieron listar los extractores: {e}"
                    )
                })?;
        if code != 0 {
            return Err(format!("yt-dlp retornou erro ({code}): {stderr}"));
        }

        let list: Vec<String> = stdout
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.ends_with("(CURRENTLY BROKEN)"))
            .map(ToOwned::to_owned)
            .collect();

        if let Ok(json) = serde_json::to_string(&list) {
            let _ = fs::write(&cache_path, json);
        }
        Ok(list)
    }

    /// Silent check against GitHub Releases (`stable` or `nightly`).
    pub async fn check_ytdlp_update(&self, channel: &str) -> Result<Option<String>, String> {
        let repo = if channel == "nightly" {
            "yt-dlp/yt-dlp-nightly-builds"
        } else {
            "yt-dlp/yt-dlp"
        };
        let url = format!("https://api.github.com/repos/{repo}/releases/latest");
        let client = self.client()?;

        #[derive(Deserialize)]
        struct GhRelease {
            tag_name: String,
        }

        let rel: GhRelease = client
            .get(&url)
            .timeout(API_TIMEOUT)
            .send()
            .await
            .map_err(|e| {
                tr!(
                    "Sem conexão para checar atualização: {e}",
                    "No connection to check for updates: {e}",
                    "Sin conexión para buscar actualizaciones: {e}"
                )
            })?
            .error_for_status()
            .map_err(|e| {
                tr!(
                    "GitHub API respondeu com erro: {e}",
                    "The GitHub API returned an error: {e}",
                    "La API de GitHub respondió con un error: {e}"
                )
            })?
            .json()
            .await
            .map_err(|e| {
                tr!(
                    "Resposta inválida do GitHub: {e}",
                    "Invalid response from GitHub: {e}",
                    "Respuesta no válida de GitHub: {e}"
                )
            })?;

        let cur = self.state.read().ytdlp_version.clone();
        if compare_versions(&rel.tag_name, &cur) > 0 {
            self.state.write().update_available = Some(rel.tag_name.clone());
            Ok(Some(rel.tag_name))
        } else {
            self.state.write().update_available = None;
            Ok(None)
        }
    }

    /// Updates `yt-dlp` with this system's release asset (`YTDLP_ASSET`), verifies `SHA2-256SUMS`,
    /// preserves previous version for rollback, and swaps atomically.
    pub async fn update_ytdlp(
        &self,
        channel: &str,
        app: Option<&AppHandle>,
    ) -> Result<String, String> {
        let repo = if channel == "nightly" {
            "yt-dlp/yt-dlp-nightly-builds"
        } else {
            "yt-dlp/yt-dlp"
        };
        let api_url = format!("https://api.github.com/repos/{repo}/releases/latest");
        let client = self.client()?;

        #[derive(Deserialize)]
        struct GhAsset {
            name: String,
            browser_download_url: String,
        }
        #[derive(Deserialize)]
        struct GhRelease {
            tag_name: String,
            assets: Vec<GhAsset>,
        }

        let rel: GhRelease = client
            .get(&api_url)
            .timeout(API_TIMEOUT)
            .send()
            .await
            .map_err(|e| {
                tr!(
                    "Erro ao consultar o GitHub: {e}",
                    "Error querying GitHub: {e}",
                    "Error al consultar GitHub: {e}"
                )
            })?
            .error_for_status()
            .map_err(|e| {
                tr!(
                    "Erro na API do GitHub: {e}",
                    "GitHub API error: {e}",
                    "Error en la API de GitHub: {e}"
                )
            })?
            .json()
            .await
            .map_err(|e| {
                tr!(
                    "JSON inválido do GitHub: {e}",
                    "Invalid JSON from GitHub: {e}",
                    "JSON no válido de GitHub: {e}"
                )
            })?;

        let zip_asset = rel
            .assets
            .iter()
            .find(|a| a.name == YTDLP_ASSET)
            .ok_or_else(|| {
                tr!(
                    "Asset {YTDLP_ASSET} não encontrado na release.",
                    "{YTDLP_ASSET} asset not found in the release.",
                    "No se encontró {YTDLP_ASSET} en la versión publicada."
                )
            })?;
        let sums_asset = rel
            .assets
            .iter()
            .find(|a| a.name == "SHA2-256SUMS")
            .ok_or_else(|| {
                tr!(
                    "Arquivo SHA2-256SUMS não encontrado na release.",
                    "SHA2-256SUMS file not found in the release.",
                    "No se encontró el archivo SHA2-256SUMS en la versión publicada."
                )
            })?;

        let sums_text = client
            .get(&sums_asset.browser_download_url)
            .timeout(API_TIMEOUT)
            .send()
            .await
            .map_err(|e| {
                tr!(
                    "Falha ao baixar o SHA2-256SUMS: {e}",
                    "Couldn't download SHA2-256SUMS: {e}",
                    "No se pudo descargar SHA2-256SUMS: {e}"
                )
            })?
            .error_for_status()
            .map_err(|e| {
                tr!(
                    "Erro HTTP em SHA2-256SUMS: {e}",
                    "HTTP error on SHA2-256SUMS: {e}",
                    "Error HTTP en SHA2-256SUMS: {e}"
                )
            })?
            .text()
            .await
            .map_err(|e| e.to_string())?;

        let expected_sha = sums_text
            .lines()
            .find_map(|line| {
                let mut parts = line.split_whitespace();
                let hash = parts.next()?;
                let fname = parts.next()?.trim_start_matches('*');
                if fname == YTDLP_ASSET {
                    Some(hash.to_ascii_lowercase())
                } else {
                    None
                }
            })
            .ok_or_else(|| {
                tr!(
                    "Hash do {YTDLP_ASSET} ausente em SHA2-256SUMS.",
                    "{YTDLP_ASSET} hash missing from SHA2-256SUMS.",
                    "Falta el hash de {YTDLP_ASSET} en SHA2-256SUMS."
                )
            })?;

        let zip_bytes = client
            .get(&zip_asset.browser_download_url)
            .send()
            .await
            .map_err(|e| {
                tr!(
                    "Falha ao baixar {YTDLP_ASSET}: {e}",
                    "Couldn't download {YTDLP_ASSET}: {e}",
                    "No se pudo descargar {YTDLP_ASSET}: {e}"
                )
            })?
            .error_for_status()
            .map_err(|e| {
                tr!(
                    "Erro HTTP ao baixar {YTDLP_ASSET}: {e}",
                    "HTTP error downloading {YTDLP_ASSET}: {e}",
                    "Error HTTP al descargar {YTDLP_ASSET}: {e}"
                )
            })?
            .bytes()
            .await
            .map_err(|e| format!("Download interrompido: {e}"))?;

        let mut hasher = Sha256::new();
        hasher.update(&zip_bytes);
        let actual_sha = hex::encode(hasher.finalize());
        if actual_sha != expected_sha {
            return Err(tr!(
                "A verificação SHA-256 falhou. Esperado {expected_sha}, recebido {actual_sha}.",
                "SHA-256 check failed. Expected {expected_sha}, got {actual_sha}.",
                "Falló la verificación SHA-256. Se esperaba {expected_sha} y se recibió {actual_sha}."
            ));
        }

        let new_ver = rel.tag_name.clone();
        // The tag names a folder: only plain version characters, never a path.
        if new_ver.is_empty()
            || new_ver.starts_with('.')
            || !new_ver
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-' | b'_'))
        {
            return Err(tr!(
                "Versão inválida na release do yt-dlp.",
                "Invalid version in the yt-dlp release.",
                "La versión publicada de yt-dlp no es válida."
            ));
        }
        let versions_dir = self.root_dir.join("ytdlp").join("versions");
        let dest_dir = versions_dir.join(&new_ver);
        let tmp_dir = versions_dir.join(format!("{new_ver}.tmp-{}", std::process::id()));

        let zip_vec = zip_bytes.to_vec();
        let dest_clone = dest_dir.clone();
        let tmp_clone = tmp_dir.clone();
        tokio::task::spawn_blocking(move || -> Result<(), String> {
            if tmp_clone.exists() {
                let _ = fs::remove_dir_all(&tmp_clone);
            }
            fs::create_dir_all(&tmp_clone).map_err(|e| e.to_string())?;
            // macOS: a single executable file.
            if !YTDLP_ASSET.ends_with(".zip") {
                let exe = tmp_clone.join(YTDLP_EXE);
                fs::write(&exe, &zip_vec).map_err(|e| e.to_string())?;
                set_unix_mode(&exe, 0o755)?;
                if dest_clone.exists() {
                    let _ = fs::remove_dir_all(&dest_clone);
                }
                return fs::rename(&tmp_clone, &dest_clone).map_err(|e| e.to_string());
            }
            unpack_zip(zip_vec, &tmp_clone)?;

            // Locate folder containing the executable in case zip had a wrapper subdir
            let actual_root = find_file_parent(&tmp_clone, YTDLP_IN_ZIP).ok_or_else(|| {
                tr!(
                    "Executável do yt-dlp ausente no zip baixado.",
                    "The yt-dlp executable is missing from the downloaded zip.",
                    "Falta el ejecutable de yt-dlp en el zip descargado."
                )
            })?;
            if YTDLP_IN_ZIP != YTDLP_EXE {
                fs::rename(actual_root.join(YTDLP_IN_ZIP), actual_root.join(YTDLP_EXE))
                    .map_err(|e| e.to_string())?;
            }
            set_unix_mode(&actual_root.join(YTDLP_EXE), 0o755)?;

            if dest_clone.exists() {
                let _ = fs::remove_dir_all(&dest_clone);
            }
            if actual_root == tmp_clone {
                fs::rename(&tmp_clone, &dest_clone).map_err(|e| e.to_string())?;
            } else {
                fs::rename(&actual_root, &dest_clone).map_err(|e| e.to_string())?;
                let _ = fs::remove_dir_all(&tmp_clone);
            }
            Ok(())
        })
        .await
        .map_err(|e| e.to_string())??;

        let ytdlp_base = self.root_dir.join("ytdlp");
        let cur_ver = self.state.read().ytdlp_version.clone();
        if cur_ver != new_ver {
            let _ = write_atomic_text(&ytdlp_base.join("previous.txt"), &cur_ver);
        }
        write_atomic_text(&ytdlp_base.join("current.txt"), &new_ver)?;

        {
            let mut st = self.state.write();
            if cur_ver != new_ver {
                st.ytdlp_previous_version = Some(cur_ver);
            }
            st.ytdlp_version = new_ver.clone();
            st.ytdlp_channel = channel.to_string();
            st.update_available = None;
        }
        self.emit_state(app);
        Ok(new_ver)
    }

    /// Atomically rolls back `yt-dlp` to the previous saved version.
    pub fn rollback_ytdlp(&self, app: Option<&AppHandle>) -> Result<String, String> {
        let ytdlp_base = self.root_dir.join("ytdlp");
        let prev_path = ytdlp_base.join("previous.txt");
        let prev_ver = fs::read_to_string(&prev_path).map_err(|_| {
            tr!(
                "Nenhuma versão anterior salva para restaurar.",
                "No previous version saved to restore.",
                "No hay una versión anterior guardada para restaurar."
            )
        })?;
        let prev_ver = prev_ver.trim().to_string();
        let prev_exe = ytdlp_base.join("versions").join(&prev_ver).join(YTDLP_EXE);
        if !prev_exe.is_file() {
            return Err(tr!(
                "Binário da versão anterior ({prev_ver}) não está mais no disco.",
                "The previous version binary ({prev_ver}) is no longer on disk.",
                "El binario de la versión anterior ({prev_ver}) ya no está en el disco."
            ));
        }

        write_atomic_text(&ytdlp_base.join("current.txt"), &prev_ver)?;
        let _ = fs::remove_file(&prev_path);

        {
            let mut st = self.state.write();
            st.ytdlp_version = prev_ver.clone();
            st.ytdlp_previous_version = None;
        }
        self.emit_state(app);
        Ok(prev_ver)
    }
}

/// Message for an archive entry that would land outside its folder or on a device name.
fn unsafe_entry(entry: &Path) -> String {
    let entry = entry.display();
    tr!(
        "O pacote tem uma entrada fora da pasta de destino: {entry}",
        "The package has an entry outside the destination folder: {entry}",
        "El paquete tiene una entrada fuera de la carpeta de destino: {entry}"
    )
}

/// A name Windows reads as a device (`CON`, `NUL`, `COM1`, `LPT1`… with any extension), or alters:
/// trailing dots and spaces are dropped, and `name:stream` writes a hidden data stream.
fn reserved_name(name: &std::ffi::OsStr) -> bool {
    let name = name.to_string_lossy();
    if cfg!(windows) && (name.ends_with('.') || name.ends_with(' ') || name.contains(':')) {
        return true;
    }
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    let numbered = ["COM", "LPT"].iter().any(|prefix| {
        stem.strip_prefix(prefix).is_some_and(|n| {
            matches!(n, "¹" | "²" | "³") || (n.len() == 1 && n.as_bytes()[0].is_ascii_digit())
        })
    });
    numbered
        || matches!(
            stem.as_str(),
            "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
        )
}

/// Where an archive entry goes inside `dest`, decided on the parsed path components: only plain
/// names (and `.`, ignored) are accepted, never a root, a drive or UNC prefix, `..` or a reserved
/// name. Everything the archive writes stays under `dest`.
fn contained_path(dest: &Path, entry: &Path) -> Result<PathBuf, String> {
    let mut out = dest.to_path_buf();
    let mut names = 0;
    for component in entry.components() {
        match component {
            std::path::Component::Normal(name) if !reserved_name(name) => {
                out.push(name);
                names += 1;
            }
            std::path::Component::CurDir => {}
            _ => return Err(unsafe_entry(entry)),
        }
    }
    if names == 0 {
        return Err(unsafe_entry(entry));
    }
    Ok(out)
}

/// Whether writing `out_path` would go through a link made by an earlier entry: a folder on the
/// way or the entry itself. A link's target is checked on its components, which only holds when
/// no folder on the way is a link (a chain of links could otherwise leave `dest`).
fn goes_through_a_link(dest: &Path, out_path: &Path) -> bool {
    let Ok(inside) = out_path.strip_prefix(dest) else {
        return true;
    };
    let mut at = dest.to_path_buf();
    inside.components().any(|component| {
        at.push(component);
        fs::symlink_metadata(&at).is_ok_and(|meta| meta.file_type().is_symlink())
    })
}

/// Whether a link at `link` (inside `dest`) pointing to `target` stays inside `dest`, resolved
/// on the components, as the system resolves it from the link's folder.
fn link_stays_inside(dest: &Path, link: &Path, target: &Path) -> bool {
    let Ok(from) = link.parent().unwrap_or(dest).strip_prefix(dest) else {
        return false;
    };
    let mut depth = from.components().count();
    for component in target.components() {
        match component {
            std::path::Component::Normal(name) if !reserved_name(name) => depth += 1,
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir if depth > 0 => depth -= 1,
            _ => return false,
        }
    }
    true
}

/// Writes the entries of the zip in `bytes` into `dest`.
fn unpack_zip(bytes: Vec<u8>, dest: &Path) -> Result<(), String> {
    let mut archive =
        zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|e| e.to_string())?;
    for i in 0..archive.len() {
        let mut file = archive.by_index(i).map_err(|e| e.to_string())?;
        let name = PathBuf::from(file.name());
        let out_path = contained_path(dest, &name)?;
        if goes_through_a_link(dest, &out_path) {
            return Err(unsafe_entry(&name));
        }
        if file.is_symlink() {
            let mut target = String::new();
            file.read_to_string(&mut target)
                .map_err(|e| e.to_string())?;
            if !link_stays_inside(dest, &out_path, Path::new(&target)) {
                return Err(unsafe_entry(&name));
            }
            if let Some(p) = out_path.parent() {
                fs::create_dir_all(p).map_err(|e| e.to_string())?;
            }
            #[cfg(unix)]
            std::os::unix::fs::symlink(&target, &out_path).map_err(|e| e.to_string())?;
            // The Windows packages have no links; one there is not ours.
            #[cfg(not(unix))]
            return Err(unsafe_entry(&name));
        } else if file.is_dir() {
            fs::create_dir_all(&out_path).map_err(|e| e.to_string())?;
        } else {
            if let Some(p) = out_path.parent() {
                fs::create_dir_all(p).map_err(|e| e.to_string())?;
            }
            let mut out_file = File::create(&out_path).map_err(|e| e.to_string())?;
            std::io::copy(&mut file, &mut out_file).map_err(|e| e.to_string())?;
            if let Some(mode) = file.unix_mode() {
                set_unix_mode(&out_path, mode)?;
            }
        }
    }
    Ok(())
}

/// Writes the entries of the tar in `reader` into `dest`, reporting each written chunk to
/// `progress`.
fn unpack_tar(
    reader: impl Read,
    key: &str,
    dest: &Path,
    mut progress: impl FnMut(u64),
) -> Result<(), String> {
    let mut archive = tar::Archive::new(reader);
    let entries = archive.entries().map_err(|e| {
        tr!(
            "Erro ao ler o tar {key}: {e}",
            "Error reading tar {key}: {e}",
            "Error al leer tar {key}: {e}"
        )
    })?;

    for entry_res in entries {
        let mut entry = entry_res.map_err(|e| format!("Entrada tar corrompida: {e}"))?;
        let rel_path = entry
            .path()
            .map_err(|e| {
                tr!(
                    "Caminho tar inválido: {e}",
                    "Invalid tar path: {e}",
                    "Ruta tar no válida: {e}"
                )
            })?
            .into_owned();
        let out_path = contained_path(dest, &rel_path)?;
        match entry.header().entry_type() {
            tar::EntryType::Regular | tar::EntryType::Continuous => {}
            tar::EntryType::Directory => {
                fs::create_dir_all(&out_path).map_err(|e| e.to_string())?;
                continue;
            }
            // The engine archives are packed without links (build.rs follows them), so a link,
            // a device or a pipe here is not ours.
            _ => return Err(unsafe_entry(&rel_path)),
        }
        if let Some(p) = out_path.parent() {
            fs::create_dir_all(p).map_err(|e| {
                tr!(
                    "Erro ao criar a pasta: {e}",
                    "Error creating the directory: {e}",
                    "Error al crear el directorio: {e}"
                )
            })?;
        }
        let mut out_file = File::create(&out_path).map_err(|e| {
            let path = out_path.display();
            tr!(
                "Erro ao criar {path}: {e}",
                "Error creating {path}: {e}",
                "Error al crear {path}: {e}"
            )
        })?;
        let mut buf = [0u8; 64 * 1024];
        loop {
            let n = entry.read(&mut buf).map_err(|e| {
                tr!(
                    "Erro ao descomprimir {key}: {e}",
                    "Error decompressing {key}: {e}",
                    "Error al descomprimir {key}: {e}"
                )
            })?;
            if n == 0 {
                break;
            }
            std::io::Write::write_all(&mut out_file, &buf[..n]).map_err(|e| {
                tr!(
                    "Erro ao gravar no disco: {e}",
                    "Error writing to disk: {e}",
                    "Error al escribir en el disco: {e}"
                )
            })?;
            progress(n as u64);
        }
        // Linux and macOS: the executables keep the permission they were packed with.
        if cfg!(unix) {
            if let Ok(mode) = entry.header().mode() {
                set_unix_mode(&out_path, mode)?;
            }
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn extract_tar_zst_atomic(
    compressed: &[u8],
    meta: &EmbeddedComponentMeta,
    dest_dir: &Path,
    main_exe_name: &str,
    stage_label: &str,
    extracted_so_far: &mut u64,
    total_to_extract: u64,
    mgr: &BinManager,
    app: Option<&AppHandle>,
) -> Result<(), String> {
    let parent = dest_dir.parent().ok_or_else(|| {
        tr!(
            "Caminho inválido para extração",
            "Invalid extraction path",
            "Ruta de extracción no válida"
        )
    })?;
    fs::create_dir_all(parent).map_err(|e| {
        tr!(
            "Erro ao criar a pasta superior: {e}",
            "Error creating the parent folder: {e}",
            "Error al crear la carpeta superior: {e}"
        )
    })?;

    let sibling_tmp = parent.join(format!(
        "{}.extracting-{}",
        dest_dir.file_name().unwrap_or_default().to_string_lossy(),
        std::process::id()
    ));
    if sibling_tmp.exists() {
        let _ = fs::remove_dir_all(&sibling_tmp);
    }
    fs::create_dir_all(&sibling_tmp).map_err(|e| {
        tr!(
            "Erro ao criar a pasta temporária: {e}",
            "Error creating the temp folder: {e}",
            "Error al crear la carpeta temporal: {e}"
        )
    })?;

    {
        let mut st = mgr.state.write();
        st.stage = stage_label.to_string();
        st.component = Some(meta.key.to_string());
    }
    mgr.emit_state(app);

    let decoder = zstd::stream::read::Decoder::new(BufReader::new(compressed)).map_err(|e| {
        let key = &meta.key;
        tr!(
            "Erro ao abrir o zstd {key}: {e}",
            "Error opening zstd {key}: {e}",
            "Error al abrir zstd {key}: {e}"
        )
    })?;
    let mut last_emit_bytes = *extracted_so_far;
    unpack_tar(decoder, meta.key, &sibling_tmp, |n| {
        *extracted_so_far += n;
        if *extracted_so_far - last_emit_bytes >= 3 * 1024 * 1024 {
            last_emit_bytes = *extracted_so_far;
            let pct = if total_to_extract > 0 {
                0.04 + 0.88 * (*extracted_so_far as f32 / total_to_extract as f32)
            } else {
                0.5
            };
            mgr.state.write().progress_pct = pct.min(0.92);
            mgr.emit_state(app);
        }
    })?;

    let main_exe_path = sibling_tmp.join(main_exe_name);
    let main_exe_bytes = fs::metadata(&main_exe_path)
        .map_err(|e| {
            tr!(
                "Executável principal {main_exe_name} ausente após extração: {e}",
                "Main executable {main_exe_name} missing after extraction: {e}",
                "Falta el ejecutable principal {main_exe_name} después de la extracción: {e}"
            )
        })?
        .len();

    let installed = InstalledManifest {
        key: meta.key.to_string(),
        version: meta.version.to_string(),
        archive_sha256: meta.archive_sha256.to_string(),
        file_count: meta.file_count,
        total_bytes: meta.total_bytes,
        main_exe_bytes,
    };
    let manifest_json = serde_json::to_string_pretty(&installed).map_err(|e| e.to_string())?;
    fs::write(sibling_tmp.join(".manifest.json"), manifest_json).map_err(|e| {
        tr!(
            "Erro ao gravar o manifesto: {e}",
            "Error writing the manifest: {e}",
            "Error al escribir el manifiesto: {e}"
        )
    })?;

    if dest_dir.exists() {
        let backup = parent.join(format!(
            "{}.old-{}",
            dest_dir.file_name().unwrap_or_default().to_string_lossy(),
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&backup);
        fs::rename(dest_dir, &backup).map_err(|e| {
            let dir = dest_dir.display();
            tr!(
                "Binário em uso, não foi possível substituir {dir}: {e}",
                "Binary in use, couldn't replace {dir}: {e}",
                "Binario en uso, no se pudo reemplazar {dir}: {e}"
            )
        })?;
        fs::rename(&sibling_tmp, dest_dir).map_err(|e| {
            tr!(
                "Erro ao mover a pasta extraída: {e}",
                "Error moving the extracted folder: {e}",
                "Error al mover la carpeta extraída: {e}"
            )
        })?;
        let _ = fs::remove_dir_all(&backup);
    } else {
        fs::rename(&sibling_tmp, dest_dir).map_err(|e| {
            tr!(
                "Erro ao ativar a pasta extraída: {e}",
                "Error activating the extracted folder: {e}",
                "Error al activar la carpeta extraída: {e}"
            )
        })?;
    }

    Ok(())
}

fn write_atomic_text(path: &Path, content: &str) -> Result<(), String> {
    let tmp = path.with_extension(format!("tmp-{}", std::process::id()));
    fs::write(&tmp, content).map_err(|e| {
        let path = tmp.display();
        tr!(
            "Erro ao gravar {path}: {e}",
            "Error writing {path}: {e}",
            "Error al escribir {path}: {e}"
        )
    })?;
    // `fs::rename` replaces the old file in one step; deleting it first would open a window in
    // which a crash leaves no file at all.
    fs::rename(&tmp, path).map_err(|e| {
        let path = path.display();
        tr!(
            "Erro ao mover {path}: {e}",
            "Error moving {path}: {e}",
            "Error al mover {path}: {e}"
        )
    })
}

fn find_file_parent(dir: &Path, target_file: &str) -> Option<PathBuf> {
    if dir.join(target_file).is_file() {
        return Some(dir.to_path_buf());
    }
    let entries = fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            if let Some(found) = find_file_parent(&p, target_file) {
                return Some(found);
            }
        }
    }
    None
}

fn has_token(text: &str, name: &str) -> bool {
    text.lines()
        .any(|line| line.split_whitespace().any(|tok| tok == name))
}

/// Compares CalVer / SemVer version strings (`2026.11.01` vs `2026.10.26`, `v2.9.8` vs `2.9.7`).
pub fn compare_versions(a: &str, b: &str) -> i32 {
    let parse_nums = |s: &str| -> Vec<u64> {
        s.trim()
            .trim_start_matches('v')
            .split(|c: char| !c.is_ascii_digit())
            .filter(|p| !p.is_empty())
            .filter_map(|p| p.parse::<u64>().ok())
            .collect()
    };
    let va = parse_nums(a);
    let vb = parse_nums(b);
    let max_len = va.len().max(vb.len());
    for i in 0..max_len {
        let na = va.get(i).copied().unwrap_or(0);
        let nb = vb.get(i).copied().unwrap_or(0);
        if na > nb {
            return 1;
        }
        if na < nb {
            return -1;
        }
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_ytdlp_calver_correctly() {
        assert_eq!(compare_versions("2026.11.18", "2026.10.26"), 1);
        assert_eq!(compare_versions("2026.10.26", "2026.10.26"), 0);
        assert_eq!(compare_versions("2025.12.01", "2026.01.01"), -1);
        assert_eq!(compare_versions("2026.10.26.232815", "2026.10.26"), 1);
    }

    /// A tar with one entry whose name (and link target) go raw into the header, as a hostile
    /// archive would have them: `tar::Builder` refuses to write such names itself.
    fn raw_tar(name: &str, kind: tar::EntryType, link: Option<&str>) -> Vec<u8> {
        let data: &[u8] = if kind == tar::EntryType::Regular {
            b"conteudo"
        } else {
            b""
        };
        let mut header = tar::Header::new_gnu();
        {
            let gnu = header.as_gnu_mut().unwrap();
            gnu.name[..name.len()].copy_from_slice(name.as_bytes());
            if let Some(link) = link {
                gnu.linkname[..link.len()].copy_from_slice(link.as_bytes());
            }
        }
        header.set_entry_type(kind);
        header.set_size(data.len() as u64);
        header.set_mode(0o644);
        header.set_cksum();
        let mut builder = tar::Builder::new(Vec::new());
        builder.append(&header, data).unwrap();
        builder.into_inner().unwrap()
    }

    fn zip_of(entries: &[(&str, Option<&str>)]) -> Vec<u8> {
        use std::io::Write;
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        let mut writer = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for (name, link) in entries {
            match link {
                Some(target) => writer.add_symlink(*name, *target, options).unwrap(),
                None => {
                    writer.start_file(*name, options).unwrap();
                    writer.write_all(b"conteudo").unwrap();
                }
            }
        }
        writer.finish().unwrap().into_inner()
    }

    #[test]
    fn an_engine_archive_never_writes_outside_its_folder() {
        use tar::EntryType::{Link, Regular, Symlink};
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("destino");
        fs::create_dir(&dest).unwrap();
        let mut hostile = vec![
            ("../fora.txt", Regular, None),
            ("/abs.txt", Regular, None),
            ("a/../../fora.txt", Regular, None),
            ("link", Symlink, Some("../fora.txt")),
            ("hard", Link, Some("../fora.txt")),
            ("CON", Regular, None),
            ("bin/aux.txt", Regular, None),
            ("lpt1", Regular, None),
        ];
        if cfg!(windows) {
            hostile.extend([
                ("C:fora.txt", Regular, None),
                ("\\\\servidor\\c$\\fora.txt", Regular, None),
                ("x.txt:fluxo", Regular, None),
            ]);
        }
        for (name, kind, link) in hostile {
            let archive = raw_tar(name, kind, link);
            let unpacked = unpack_tar(std::io::Cursor::new(archive), "teste", &dest, |_| {});
            assert!(unpacked.is_err(), "{name} was accepted");
        }
        assert!(!dir.path().join("fora.txt").exists(), "a file escaped");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn an_engine_archive_unpacks_its_own_files() {
        let dir = tempfile::tempdir().unwrap();
        let mut builder = tar::Builder::new(Vec::new());
        let mut header = tar::Header::new_gnu();
        header.set_size(8);
        header.set_mode(0o755);
        header.set_cksum();
        builder
            .append_data(&mut header, "bin/./ffmpeg", &b"conteudo"[..])
            .unwrap();
        let mut folder = tar::Header::new_gnu();
        folder.set_entry_type(tar::EntryType::Directory);
        folder.set_size(0);
        folder.set_mode(0o755);
        folder.set_cksum();
        builder.append_data(&mut folder, "lib", &b""[..]).unwrap();
        let archive = builder.into_inner().unwrap();
        let mut written = 0;
        unpack_tar(std::io::Cursor::new(archive), "teste", dir.path(), |n| {
            written += n
        })
        .unwrap();
        assert_eq!(
            fs::read(dir.path().join("bin").join("ffmpeg")).unwrap(),
            b"conteudo"
        );
        assert!(dir.path().join("lib").is_dir());
        assert_eq!(written, 8);
    }

    #[test]
    fn a_ytdlp_update_never_writes_outside_its_folder() {
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("destino");
        fs::create_dir(&dest).unwrap();
        for entries in [
            vec![("../fora.txt", None)],
            vec![("/abs.txt", None)],
            vec![("yt-dlp/../../fora.txt", None)],
            vec![("nul", None)],
            vec![("yt-dlp/link", Some("../../fora.txt"))],
            vec![("yt-dlp/link", Some("/etc/passwd"))],
        ] {
            let name = entries[0].0;
            assert!(
                unpack_zip(zip_of(&entries), &dest).is_err(),
                "{name} was accepted"
            );
        }
        assert!(!dir.path().join("fora.txt").exists(), "a file escaped");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    /// Each link alone stays inside, but the second is made inside the first, so resolving its
    /// target on the text would be wrong (W3-m2).
    #[cfg(unix)]
    #[test]
    fn a_ytdlp_update_never_follows_a_chain_of_links_out_of_its_folder() {
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("destino");
        fs::create_dir(&dest).unwrap();
        let chain = [
            ("a/b", Some("..")),
            ("a/b/c", Some("..")),
            ("a/b/c/fora.txt", None),
        ];
        assert!(unpack_zip(zip_of(&chain), &dest).is_err());
        let through = [("l", Some(".")), ("l/x.txt", None)];
        assert!(unpack_zip(zip_of(&through), &dir.path().join("outro")).is_err());
        assert!(!dir.path().join("fora.txt").exists());
    }

    /// The update must bring the build of this processor, the same one the package embeds.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_ytdlp_update_brings_the_build_of_this_processor() {
        let manifest = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!(
            "../vendor/{}-unknown-linux-gnu.json",
            std::env::consts::ARCH
        ));
        let manifest: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(manifest).unwrap()).unwrap();
        assert_eq!(manifest["ytdlp"]["asset"], YTDLP_ASSET);
        assert_eq!(YTDLP_ASSET.strip_suffix(".zip"), Some(YTDLP_IN_ZIP));
    }

    #[test]
    fn a_ytdlp_update_unpacks_its_own_files() {
        let dir = tempfile::tempdir().unwrap();
        let mut entries = vec![("yt-dlp/yt-dlp", None), ("yt-dlp/_internal/a.so", None)];
        if cfg!(unix) {
            // The Linux zip links its libraries to each other, inside the folder.
            entries.push(("yt-dlp/_internal/b.so", Some("a.so")));
        }
        unpack_zip(zip_of(&entries), dir.path()).unwrap();
        assert_eq!(
            fs::read(dir.path().join("yt-dlp").join("yt-dlp")).unwrap(),
            b"conteudo"
        );
        if cfg!(unix) {
            let link = dir.path().join("yt-dlp").join("_internal").join("b.so");
            assert_eq!(fs::read(link).unwrap(), b"conteudo");
        }
    }

    #[tokio::test]
    async fn gpu_tests_run_three_at_once_and_each_within_its_deadline() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let running = Arc::new(AtomicUsize::new(0));
        let most = Arc::new(AtomicUsize::new(0));
        let candidates = ["ok1", "bad", "slow", "ok2", "slow2", "bad2", "ok3"]
            .map(String::from)
            .to_vec();
        let started = std::time::Instant::now();
        /// Counts a test as running until it ends or is dropped at its deadline.
        struct Running(Arc<AtomicUsize>);
        impl Drop for Running {
            fn drop(&mut self) {
                self.0.fetch_sub(1, Ordering::SeqCst);
            }
        }
        let probe = probe_gpu_encoders(candidates, Duration::from_millis(300), |enc| {
            let (running, most) = (running.clone(), most.clone());
            async move {
                let now = running.fetch_add(1, Ordering::SeqCst) + 1;
                let _running = Running(running);
                most.fetch_max(now, Ordering::SeqCst);
                // A busy GPU: this encoder answers long after the deadline.
                let wait = if enc.starts_with("slow") { 10_000 } else { 50 };
                tokio::time::sleep(Duration::from_millis(wait)).await;
                Some(enc.starts_with("ok"))
            }
        })
        .await;
        assert_eq!(probe.encoders, ["ok1", "ok2", "ok3"]);
        // A test past its deadline is unknown, neither found nor missing.
        assert_eq!(probe.unknown, ["slow", "slow2"]);
        assert!(most.load(Ordering::SeqCst) <= GPU_TESTS_AT_ONCE);
        assert!(most.load(Ordering::SeqCst) > 1, "the tests ran one by one");
        // Two slow tests in serial would take 20 s; with the deadline, well under a second.
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "{:?}",
            started.elapsed()
        );
    }

    #[tokio::test]
    async fn a_gpu_test_that_finishes_is_complete() {
        let probe = probe_gpu_encoders(
            vec!["a".into(), "b".into()],
            Duration::from_secs(5),
            |e| async move { Some(e == "b") },
        )
        .await;
        assert_eq!(probe.encoders, ["b"]);
        assert!(probe.unknown.is_empty());
    }

    #[tokio::test]
    async fn an_ffmpeg_that_does_not_start_says_nothing_about_the_gpu() {
        let missing = tempfile::tempdir().unwrap().path().join("ffmpeg");
        let probe = probe_gpu_encoders(
            vec!["h264_nvenc".into()],
            Duration::from_secs(5),
            |encoder| {
                let missing = missing.clone();
                async move { gpu_encoder_works(&missing, &encoder).await }
            },
        )
        .await;
        assert!(probe.encoders.is_empty());
        assert_eq!(probe.unknown, ["h264_nvenc"]);
    }

    #[test]
    fn the_cache_counts_only_for_this_ffmpeg_and_gpu_with_every_test_done() {
        let caps = FfmpegCapabilities {
            ffmpeg_version: "9.0.2".into(),
            gpu_checked: true,
            gpu_identity: "RTX 4060 Ti=32.0.15.9088".into(),
            hw_encoders: vec!["h264_nvenc".into()],
            ..Default::default()
        };
        let raw = serde_json::to_string(&caps).unwrap();
        let hit = cached_capabilities(&raw, "9.0.2", "RTX 4060 Ti=32.0.15.9088").unwrap();
        assert_eq!(hit.hw_encoders, ["h264_nvenc"]);
        // Another FFmpeg, another GPU or driver, or a test cut short: test again.
        assert!(cached_capabilities(&raw, "9.1.0", "RTX 4060 Ti=32.0.15.9088").is_none());
        assert!(cached_capabilities(&raw, "9.0.2", "RTX 4060 Ti=32.0.16.0000").is_none());
        let unfinished = serde_json::to_string(&FfmpegCapabilities {
            gpu_checked: false,
            ..caps
        })
        .unwrap();
        assert!(cached_capabilities(&unfinished, "9.0.2", "RTX 4060 Ti=32.0.15.9088").is_none());
        // A cache written by 1.3.0 has neither field.
        let old = r#"{"ffmpeg_version":"9.0.2","has_whisper":true,"has_rubberband":false,"has_soxr":true,"has_libass":true,"has_loudnorm":true,"has_silenceremove":true,"has_showwavespic":true,"has_showspectrumpic":true,"has_palettegen":true,"hw_encoders":["h264_nvenc"],"sw_encoders":[]}"#;
        assert!(cached_capabilities(old, "9.0.2", "").is_none());
    }

    #[tokio::test]
    async fn a_conversion_waits_for_the_gpu_test_only_while_it_runs() {
        let dir = tempfile::tempdir().unwrap();
        let bins = BinManager::with_root(dir.path().join("bin"));
        // Nothing running: no wait.
        let started = std::time::Instant::now();
        let _ = bins.capabilities().await;
        assert!(started.elapsed() < Duration::from_millis(100));

        bins.gpu.send_replace(GpuTest::Running);
        let finisher = bins.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(200)).await;
            finisher.finish_gpu_test(
                GpuProbe {
                    encoders: vec!["h264_nvenc".into()],
                    unknown: Vec::new(),
                },
                None,
            );
        });
        let caps = bins.capabilities().await;
        assert!(started.elapsed() >= Duration::from_millis(150));
        assert_eq!(caps.hw_encoders, ["h264_nvenc"]);
        assert!(caps.gpu_checked);
    }

    #[test]
    fn only_one_gpu_test_starts_at_a_time() {
        let dir = tempfile::tempdir().unwrap();
        let bins = BinManager::with_root(dir.path().join("bin"));
        assert!(bins.hold_gpu_test());
        assert!(
            !bins.hold_gpu_test(),
            "a second test started while one runs"
        );
        bins.release_gpu_test(vec!["h264_nvenc".into()]);
        assert_eq!(bins.status().capabilities.hw_encoders, ["h264_nvenc"]);
        assert!(bins.hold_gpu_test());
    }

    #[tokio::test]
    async fn an_encoder_past_its_deadline_is_tested_again_when_asked() {
        let dir = tempfile::tempdir().unwrap();
        let bins = BinManager::with_root(dir.path().join("bin"));
        fs::create_dir_all(bins.ffmpeg_dir()).unwrap();
        assert!(bins.start_gpu_test());
        bins.finish_gpu_test(
            GpuProbe {
                encoders: vec!["h264_nvenc".into()],
                unknown: vec!["av1_nvenc".into()],
            },
            None,
        );
        // Cut short by a deadline: right for this session, never cached.
        let cache = bins.ffmpeg_dir().join(".capabilities.json");
        assert!(!cache.exists());
        // The next conversion tests it again. There is no FFmpeg in this folder to start, which is
        // no answer either: still not cached.
        assert_eq!(bins.capabilities().await.hw_encoders, ["h264_nvenc"]);
        assert!(!cache.exists());
        // One that runs and refuses the encoder is an answer: every encoder answered, cached.
        let ffmpeg = bins.ffmpeg_exe();
        fs::create_dir_all(ffmpeg.parent().unwrap()).unwrap();
        #[cfg(windows)]
        fs::copy(r"C:\Windows\System32\where.exe", &ffmpeg).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink("/usr/bin/false", &ffmpeg).unwrap();
        assert_eq!(bins.capabilities().await.hw_encoders, ["h264_nvenc"]);
        assert!(cache.exists());
    }

    #[test]
    fn encoders_past_their_deadline_are_tested_again_at_most_twice() {
        let dir = tempfile::tempdir().unwrap();
        let bins = BinManager::with_root(dir.path().join("bin"));
        for _ in 0..GPU_RETESTS {
            bins.gpu_retest.lock().0 = vec!["av1_nvenc".into()];
            assert_eq!(bins.take_retest(), ["av1_nvenc"]);
        }
        bins.gpu_retest.lock().0 = vec!["av1_nvenc".into()];
        assert!(bins.take_retest().is_empty());
    }

    /// "No GPU" is cached for these drivers only: installing one later tests the encoders again.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_driver_installed_later_changes_the_linux_gpu_identity() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let put = |path: &str, text: &str| {
            let path = root.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        };
        assert_eq!(linux_gpu_identity(root), "");
        put("proc/sys/kernel/osrelease", "6.8.0-90-generic\n");
        let pci = "sys/class/drm/renderD128/device/uevent";
        put(pci, "DRIVER=nouveau\nPCI_CLASS=30000\nPCI_ID=10DE:2803\n");
        let before = linux_gpu_identity(root);
        assert_eq!(before, "6.8.0-90-generic;DRIVER=nouveau,PCI_ID=10DE:2803");

        put(pci, "DRIVER=nvidia\nPCI_CLASS=30000\nPCI_ID=10DE:2803\n");
        put(
            "proc/driver/nvidia/version",
            "NVRM version: NVIDIA UNIX Kernel Module  580.95.05\nGCC version: 13\n",
        );
        let driver = linux_gpu_identity(root);
        assert_ne!(driver, before);

        // Only the encoder's library, with the same kernel and driver.
        put("etc/ld.so.cache", "");
        assert_ne!(linux_gpu_identity(root), driver);

        // A GPU built into an ARM chip has no PCI address, and the order on disk does not matter.
        let arm = "DRIVER=v3d\nOF_COMPATIBLE_0=brcm,2712-v3d\n";
        put("sys/class/drm/renderD129/device/uevent", arm);
        let two = linux_gpu_identity(root);
        assert!(
            two.contains("DRIVER=v3d,OF_COMPATIBLE_0=brcm,2712-v3d"),
            "{two}"
        );
        put(
            "sys/class/drm/renderD129/device/uevent",
            "DRIVER=nvidia\nPCI_ID=10DE:2803\n",
        );
        put(pci, arm);
        assert_eq!(linux_gpu_identity(root), two);
    }

    #[test]
    fn the_gpu_identity_is_stable() {
        assert_eq!(gpu_identity(), gpu_identity());
    }

    /// First and second start over the real engines (extracted to a temp folder; the GPU test
    /// uses GPU encoders only): `cargo test --lib real_first_and_second_start -- --ignored --nocapture`.
    #[cfg(windows)]
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "extracts the real engines and uses the GPU; run by hand"]
    async fn real_first_and_second_start() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("bin");
        let first = BinManager::with_root(root.clone());
        let started = std::time::Instant::now();
        first.ensure_ready(None, "stable".into()).await.unwrap();
        let ready = started.elapsed();
        assert!(first.status().ready);
        let caps = first.capabilities().await;
        eprintln!(
            "1st start: ready (link field) after {ready:?}; GPU test done after {:?}: {:?}",
            started.elapsed(),
            caps.hw_encoders
        );
        assert!(caps.gpu_checked);

        let second = BinManager::with_root(root);
        let started = std::time::Instant::now();
        second.ensure_ready(None, "stable".into()).await.unwrap();
        eprintln!("2nd start: ready after {:?}", started.elapsed());
        assert!(
            second.status().capabilities.gpu_checked,
            "the 2nd start tested the GPU again"
        );
        assert_eq!(*second.gpu.borrow(), GpuTest::Done);
        assert_eq!(second.status().capabilities.hw_encoders, caps.hw_encoders);
    }

    /// Times the GPU test with the real FFmpeg of vendor/bin (GPU encoders only, never the CPU):
    /// `cargo test --lib real_gpu_test -- --ignored --nocapture`.
    #[cfg(windows)]
    #[tokio::test]
    #[ignore = "uses the GPU; run by hand"]
    async fn real_gpu_test_timing() {
        let ff = Path::new(env!("CARGO_MANIFEST_DIR")).join("../vendor/bin/ffmpeg/ffmpeg.exe");
        let candidates = [
            "h264_nvenc",
            "hevc_nvenc",
            "av1_nvenc",
            "h264_qsv",
            "hevc_qsv",
            "av1_qsv",
            "h264_amf",
            "hevc_amf",
            "av1_amf",
        ]
        .map(String::from)
        .to_vec();
        let started = std::time::Instant::now();
        let probe = probe_gpu_encoders(candidates, GPU_TEST_DEADLINE, |enc| {
            let ff = ff.clone();
            async move { gpu_encoder_works(&ff, &enc).await }
        })
        .await;
        eprintln!(
            "GPU test: {:?} -> {:?} (past the deadline: {:?})",
            started.elapsed(),
            probe.encoders,
            probe.unknown
        );
    }

    #[test]
    fn extracted_files_never_keep_setuid_setgid_or_sticky() {
        assert_eq!(permission_bits(0o104755), 0o755);
        assert_eq!(permission_bits(0o6755), 0o755);
        assert_eq!(permission_bits(0o1777), 0o777);
        assert_eq!(permission_bits(0o644), 0o644);
    }

    /// Plain TCP listener that records the first request it gets and answers `reply`.
    fn fake_server(reply: &'static str) -> (String, std::sync::mpsc::Receiver<String>) {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let Ok((mut socket, _)) = listener.accept() else {
                return;
            };
            let mut request = Vec::new();
            let mut byte = [0u8; 1];
            while !request.ends_with(b"\r\n\r\n") && socket.read(&mut byte).unwrap_or(0) == 1 {
                request.push(byte[0]);
            }
            let _ = tx.send(String::from_utf8_lossy(&request).into_owned());
            if !reply.is_empty() {
                let _ = socket.write_all(reply.as_bytes());
            } else {
                std::thread::sleep(std::time::Duration::from_secs(5));
            }
        });
        (format!("http://u:p@{addr}"), rx)
    }

    #[tokio::test]
    async fn ytdlp_checks_go_through_the_bandwidth_proxy() {
        let dir = tempfile::tempdir().unwrap();
        let bins = BinManager::with_root(dir.path().join("bin"));
        let (proxy, seen) = fake_server("HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\n\r\n");
        bins.set_proxy(Some(proxy));
        assert!(bins.check_ytdlp_update("stable").await.is_err());
        let request = seen
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap();
        assert!(
            request.starts_with("CONNECT api.github.com:443"),
            "{request}"
        );
    }

    #[tokio::test]
    async fn a_stalled_engine_download_gives_up() {
        let (proxy, _seen) = fake_server("");
        let url = proxy.replace("u:p@", "");
        let client = engine_client(None, std::time::Duration::from_millis(300)).unwrap();
        let started = std::time::Instant::now();
        assert!(client.get(format!("{url}/x")).send().await.is_err());
        assert!(started.elapsed() < std::time::Duration::from_secs(3));
    }

    #[test]
    fn embedded_manifest_is_non_empty() {
        assert_eq!(EMBEDDED_MANIFEST.len(), 3);
        for item in EMBEDDED_MANIFEST {
            assert!(item.file_count >= 1);
            assert!(item.total_bytes > 1_000_000);
            assert!(item.compressed_bytes > 100_000);
        }
    }
}

/// Read, write and execute bits only: a mode taken from a downloaded archive never brings
/// setuid, setgid or the sticky bit along.
fn permission_bits(mode: u32) -> u32 {
    mode & 0o777
}

/// Applies Unix permissions (the executable bit) on Linux and macOS; nothing to do on Windows.
fn set_unix_mode(path: &Path, mode: u32) -> Result<(), String> {
    let mode = permission_bits(mode);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(mode))
            .map_err(|e| format!("{}: {e}", path.display()))
    }
    #[cfg(not(unix))]
    {
        let _ = (path, mode);
        Ok(())
    }
}
