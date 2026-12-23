use crate::args::CookieSource;
use crate::bins::BinManager;
use crate::classify::{classify_url, refine_with_extractor_key, Classification, SourceKind};
use crate::errors::{map_stderr_to_job_error, JobError};
use crate::paths::app_local_dir;
use crate::winproc::{run_hidden_output, ProcessPriority};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::ffi::OsString;
use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProbeScope {
    SingleVideo,
    FullPlaylist,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VideoFormatOption {
    pub height: u32,
    pub fps: u32,
    pub label: String,
    pub has_hdr: bool,
    pub has_h264: bool,
    pub vcodecs: Vec<String>,
    pub estimated_total_bytes: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubtitleTrackInfo {
    pub lang: String,
    pub name: String,
    pub is_auto: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChapterInfo {
    pub title: String,
    pub start_time: f64,
    pub end_time: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlaylistEntryPreview {
    #[serde(default)]
    pub published: Option<String>,
    pub index: u32,
    pub id: String,
    pub url: String,
    pub title: String,
    pub uploader: Option<String>,
    pub duration_s: Option<f64>,
    pub thumb_url: Option<String>,
    #[serde(default)]
    pub is_premiere: bool,
    pub is_short: bool,
    pub is_live: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProbeResult {
    pub url: String,
    pub classification: Classification,
    pub extractor_key: String,
    pub id: String,
    pub title: String,
    pub channel_or_artist: String,
    pub upload_date: Option<String>, // YYYY-MM-DD
    pub duration_s: Option<f64>,
    pub thumb_url: Option<String>,
    pub is_portrait: bool,
    pub is_playlist: bool,
    pub playlist_title: Option<String>,
    pub playlist_count: Option<usize>,
    pub entries: Vec<PlaylistEntryPreview>,
    pub video_resolutions: Vec<VideoFormatOption>,
    pub best_audio_bytes: Option<u64>,
    pub best_audio_acodec: Option<String>,
    pub audio_languages: Vec<String>,
    pub manual_subtitles: Vec<SubtitleTrackInfo>,
    pub auto_subtitles: Vec<SubtitleTrackInfo>,
    pub chapters: Vec<ChapterInfo>,
    pub is_live: bool,
    pub is_upcoming: bool,
    pub release_timestamp: Option<i64>,
}

struct CachedProbe {
    created_at: Instant,
    result: ProbeResult,
}

type CacheKey = (String, ProbeScope, String);

/// What a reading sees depends on who asks: no account, one account's cookies or Firefox's.
/// A result is reused only for the same origin. Every reading gets its own copy of the cookie
/// file, so a file counts by its content, kept only as a one-way hash.
fn cache_key(url: &str, scope: ProbeScope, cookies: &CookieSource) -> CacheKey {
    let origin = match cookies {
        CookieSource::None => "none".to_owned(),
        CookieSource::FirefoxBrowser => "firefox".to_owned(),
        CookieSource::File(path) => match fs::read(path) {
            Ok(bytes) => format!("file:{}", hex::encode(Sha256::digest(bytes))),
            // Unreadable: a key that nothing else matches.
            Err(_) => format!("file:{}", uuid::Uuid::new_v4()),
        },
    };
    (url.to_owned(), scope, origin)
}

pub struct ProbeService {
    // Diagnostic-only, per invocation. Never retain stderr, CLI arguments, paths or cookies.
    pub diagnostic: Option<Mutex<(bool, bool)>>,
    cache: Mutex<HashMap<CacheKey, CachedProbe>>,
}

impl ProbeService {
    pub fn new() -> Self {
        Self {
            cache: Mutex::new(HashMap::new()),
            diagnostic: None,
        }
    }

    pub async fn probe_url(
        &self,
        raw_url: &str,
        scope: ProbeScope,
        bins: &BinManager,
        proxy_url: Option<String>,
        cookies: CookieSource,
    ) -> Result<ProbeResult, JobError> {
        let initial_cls = classify_url(raw_url).map_err(|msg| JobError {
            code: "invalid_url".to_string(),
            message_pt: msg,
            hint_pt: None,
            action: crate::errors::ErrorAction::None,
            transient: false,
            suggest_impersonate: false,
        })?;

        if initial_cls.is_drm {
            return Err(JobError {
                code: "drm".to_string(),
                message_pt: initial_cls.drm_message.unwrap_or_else(|| {
                    tr!(
                        "Esse serviço usa DRM. O yt-dlp não baixa daqui.",
                        "This service uses DRM. yt-dlp can't download from it.",
                        "Este servicio usa DRM. yt-dlp no puede descargar de aquí."
                    )
                }),
                hint_pt: None,
                action: crate::errors::ErrorAction::None,
                transient: false,
                suggest_impersonate: false,
            });
        }

        let key = cache_key(&initial_cls.normalized_url, scope, &cookies);
        {
            let mut g = self.cache.lock();
            g.retain(|_, v| v.created_at.elapsed() < Duration::from_secs(600));
            if g.len() >= 64 {
                if let Some(old) = g
                    .iter()
                    .min_by_key(|(_, v)| v.created_at)
                    .map(|(k, _)| k.clone())
                {
                    g.remove(&old);
                }
            }
            if let Some(hit) = g.get(&key) {
                return Ok(hit.result.clone());
            }
        }

        let mut args = build_probe_args(
            &initial_cls.normalized_url,
            scope,
            bins,
            proxy_url.as_deref(),
            &cookies,
        );
        if self.diagnostic.is_some() {
            args.insert(0, OsString::from("--verbose"))
        }
        let limit = match scope {
            ProbeScope::SingleVideo => SINGLE_LIMIT,
            ProbeScope::FullPlaylist => COLLECTION_LIMIT,
        };
        let (code, stdout, stderr) = run_bounded(&bins.ytdlp_exe(), &args, limit)
            .await
            .ok_or_else(timeout_error)?
            .map_err(|e| JobError {
                code: "spawn_error".to_string(),
                message_pt: tr!(
                    "Não foi possível iniciar o yt-dlp: {e}",
                    "Couldn't start yt-dlp: {e}",
                    "No se pudo iniciar yt-dlp: {e}"
                ),
                hint_pt: None,
                action: crate::errors::ErrorAction::Retry,
                transient: true,
                suggest_impersonate: false,
            })?;

        if let Some(trace) = &self.diagnostic {
            *trace.lock() = challenge_evidence(&stderr);
        }
        if code != 0 || stdout.trim().is_empty() {
            return Err(map_stderr_to_job_error(
                &stderr,
                &initial_cls.platform_id,
                &own_disk(),
            ));
        }

        // If watch?v=...&list=... and scope is SingleVideo, optionally grab flat playlist count in parallel/quick follow-up
        let mut sibling_playlist_count: Option<usize> = None;
        if !proxy_url
            .as_deref()
            .is_some_and(|p| p.starts_with("http://mobile:"))
            && initial_cls.has_video_and_playlist
            && scope == ProbeScope::SingleVideo
        {
            if let Some(list_url) = extract_playlist_only_url(&initial_cls.normalized_url) {
                let p_args = build_probe_args(
                    &list_url,
                    ProbeScope::FullPlaylist,
                    bins,
                    proxy_url.as_deref(),
                    &cookies,
                );
                // Only a count: past its limit the video is shown without it.
                if let Some(Ok((0, p_out, _))) =
                    run_bounded(&bins.ytdlp_exe(), &p_args, COUNT_LIMIT).await
                {
                    if let Ok(v) = serde_json::from_str::<serde_json::Value>(&p_out) {
                        sibling_playlist_count = v
                            .get("playlist_count")
                            .and_then(|n| n.as_u64())
                            .map(|n| n as usize)
                            .or_else(|| {
                                v.get("entries").and_then(|e| e.as_array()).map(|a| a.len())
                            });
                    }
                }
            }
        }

        let json: serde_json::Value =
            serde_json::from_str(stdout.trim()).map_err(|e| JobError {
                code: "parse_error".to_string(),
                message_pt: tr!(
                    "Resposta inesperada na leitura do link: {e}",
                    "Unexpected response while reading the link: {e}",
                    "Respuesta inesperada al leer el enlace: {e}"
                ),
                hint_pt: None,
                action: crate::errors::ErrorAction::UpdateYtdlp,
                transient: false,
                suggest_impersonate: false,
            })?;

        let mut result = parse_probe_json(&initial_cls, &json, sibling_playlist_count).await;

        // Cache thumbnail on local disk and rewrite URL to boladaomedia:// custom protocol (CSP safe + offline)
        if let Some(remote_thumb) = result.thumb_url.clone() {
            if let Some(local_proto_url) =
                cache_thumbnail_to_disk(&remote_thumb, proxy_url.as_deref()).await
            {
                result.thumb_url = Some(local_proto_url);
            }
        }

        self.cache.lock().insert(
            key,
            CachedProbe {
                created_at: Instant::now(),
                result: result.clone(),
            },
        );
        Ok(result)
    }
}

fn build_probe_args(
    url: &str,
    scope: ProbeScope,
    bins: &BinManager,
    proxy_url: Option<&str>,
    cookies: &CookieSource,
) -> Vec<OsString> {
    let mut args = vec![
        OsString::from("--ignore-config"),
        OsString::from("--encoding"),
        OsString::from("utf-8"),
        OsString::from("--color"),
        OsString::from("never"),
        OsString::from("--no-warnings"),
        OsString::from("-J"),
        OsString::from("--flat-playlist"),
        OsString::from("--ffmpeg-location"),
        bins.ffmpeg_dir().into_os_string(),
        OsString::from("--js-runtimes"),
        OsString::from(format!("deno:{}", bins.deno_exe().display())),
    ];

    if proxy_url.is_some_and(|p| p.starts_with("http://mobile:")) {
        args.extend(
            [
                "--no-plugin-dirs",
                "--playlist-end",
                if matches!(scope, ProbeScope::FullPlaylist) {
                    "101"
                } else {
                    "1"
                },
                "--socket-timeout",
                "12",
            ]
            .map(OsString::from),
        );
    }
    match scope {
        ProbeScope::SingleVideo => args.push(OsString::from("--no-playlist")),
        ProbeScope::FullPlaylist => args.push(OsString::from("--yes-playlist")),
    }

    if let Some(proxy) = proxy_url {
        args.push(OsString::from("--proxy"));
        args.push(OsString::from(proxy));
    }

    match cookies {
        CookieSource::None => {}
        CookieSource::File(p) => {
            args.push(OsString::from("--cookies"));
            args.push(p.as_os_str().to_os_string());
        }
        CookieSource::FirefoxBrowser => {
            args.push(OsString::from("--cookies-from-browser"));
            args.push(OsString::from("firefox"));
        }
    }

    args.push(OsString::from("--"));
    args.push(OsString::from(url));
    args
}

/// Runs the engine with a ceiling. `None` means it was still running at `limit`: dropping the
/// run kills its whole tree (yt-dlp, Deno, FFmpeg), so a stuck reading never holds a source,
/// the scheduler or the site's turn forever. Someone is looking at the link they pasted, so it
/// takes its turn like any program: below normal, a busy processor makes seconds into minutes.
async fn run_bounded(
    exe: &std::path::Path,
    args: &[OsString],
    limit: Duration,
) -> Option<std::io::Result<(i32, String, String)>> {
    tokio::time::timeout(limit, run_hidden_output(exe, args, ProcessPriority::Normal))
        .await
        .ok()
}

/// The disk a reading may fill: the one with the app's own folder, not a destination.
fn own_disk() -> String {
    crate::paths::extract_drive_label(&crate::paths::app_local_dir())
}

/// Ceilings for one reading. A single video, JS challenge included, answers in seconds; a full
/// collection in one pass can take minutes.
const SINGLE_LIMIT: Duration = Duration::from_secs(180);
const COLLECTION_LIMIT: Duration = Duration::from_secs(600);
const COUNT_LIMIT: Duration = Duration::from_secs(60);

fn timeout_error() -> JobError {
    JobError {
        code: "timeout".to_string(),
        message_pt: tr!(
            "A leitura do link demorou demais.",
            "Reading the link took too long.",
            "La lectura del enlace tardó demasiado."
        ),
        hint_pt: Some(tr!(
            "O site pode estar lento ou o computador, muito ocupado. Tente de novo em alguns minutos.",
            "The site may be slow or the computer very busy. Try again in a few minutes.",
            "El sitio puede estar lento o el equipo, muy ocupado. Vuelve a intentarlo en unos minutos."
        )),
        action: crate::errors::ErrorAction::Retry,
        transient: true,
        suggest_impersonate: false,
    }
}

pub(crate) const PAGE_SIZE: u32 = 100;
#[derive(Serialize, Debug)]
pub struct CollectionPage {
    pub source: String,
    pub title: String,
    pub entries: Vec<PlaylistEntryPreview>,
    pub next: Option<u32>,
    pub first: String,
    pub anchor: Option<String>,
    pub count: u32,
}
fn fingerprint(item: &serde_json::Value) -> String {
    let value = item["id"]
        .as_str()
        .filter(|s| !s.is_empty())
        .or_else(|| item["webpage_url"].as_str())
        .or_else(|| item["url"].as_str())
        .unwrap_or_default();
    hex::encode(Sha256::digest(value))
}
#[tokio::test]
async fn an_empty_page_past_the_first_means_the_collection_shrank() {
    let cls = crate::classify::classify_url("https://www.youtube.com/playlist?list=PL0123456789")
        .unwrap();
    let empty = || serde_json::json!({"id":"PL0123456789","title":"Lista","entries":[]});
    assert_eq!(
        parse_page(&cls, empty(), 101).await.err().as_deref(),
        Some("shifted")
    );
    assert_eq!(
        parse_page(&cls, empty(), 1).await.err().as_deref(),
        Some("incomplete")
    );
}

async fn parse_page(
    cls: &Classification,
    mut data: serde_json::Value,
    start: u32,
) -> Result<CollectionPage, String> {
    let rows = data["entries"].as_array_mut().ok_or("collection")?;
    if rows.is_empty() && start > 1 {
        // The collection shrank behind the cursor: positional paging starts over.
        return Err("shifted".into());
    }
    if rows.len() > PAGE_SIZE as usize + 1 || rows.is_empty() {
        return Err("incomplete".into());
    }
    let first = fingerprint(&rows[0]);
    let anchor = if rows.len() > PAGE_SIZE as usize {
        rows.pop().map(|item| fingerprint(&item))
    } else {
        None
    };
    let count = rows.len() as u32;
    for item in rows {
        // Positions count even for removed/private items, which must never be queued.
        if matches!(
            item["availability"].as_str(),
            Some("private" | "premium_only" | "subscriber_only" | "needs_auth" | "unavailable")
        ) || matches!(
            item["title"].as_str(),
            Some("[Private video]" | "[Deleted video]")
        ) || (item["url"].as_str().is_none()
            && item["webpage_url"].as_str().is_none()
            && (!cls.platform_id.starts_with("youtube") || item["id"].as_str().is_none()))
        {
            *item = serde_json::Value::Null;
        }
    }
    let mut entries = parse_probe_json(cls, &data, None).await.entries;
    for e in &mut entries {
        e.index += start - 1;
        e.thumb_url = None
    }
    Ok(CollectionPage {
        source: format!(
            "{}:{}",
            cls.platform_id,
            data["id"]
                .as_str()
                .filter(|s| !s.is_empty())
                .unwrap_or(&cls.normalized_url)
        ),
        // The source keeps this name in Follows and as the group title of its downloads.
        title: data["title"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| {
                tr!(
                    "Playlist sem título",
                    "Untitled playlist",
                    "Playlist sin título"
                )
            }),
        entries,
        next: anchor.as_ref().map(|_| start + count),
        first,
        anchor,
        count,
    })
}

pub async fn collection_page(
    cls: &Classification,
    start: u32,
    bins: &BinManager,
    proxy: Option<String>,
    cookies: CookieSource,
) -> Result<CollectionPage, String> {
    if cls.is_drm || !(1..=10_000_000).contains(&start) {
        return Err("invalid".into());
    }
    let mut args = build_probe_args(
        &cls.normalized_url,
        ProbeScope::FullPlaylist,
        bins,
        proxy.as_deref(),
        &cookies,
    );
    // A bounded page range replaces the remote first-page limit.
    if let Some(i) = args.iter().position(|a| a == "--playlist-end") {
        args.drain(i..i + 2);
    }
    // Fetch one extra position to distinguish an exact last page from a continuation.
    // The next page must begin with that same item, even across a process restart.
    args.splice(
        0..0,
        [
            "--lazy-playlist".into(),
            "--playlist-items".into(),
            format!("{}:{}", start, start + PAGE_SIZE).into(),
            "--socket-timeout".into(),
            "20".into(),
            "--retries".into(),
            "1".into(),
        ],
    );
    let (status, out, err) = run_bounded(&bins.ytdlp_exe(), &args, SINGLE_LIMIT)
        .await
        .ok_or("timeout")?
        .map_err(|_| "spawn")?;
    if status != 0 || out.trim().is_empty() || err.contains("HTTP Error 429") {
        return Err(map_stderr_to_job_error(&err, &cls.platform_id, &own_disk()).code);
    }
    if out.len() > 32 * 1024 * 1024 {
        return Err("size".into());
    }
    parse_page(
        cls,
        serde_json::from_str(&out).map_err(|_| "incomplete")?,
        start,
    )
    .await
}

fn extract_playlist_only_url(raw: &str) -> Option<String> {
    let parsed = url::Url::parse(raw).ok()?;
    let list_id = parsed
        .query_pairs()
        .find(|(k, _)| k == "list")
        .map(|(_, v)| v.into_owned())?;
    // youtu.be serves single videos only; the list lives on the main site.
    let host = match parsed.host_str() {
        Some("youtu.be") | None => "www.youtube.com",
        Some(host) => host,
    };
    Some(format!("https://{host}/playlist?list={list_id}"))
}

async fn parse_probe_json(
    initial_cls: &Classification,
    v: &serde_json::Value,
    sibling_playlist_count: Option<usize>,
) -> ProbeResult {
    let extractor_key = v
        .get("extractor_key")
        .or_else(|| v.get("ie_key"))
        .and_then(|s| s.as_str())
        .unwrap_or("Generic")
        .to_string();

    let raw_entries = v.get("entries").and_then(|e| e.as_array());
    let is_playlist = v.get("_type").and_then(|t| t.as_str()) == Some("playlist")
        || raw_entries.map(|a| !a.is_empty()).unwrap_or(false);

    let mut entries = Vec::new();
    if let Some(arr) = raw_entries {
        for (idx, item) in arr.iter().enumerate() {
            if item.is_null() {
                continue;
            }
            let id = item
                .get("id")
                .and_then(|s| s.as_str())
                .unwrap_or_default()
                .to_string();
            let item_url = item
                .get("url")
                .or_else(|| item.get("webpage_url"))
                .and_then(|s| s.as_str())
                .map(ToOwned::to_owned)
                .unwrap_or_else(|| {
                    if !id.is_empty() && initial_cls.platform_id.starts_with("youtube") {
                        format!("https://www.youtube.com/watch?v={id}")
                    } else {
                        initial_cls.normalized_url.clone()
                    }
                });
            let title = item
                .get("title")
                .and_then(|s| s.as_str())
                .map(str::to_string)
                .unwrap_or_else(|| tr!("Item sem título", "Untitled item", "Elemento sin título"));
            let duration_s = item.get("duration").and_then(|n| n.as_f64());
            let live_status = item
                .get("live_status")
                .and_then(|s| s.as_str())
                .unwrap_or("");
            let is_live = item
                .get("is_live")
                .and_then(|b| b.as_bool())
                .unwrap_or(false)
                || live_status == "is_live"
                || live_status == "is_upcoming";
            let is_short = item_url.contains("/shorts/")
                || item
                    .get("webpage_url")
                    .and_then(serde_json::Value::as_str)
                    .is_some_and(|s| s.contains("/shorts/"));
            let thumb_url = pick_best_thumb(item);
            let uploader = item
                .get("channel")
                .or_else(|| item.get("uploader"))
                .or_else(|| item.get("artist"))
                .and_then(|s| s.as_str())
                .map(ToOwned::to_owned);

            let published = item
                .get("upload_date")
                .and_then(|n| n.as_str())
                .and_then(|d| chrono::NaiveDate::parse_from_str(d, "%Y%m%d").ok())
                .or_else(|| {
                    item.get("timestamp")
                        .and_then(|n| n.as_i64())
                        .and_then(|t| chrono::DateTime::from_timestamp(t, 0))
                        .map(|dt| dt.date_naive())
                })
                .map(|d| d.to_string());
            entries.push(PlaylistEntryPreview {
                published,
                index: (idx + 1) as u32,
                id,
                url: item_url,
                title,
                uploader,
                duration_s,
                thumb_url,
                is_premiere: live_status == "is_upcoming",
                is_short,
                is_live,
            });
        }
    }

    let playlist_count = if is_playlist {
        Some(
            v.get("playlist_count")
                .and_then(|n| n.as_u64())
                .map(|n| n as usize)
                .unwrap_or(entries.len()),
        )
    } else {
        sibling_playlist_count
    };

    let cls = refine_with_extractor_key(
        initial_cls.clone(),
        &extractor_key,
        if is_playlist { playlist_count } else { None },
    );

    let id = v
        .get("id")
        .and_then(|s| s.as_str())
        .unwrap_or("midia")
        .to_string();
    let raw_title = v.get("title").and_then(|s| s.as_str()).unwrap_or("");
    let collapsed_title = raw_title.split_whitespace().collect::<Vec<_>>().join(" ");
    let title = if collapsed_title.is_empty() {
        tr!("Sem título", "Untitled", "Sin título")
    } else {
        collapsed_title
    };
    let channel_or_artist = v
        .get("artist")
        .or_else(|| v.get("channel"))
        .or_else(|| v.get("uploader"))
        .or_else(|| v.get("creator"))
        .and_then(|s| s.as_str())
        .unwrap_or(&cls.platform_name)
        .to_string();

    // Parsed, never sliced: the text comes from the site and slicing it can split a character.
    let upload_date = v
        .get("upload_date")
        .and_then(|s| s.as_str())
        .and_then(|d| chrono::NaiveDate::parse_from_str(d, "%Y%m%d").ok())
        .map(|d| d.format("%Y-%m-%d").to_string());

    let duration_s = v.get("duration").and_then(|n| n.as_f64());
    let thumb_url = pick_best_thumb(v);

    // Inspect real formats for resolutions, HDR, H.264 availability, audio languages & sizes
    let mut best_audio_bytes: Option<u64> = None;
    let mut best_audio_acodec: Option<String> = None;
    let mut audio_langs = Vec::new();
    let mut res_buckets: HashMap<(u32, u32), VideoFormatOption> = HashMap::new();
    let mut saw_portrait_video = match (
        v.get("width").and_then(|n| n.as_u64()),
        v.get("height").and_then(|n| n.as_u64()),
    ) {
        (Some(w), Some(h)) if w > 0 && h > w => true,
        _ => false,
    };

    if let Some(formats) = v.get("formats").and_then(|f| f.as_array()) {
        for f in formats {
            let vcodec_opt = f.get("vcodec").and_then(|s| s.as_str());
            let acodec = f.get("acodec").and_then(|s| s.as_str()).unwrap_or("none");
            let ext = f.get("ext").and_then(|s| s.as_str()).unwrap_or("");
            let width = f.get("width").and_then(|n| n.as_u64()).map(|n| n as u32);
            let height = f.get("height").and_then(|n| n.as_u64()).map(|n| n as u32);
            let size = f
                .get("filesize")
                .or_else(|| f.get("filesize_approx"))
                .and_then(|n| n.as_u64());

            if matches!(ext, "mhtml" | "jpg" | "png" | "webp" | "jpeg")
                || f.get("protocol").and_then(|x| x.as_str()) == Some("mhtml")
                || f.get("format_note")
                    .and_then(|x| x.as_str())
                    .is_some_and(|n| n.eq_ignore_ascii_case("storyboard"))
            {
                continue;
            }
            let explicitly_no_video = vcodec_opt == Some("none");

            if explicitly_no_video && acodec != "none" {
                if let Some(lang) = f.get("language").and_then(|s| s.as_str()) {
                    let clean = lang.trim().to_string();
                    if !clean.is_empty() && !audio_langs.contains(&clean) {
                        audio_langs.push(clean);
                    }
                }
                if let Some(sz) = size {
                    if best_audio_bytes.map_or(true, |prev| sz > prev) {
                        best_audio_bytes = Some(sz);
                        best_audio_acodec = Some(acodec.to_string());
                    }
                } else if best_audio_acodec.is_none() {
                    best_audio_acodec = Some(acodec.to_string());
                }
            }

            if !explicitly_no_video {
                // In yt-dlp (`-S res:<N>`), resolution is defined as `min(width, height)` so vertical
                // 9:16 videos (1080x1920 Reels/Shorts/X) report 1080p rather than 1920p!
                let res_dim = match (width, height) {
                    (Some(w), Some(h)) if w > 0 && h > 0 => {
                        if h > w {
                            saw_portrait_video = true;
                        }
                        w.min(h)
                    }
                    (_, Some(h)) if h > 0 => h,
                    (Some(w), _) if w > 0 => w,
                    _ => continue,
                };
                if res_dim < 144 {
                    continue;
                }
                let raw_fps = f.get("fps").and_then(|n| n.as_f64()).unwrap_or(30.0);
                let fps_tier = if raw_fps >= 50.0 {
                    raw_fps.round() as u32
                } else {
                    30
                };
                let dyn_range = f
                    .get("dynamic_range")
                    .and_then(|s| s.as_str())
                    .unwrap_or("SDR");
                let is_hdr = dyn_range != "SDR" && !dyn_range.is_empty();

                let vcodec_raw = vcodec_opt.unwrap_or("unknown");
                // Progressive MP4 streams on Instagram Reels and X.com frequently have `vcodec: null` or `"unknown"` with `ext: "mp4"` (H.264)!
                let is_h264 = vcodec_raw.starts_with("avc1")
                    || vcodec_raw.contains("h264")
                    || ((vcodec_raw == "unknown" || vcodec_raw.is_empty())
                        && ext.eq_ignore_ascii_case("mp4"));
                let codec_short = if is_h264 {
                    "h264"
                } else if vcodec_raw.starts_with("vp9") || vcodec_raw.starts_with("vp09") {
                    "vp9"
                } else if vcodec_raw.starts_with("av01") {
                    "av1"
                } else if vcodec_raw.starts_with("hev1") || vcodec_raw.starts_with("hvc1") {
                    "hevc"
                } else {
                    vcodec_raw
                };

                let label = if fps_tier >= 50 {
                    format!("{res_dim}p{fps_tier}")
                } else {
                    format!("{res_dim}p")
                };

                let entry =
                    res_buckets
                        .entry((res_dim, fps_tier))
                        .or_insert_with(|| VideoFormatOption {
                            height: res_dim,
                            fps: fps_tier,
                            label,
                            has_hdr: false,
                            has_h264: false,
                            vcodecs: Vec::new(),
                            estimated_total_bytes: None,
                        });
                entry.has_hdr |= is_hdr;
                entry.has_h264 |= is_h264;
                if !entry.vcodecs.iter().any(|c| c == codec_short) {
                    entry.vcodecs.push(codec_short.to_string());
                }
                if let Some(sz) = size {
                    let combined = if acodec == "none" {
                        sz + best_audio_bytes.unwrap_or(0)
                    } else {
                        sz
                    };
                    entry.estimated_total_bytes = Some(
                        entry
                            .estimated_total_bytes
                            .map_or(combined, |prev| prev.max(combined)),
                    );
                }
            }
        }
    }

    let mut video_resolutions: Vec<VideoFormatOption> = res_buckets.into_values().collect();
    video_resolutions.sort_by(|a, b| b.height.cmp(&a.height).then_with(|| b.fps.cmp(&a.fps)));

    // Subtitles (manual vs automatic)
    let mut manual_subtitles = Vec::new();
    if let Some(subs) = v.get("subtitles").and_then(|o| o.as_object()) {
        for (lang, tracks) in subs {
            if lang == "live_chat" {
                continue;
            }
            let name = tracks
                .as_array()
                .and_then(|a| a.first())
                .and_then(|t| t.get("name"))
                .and_then(|s| s.as_str())
                .unwrap_or(lang)
                .to_string();
            manual_subtitles.push(SubtitleTrackInfo {
                lang: lang.clone(),
                name,
                is_auto: false,
            });
        }
    }

    let mut auto_subtitles = Vec::new();
    if let Some(subs) = v.get("automatic_captions").and_then(|o| o.as_object()) {
        for (lang, tracks) in subs {
            if !matches!(
                lang.as_str(),
                "pt" | "pt-BR" | "pt-PT" | "en" | "es" | "ja" | "fr" | "de"
            ) && auto_subtitles.len() >= 12
            {
                continue;
            }
            let name = tracks
                .as_array()
                .and_then(|a| a.first())
                .and_then(|t| t.get("name"))
                .and_then(|s| s.as_str())
                .unwrap_or(lang)
                .to_string();
            auto_subtitles.push(SubtitleTrackInfo {
                lang: lang.clone(),
                name,
                is_auto: true,
            });
        }
    }

    let mut chapters = Vec::new();
    if let Some(ch_arr) = v.get("chapters").and_then(|a| a.as_array()) {
        for ch in ch_arr {
            let title = ch
                .get("title")
                .and_then(|s| s.as_str())
                .map(str::to_string)
                .unwrap_or_else(|| tr!("Capítulo", "Chapter", "Capítulo"));
            let start_time = ch.get("start_time").and_then(|n| n.as_f64()).unwrap_or(0.0);
            let end_time = ch
                .get("end_time")
                .and_then(|n| n.as_f64())
                .unwrap_or(start_time);
            chapters.push(ChapterInfo {
                title,
                start_time,
                end_time,
            });
        }
    }

    let live_status = v.get("live_status").and_then(|s| s.as_str()).unwrap_or("");
    let is_live =
        v.get("is_live").and_then(|b| b.as_bool()).unwrap_or(false) || live_status == "is_live";
    let is_upcoming = live_status == "is_upcoming";
    let release_timestamp = v.get("release_timestamp").and_then(|n| n.as_i64());

    let playlist_title = if is_playlist {
        Some(title.clone())
    } else {
        v.get("playlist_title")
            .and_then(|s| s.as_str())
            .map(ToOwned::to_owned)
    };

    let mut final_cls = cls;
    if is_live && !matches!(final_cls.kind, SourceKind::Playlist) {
        final_cls.kind = SourceKind::Live;
    }

    ProbeResult {
        url: initial_cls.normalized_url.clone(),
        classification: final_cls,
        extractor_key,
        id,
        title,
        channel_or_artist,
        upload_date,
        duration_s,
        thumb_url,
        is_portrait: saw_portrait_video,
        is_playlist,
        playlist_title,
        playlist_count,
        entries,
        video_resolutions,
        best_audio_bytes,
        best_audio_acodec,
        audio_languages: audio_langs,
        manual_subtitles,
        auto_subtitles,
        chapters,
        is_live,
        is_upcoming,
        release_timestamp,
    }
}

fn pick_best_thumb(v: &serde_json::Value) -> Option<String> {
    if let Some(s) = v.get("thumbnail").and_then(|t| t.as_str()) {
        if s.starts_with("http") {
            return Some(s.to_string());
        }
    }
    if let Some(arr) = v.get("thumbnails").and_then(|t| t.as_array()) {
        for item in arr.iter().rev() {
            if let Some(u) = item.get("url").and_then(|s| s.as_str()) {
                if u.starts_with("http") {
                    return Some(u.to_string());
                }
            }
        }
    }
    None
}

pub fn thumbs_cache_dir() -> PathBuf {
    let dir = app_local_dir().join("cache").join("thumbs");
    let _ = fs::create_dir_all(&dir);
    dir
}

/// Whether `url` is a cover the app already keeps; anything else is still the site's address.
pub fn is_kept_cover(url: &str) -> bool {
    url.starts_with(&crate::paths::local_media_url("thumb", ""))
}

/// Downloads a remote thumbnail once into `%LOCALAPPDATA%\Boladao\cache\thumbs\` and returns
/// `http://boladaomedia.localhost/thumb/<hash>.img` so strict CSP works without external domains.
pub async fn cache_thumbnail_to_disk(remote_url: &str, proxy_url: Option<&str>) -> Option<String> {
    if is_kept_cover(remote_url) {
        return Some(remote_url.to_string());
    }
    let mut hasher = Sha256::new();
    hasher.update(remote_url.as_bytes());
    let key = hex::encode(hasher.finalize());
    let fname = format!("{key}.img");
    let file_path = thumbs_cache_dir().join(&fname);

    if file_path.is_file() {
        return Some(crate::paths::local_media_url("thumb", &fname));
    }

    let mut builder = reqwest::Client::builder()
        .timeout(Duration::from_secs(8))
        .user_agent("Mozilla/5.0");
    if let Some(p) = proxy_url {
        builder = builder.proxy(reqwest::Proxy::all(p).ok()?);
    }
    let client = builder.build().ok()?;
    let mut response = client
        .get(remote_url)
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?;
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if bytes.len() + chunk.len() > 8 * 1024 * 1024 {
            return None;
        }
        bytes.extend_from_slice(&chunk);
    }
    if bytes.is_empty() {
        return None;
    }
    // Whole or not at all: another job of the same cover may be looking for it right now.
    let part = file_path.with_extension(format!("{}.tmp", uuid::Uuid::new_v4()));
    let saved = fs::write(&part, &bytes).and_then(|_| fs::rename(&part, &file_path));
    if saved.is_err() {
        let _ = fs::remove_file(&part);
        file_path.is_file().then_some(())?;
    }
    Some(crate::paths::local_media_url("thumb", &fname))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn parses_instagram_reel_and_x_vertical_formats_cleanly() {
        let ig_cls = classify_url("https://www.instagram.com/reel/Df2rFlJsSk0/").unwrap();
        // Mirrors real yt-dlp JSON for Instagram Reels (progressive MP4 with vcodec=null + DASH VP9 1080x1920)
        let ig_json = serde_json::json!({
            "id": "Df2rFlJsSk0",
            "extractor_key": "Instagram",
            "title": "Video by backyardmorning\n#chickens #morning",
            "uploader": "backyardmorning",
            "width": 1080,
            "height": 1920,
            "formats": [
                {
                    "format_id": "dash-audio",
                    "ext": "m4a",
                    "vcodec": "none",
                    "acodec": "mp4a.40.2",
                    "filesize": 200000
                },
                {
                    "format_id": "dash-vp9-1080",
                    "ext": "mp4",
                    "width": 1080,
                    "height": 1920,
                    "vcodec": "vp9",
                    "acodec": "none",
                    "filesize": 2500000
                },
                {
                    "format_id": "0",
                    "ext": "mp4",
                    "width": 1080,
                    "height": 1920,
                    "vcodec": null,
                    "acodec": null
                },
                {
                    "format_id": "dash-vp9-720",
                    "ext": "mp4",
                    "width": 720,
                    "height": 1280,
                    "vcodec": "vp9",
                    "acodec": "none"
                }
            ]
        });

        let res = parse_probe_json(&ig_cls, &ig_json, None).await;
        assert!(res.is_portrait);
        assert_eq!(res.title, "Video by backyardmorning #chickens #morning");
        // Short side is 1080p & 720p (NOT 1920p / 1280p), and progressive MP4 sets has_h264 = true on 1080p!
        assert_eq!(res.video_resolutions[0].height, 1080);
        assert!(res.video_resolutions[0].has_h264);
        assert_eq!(res.video_resolutions[1].height, 720);

        let x_cls = classify_url("https://x.com/user/status/1850000000000").unwrap();
        let x_json = serde_json::json!({
            "id": "1850000000000",
            "extractor_key": "Twitter",
            "title": "User on X: \"linha 1\n\nlinha 2 com texto enorme\" / X",
            "formats": [
                {
                    "format_id": "http-2176",
                    "ext": "mp4",
                    "width": 720,
                    "height": 1280,
                    "vcodec": null,
                    "acodec": null
                }
            ]
        });
        let x_res = parse_probe_json(&x_cls, &x_json, None).await;
        assert!(x_res.is_portrait);
        assert_eq!(x_res.video_resolutions.len(), 1);
        assert_eq!(x_res.video_resolutions[0].height, 720);
        assert!(x_res.video_resolutions[0].has_h264);
    }
}

#[tokio::test]
async fn an_upload_date_with_wide_characters_never_panics() {
    let cls = classify_url("https://example.org/aula.mp4").unwrap();
    // Eight bytes, but the fourth is inside a character.
    let odd = parse_probe_json(&cls, &serde_json::json!({"upload_date":"日本ab"}), None).await;
    assert_eq!(odd.upload_date, None);
    let fine = parse_probe_json(&cls, &serde_json::json!({"upload_date":"20261222"}), None).await;
    assert_eq!(fine.upload_date.as_deref(), Some("2026-12-22"));
}

#[tokio::test]
async fn a_collection_without_a_title_gets_one_in_the_app_language() {
    let cls = classify_url("https://www.youtube.com/playlist?list=PL0123456789").unwrap();
    let rows = || serde_json::json!([{"id":"a","url":"https://www.youtube.com/watch?v=a"}]);
    crate::i18n::set(crate::i18n::Lang::En);
    let page = parse_page(&cls, serde_json::json!({"entries":rows()}), 1)
        .await
        .unwrap();
    assert_eq!(page.title, "Untitled playlist");
    crate::i18n::set(crate::i18n::Lang::Es);
    let page = parse_page(&cls, serde_json::json!({"title":" ","entries":rows()}), 1)
        .await
        .unwrap();
    assert_eq!(page.title, "Playlist sin título");
    crate::i18n::set(crate::i18n::Lang::Pt);
    let page = parse_page(&cls, serde_json::json!({"entries":rows()}), 1)
        .await
        .unwrap();
    assert_eq!(page.title, "Playlist sem título");
    let named = parse_page(
        &cls,
        serde_json::json!({"title":"Aulas","entries":rows()}),
        1,
    )
    .await
    .unwrap();
    assert_eq!(named.title, "Aulas");
}

#[tokio::test]
async fn a_cached_reading_is_reused_only_with_the_same_sign_in() {
    let dir = tempfile::tempdir().unwrap();
    // No engines in this folder: anything not cached fails to start.
    let bins = BinManager::with_root(dir.path().join("bin"));
    let url = "https://www.youtube.com/watch?v=aqz-KE-bpKQ";
    let cls = classify_url(url).unwrap();
    let service = ProbeService::new();
    let remember = |cookies: &CookieSource, title: &str| {
        let result = reading_titled(&cls, title);
        service.cache.lock().insert(
            cache_key(&cls.normalized_url, ProbeScope::SingleVideo, cookies),
            CachedProbe {
                created_at: Instant::now(),
                result,
            },
        );
    };
    let account = dir.path().join("conta.txt");
    fs::write(
        &account,
        "# Netscape HTTP Cookie File\n.youtube.com\tTRUE\t/\tTRUE\t0\tSID\tum\n",
    )
    .unwrap();
    let probe = |cookies: CookieSource| {
        service.probe_url(url, ProbeScope::SingleVideo, &bins, None, cookies)
    };
    remember(&CookieSource::None, "Sem conta");
    assert_eq!(probe(CookieSource::None).await.unwrap().title, "Sem conta");
    assert!(
        probe(CookieSource::File(account.clone())).await.is_err(),
        "a reading without the account is never reused after signing in"
    );
    remember(&CookieSource::File(account.clone()), "Com conta");
    // Each reading gets its own copy of the cookies: the same account in another file matches.
    let copy = dir.path().join("copia.txt");
    fs::copy(&account, &copy).unwrap();
    assert_eq!(
        probe(CookieSource::File(copy.clone())).await.unwrap().title,
        "Com conta"
    );
    assert_eq!(probe(CookieSource::None).await.unwrap().title, "Sem conta");
    // Another account is another origin.
    fs::write(
        &copy,
        "# Netscape HTTP Cookie File\n.youtube.com\tTRUE\t/\tTRUE\t0\tSID\tdois\n",
    )
    .unwrap();
    assert!(probe(CookieSource::File(copy)).await.is_err());
    assert!(probe(CookieSource::FirefoxBrowser).await.is_err());
}

#[cfg(test)]
fn reading_titled(cls: &Classification, title: &str) -> ProbeResult {
    ProbeResult {
        url: cls.normalized_url.clone(),
        classification: cls.clone(),
        extractor_key: "Youtube".into(),
        id: "aqz-KE-bpKQ".into(),
        title: title.into(),
        channel_or_artist: String::new(),
        upload_date: None,
        duration_s: None,
        thumb_url: None,
        is_portrait: false,
        is_playlist: false,
        playlist_title: None,
        playlist_count: None,
        entries: vec![],
        video_resolutions: vec![],
        best_audio_bytes: None,
        best_audio_acodec: None,
        audio_languages: vec![],
        manual_subtitles: vec![],
        auto_subtitles: vec![],
        chapters: vec![],
        is_live: false,
        is_upcoming: false,
        release_timestamp: None,
    }
}

#[test]
fn the_playlist_beside_a_short_link_is_read_from_youtube() {
    assert_eq!(
        extract_playlist_only_url("https://youtu.be/dQw4w9WgXcQ?list=PL123&si=x").as_deref(),
        Some("https://www.youtube.com/playlist?list=PL123")
    );
    assert_eq!(
        extract_playlist_only_url("https://music.youtube.com/watch?v=abc&list=OLAK5uy").as_deref(),
        Some("https://music.youtube.com/playlist?list=OLAK5uy")
    );
}

#[tokio::test]
async fn a_stuck_engine_is_stopped_at_the_limit() {
    #[cfg(windows)]
    let (exe, args) = (
        PathBuf::from(std::env::var_os("SystemRoot").unwrap())
            .join("System32")
            .join("ping.exe"),
        ["-n", "30", "127.0.0.1"],
    );
    #[cfg(unix)]
    let (exe, args) = (PathBuf::from("/bin/sleep"), ["30", "", ""]);
    let args: Vec<OsString> = args
        .iter()
        .filter(|a| !a.is_empty())
        .map(OsString::from)
        .collect();
    let started = Instant::now();
    assert!(run_bounded(&exe, &args, Duration::from_millis(300))
        .await
        .is_none());
    assert!(started.elapsed() < Duration::from_secs(10));
}

fn challenge_evidence(log: &str) -> (bool, bool) {
    let mut runtime = false;
    let mut requested = false;
    for line in log.lines() {
        let l = line.to_ascii_lowercase();
        runtime |= l.contains("js runtimes:") && l.contains("deno-");
        requested |= l.contains("[jsc:deno]") && l.contains("solving js challenges");
    }
    (runtime, requested)
}
#[test]
fn diagnostic_separates_runtime_from_challenge() {
    assert_eq!(challenge_evidence("deno --version"), (false, false));
    assert_eq!(
        challenge_evidence("[debug] JS runtimes: deno-2.5"),
        (true, false)
    );
    assert_eq!(
        challenge_evidence("[youtube] [jsc:deno] Solving JS challenges using deno"),
        (false, true)
    );
}

#[tokio::test]
async fn page_boundaries_include_unavailable_positions() {
    use serde_json::json;
    let cls = classify_url("https://www.youtube.com/playlist?list=PLtest").unwrap();
    let mut rows:Vec<_>=(1..=101).map(|i|json!({"id":i.to_string(),"url":format!("https://example.org/{i}"),"title":"title"})).collect();
    rows[31] = json!({"availability":"private","url":"https://example.org/private"});
    rows[32] = json!(null);
    let page = parse_page(&cls, json!({"entries":rows}), 1).await.unwrap();
    assert_eq!(page.next, Some(101));
    assert_eq!(page.entries.len(), 98);
    assert_eq!(page.entries[31].index, 34);
    let last = parse_page(&cls, json!({"entries":&rows[100..]}), 101)
        .await
        .unwrap();
    assert_eq!(Some(last.first), page.anchor);
    assert_eq!(last.entries[0].index, 101);
    assert!(last.next.is_none());
    assert!(parse_page(&cls, json!({"entries":[]}), 101).await.is_err());
    assert!(parse_page(&cls, json!({"entries":&rows[..100]}), 1)
        .await
        .unwrap()
        .next
        .is_none());
}
