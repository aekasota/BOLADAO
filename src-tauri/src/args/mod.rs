use crate::classify::MediaMode;
use crate::paths::{
    canonical_template, compile_ytdlp_output_template, compute_safe_trim_length, untitled_template,
    TEMP_SUBDIR_NAME,
};
use crate::spec::{
    AudioFormat, DownloadSpec, LiveDownloadMode, Mp3Quality, SponsorBlockAction, SubtitleMode,
    VideoProfile,
};
use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// Long options that user-supplied `extra_ytdlp_args` may NEVER set: they run
/// programs, read accounts or files, move the output, bypass the bandwidth proxy, replace the
/// engine, or break the progress and file lines Boladão reads.
const FORBIDDEN_EXTRA_FLAGS: &[&str] = &[
    "--exec",
    "--exec-before-download",
    "--alias",
    "--netrc",
    "--netrc-cmd",
    "--netrc-location",
    "--cookies",
    "--cookies-from-browser",
    "--output",
    "--paths",
    "--proxy",
    "--downloader",
    "--external-downloader",
    "--downloader-args",
    "--external-downloader-args",
    "--ffmpeg-location",
    "--js-runtimes",
    "--batch-file",
    "--config-location",
    "--config-locations",
    "--load-info-json",
    "--write-link",
    "--write-url-link",
    "--write-webloc-link",
    "--write-desktop-link",
    "--print",
    "--print-to-file",
    "--progress-template",
    "--newline",
    "--no-progress",
    "--plugin-dirs",
    "--update",
    "--update-to",
    "--rm-cache-dir",
    // Run FFmpeg or plugin code with free arguments, or write outside the job's folders.
    "--postprocessor-args",
    "--ppa",
    "--use-postprocessor",
    "--download-archive",
    "--cache-dir",
    "--write-pages",
    // Requests that skip the protected proxy or read local files.
    "--geo-verification-proxy",
    "--enable-file-urls",
    // Prints every request with its headers (cookies, tokens) into the log.
    "--print-traffic",
    // Fetches and runs code from the web.
    "--remote-components",
    // Change the text Boladão parses, or how yt-dlp names and checks files.
    "--encoding",
    "--color",
    "--compat-options",
    // Finish without downloading anything: the job would end with no file.
    "--simulate",
    "--skip-download",
    "--dump-json",
    "--dump-single-json",
    "--dump-pages",
    "--dump-user-agent",
    "--print-json",
    "--list-formats",
    "--list-subs",
    "--list-thumbnails",
    "--list-extractors",
    "--list-impersonate-targets",
    "--extractor-descriptions",
    "--get-url",
    "--get-title",
    "--get-id",
    "--get-thumbnail",
    "--get-description",
    "--get-duration",
    "--get-filename",
    "--get-format",
];
/// Allowed although a forbidden option starts with it: Boladão passes `--progress` itself.
const ALLOWED_EXACT_FLAGS: &[&str] = &["progress"];
/// Short forms of forbidden options. Short options are case-sensitive (`-p` is the password,
/// `-S` the format sort, `-f` the format).
/// `-e` is the hidden short form of `--get-title`.
const FORBIDDEN_SHORT_FLAGS: &[char] =
    &['o', 'O', 'P', 'a', 'U', 'n', 's', 'j', 'J', 'F', 'g', 'e'];
/// Short options that take a value: in a bundle such as `-fbest`, the rest is that value.
const SHORT_WITH_VALUE: &[char] = &[
    'f', 'S', 'o', 'O', 'P', 'a', 'u', 'p', '2', 'I', 'r', 'R', 'N', 't',
];

/// The forbidden option a token would set, as yt-dlp's parser reads it.
fn forbidden_flag(token: &str) -> Option<String> {
    if token == "--" {
        return Some(token.into());
    }
    if let Some(long) = token.strip_prefix("--") {
        // `--opt=value`, and any unambiguous prefix optparse expands (`--exe` is `--exec`).
        let name = long.split('=').next().unwrap_or(long).to_ascii_lowercase();
        if ALLOWED_EXACT_FLAGS.contains(&name.as_str()) {
            return None;
        }
        return FORBIDDEN_EXTRA_FLAGS
            .iter()
            .find(|f| {
                !name.is_empty() && f.strip_prefix("--").is_some_and(|f| f.starts_with(&name))
            })
            .map(|f| (*f).to_string());
    }
    // A bundle (`-xo PATH` is `-x -o PATH`) until the first option that takes a value.
    for c in token.strip_prefix('-')?.chars() {
        if FORBIDDEN_SHORT_FLAGS.contains(&c) {
            return Some(format!("-{c}"));
        }
        if SHORT_WITH_VALUE.contains(&c) {
            break;
        }
    }
    None
}

#[derive(Debug, Clone)]
pub enum CookieSource {
    None,
    File(PathBuf),
    FirefoxBrowser,
}

#[derive(Debug, Clone)]
pub struct ExecContext {
    pub ffmpeg_dir: PathBuf,
    pub deno_exe: PathBuf,
    pub proxy_url: Option<String>,
    pub fallback_limit_bps: Option<u64>,
    pub cookies: CookieSource,
    pub archive_file: Option<PathBuf>,
    pub apply_anti_429_sleep: bool,
    pub impersonate_target: Option<String>,
    pub playlist_index_override: Option<u32>,
    /// "Keep both" jobs: yt-dlp leaves the finished files in this folder of the job's own instead
    /// of `spec.output_root`. Partial files stay in `<output_root>\.boladao-tmp`.
    pub staging_dir: Option<PathBuf>,
    pub partial_dir: Option<PathBuf>,
}

/// Validates user-supplied extra arguments against forbidden options.
pub fn validate_extra_args(extra: &[String]) -> Result<(), String> {
    for raw in extra {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(forbidden) = forbidden_flag(trimmed) {
            return Err(tr!(
                "O argumento '{forbidden}' é controlado pelo Boladão e não pode ser usado nos extras.",
                "The argument '{forbidden}' is managed by Boladão and can't be used in the extras.",
                "El argumento '{forbidden}' lo controla Boladão y no se puede usar en los extras."
            ));
        }
    }
    Ok(())
}

/// Splits the extra-arguments text into tokens like a shell: blanks separate, `"…"` and `'…'`
/// group, `\"` and `\\` escape inside double quotes. Elsewhere a backslash stays (Windows paths).
pub fn split_extra_args(text: &str) -> Result<Vec<String>, String> {
    let unclosed = || {
        tr!(
            "Feche as aspas dos argumentos extras.",
            "Close the quotes in the extra arguments.",
            "Cierra las comillas de los argumentos extra."
        )
    };
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut started = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                started = true;
                loop {
                    match chars.next() {
                        Some('"') => break,
                        Some('\\') => match chars.peek() {
                            Some(&next @ ('"' | '\\')) => {
                                current.push(next);
                                chars.next();
                            }
                            _ => current.push('\\'),
                        },
                        Some(other) => current.push(other),
                        None => return Err(unclosed()),
                    }
                }
            }
            '\'' => {
                started = true;
                loop {
                    match chars.next() {
                        Some('\'') => break,
                        Some(other) => current.push(other),
                        None => return Err(unclosed()),
                    }
                }
            }
            c if c.is_whitespace() => {
                if started {
                    tokens.push(std::mem::take(&mut current));
                    started = false;
                }
            }
            other => {
                started = true;
                current.push(other);
            }
        }
    }
    if started {
        tokens.push(current);
    }
    Ok(tokens)
}

/// Settings feedback: splits the text the person typed and checks it as the queue would.
#[tauri::command]
pub fn parse_extra_args(text: String) -> Result<Vec<String>, String> {
    if text.chars().count() > 4096 {
        return Err(tr!(
            "Os argumentos extras passam de 4.096 caracteres.",
            "The extra arguments exceed 4,096 characters.",
            "Los argumentos extra superan los 4.096 caracteres."
        ));
    }
    let tokens = split_extra_args(&text)?;
    validate_extra_args(&tokens)?;
    Ok(tokens)
}

fn section_time(v: f64) -> String {
    let mut value = format!("{v:.6}");
    for _ in 0..4 {
        if value.ends_with('0') {
            value.pop();
        } else {
            break;
        }
    }
    value
}

#[test]
fn high_resolution_marks() {
    assert_eq!(section_time(1.123456), "1.123456");
    assert_eq!(section_time(12.5), "12.50");
}

/// Builds the complete yt-dlp argument list without a shell.
pub fn build_ytdlp_args(
    url: &str,
    spec: &DownloadSpec,
    ctx: &ExecContext,
) -> Result<Vec<OsString>, String> {
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err(tr!(
            "URL inválida: apenas http:// e https:// são permitidos.",
            "Invalid URL: only http:// and https:// are allowed.",
            "URL no válida: solo se permiten http:// y https://."
        ));
    }
    validate_extra_args(&spec.extra_ytdlp_args)?;

    let mut args: Vec<OsString> = Vec::with_capacity(48);
    let push = |v: &mut Vec<OsString>, s: &str| v.push(OsString::from(s));
    let push2 = |v: &mut Vec<OsString>, a: &str, b: &str| {
        v.push(OsString::from(a));
        v.push(OsString::from(b));
    };

    // Base deterministic & progress-telemetry flags
    push(&mut args, "--ignore-config");
    push2(&mut args, "--encoding", "utf-8");
    push2(&mut args, "--color", "never");
    push(&mut args, "--newline");
    push(&mut args, "--progress");
    push2(&mut args, "--progress-delta", "0.15");
    push2(
        &mut args,
        "--progress-template",
        "download:BOLADAO_DL %(progress)j",
    );
    push2(
        &mut args,
        "--progress-template",
        "postprocess:BOLADAO_PP %(progress)j",
    );
    push2(&mut args, "--print", "after_move:BOLADAO_FILE %(filepath)j");

    // Plugins are Python code from folders Boladão doesn't manage: no job loads them.
    push(&mut args, "--no-plugin-dirs");

    // Embedded FFmpeg + Deno JS runtime
    args.push(OsString::from("--ffmpeg-location"));
    args.push(ctx.ffmpeg_dir.as_os_str().to_os_string());
    push2(
        &mut args,
        "--js-runtimes",
        &format!("deno:{}", ctx.deno_exe.display()),
    );

    // Bandwidth limiter local proxy (or fallback --limit-rate)
    if let Some(proxy) = &ctx.proxy_url {
        if proxy.starts_with("http://mobile:") {
            push2(&mut args, "--playlist-end", "1");
            push2(&mut args, "--downloader", "native");
        }
        push2(&mut args, "--proxy", proxy);
        // Force native downloader on HLS/DASH so traffic stays inside our token-bucket proxy
        push2(&mut args, "--downloader", "dash,m3u8:native");
    } else if let Some(bps) = ctx.fallback_limit_bps {
        if bps > 0 {
            push2(&mut args, "--limit-rate", &bps.to_string());
        }
    }

    // Output directories (temp on same disk as destination!) & Windows sanitization.
    // Filenames are trimmed for the folder yt-dlp actually writes to, the job's own one included.
    let home_dir = ctx
        .staging_dir
        .as_deref()
        .unwrap_or(spec.output_root.as_path());
    let temp_dir = ctx
        .partial_dir
        .clone()
        .unwrap_or_else(|| spec.output_root.join(TEMP_SUBDIR_NAME));
    push2(
        &mut args,
        "--paths",
        &format!("home:{}", home_dir.display()),
    );
    push2(
        &mut args,
        "--paths",
        &format!("temp:{}", temp_dir.display()),
    );

    // `{tipo}` becomes the folder of the media type, in the interface language.
    let kind_folder = match spec.mode {
        MediaMode::Audio => tr!("Música", "Music", "Música"),
        MediaMode::Video => tr!("Vídeos", "Videos", "Videos"),
    };
    let mut tpl = canonical_template(&spec.output_template).replace("{tipo}", &kind_folder);
    if spec.playlist_numbering && !tpl.contains("{nn}") {
        if let Some(idx) = tpl.rfind(['\\', '/']) {
            let (prefix, rest) = tpl.split_at(idx + 1);
            tpl = format!("{prefix}{{nn}} - {rest}");
        } else {
            tpl = format!("{{nn}} - {tpl}");
        }
    }
    // If expanded from a playlist into individual jobs, allow deterministic numbering via playlist_index_override
    let mut compiled_tpl = compile_ytdlp_output_template(&tpl);
    if let Some(idx) = ctx.playlist_index_override {
        compiled_tpl = compiled_tpl.replace("%(playlist_index|01)02d", &format!("{idx:02}"));
    }

    if let Some(edits) = &spec.edits {
        if !edits.name.is_empty() {
            let name = crate::paths::sanitize_windows_component(&edits.name);
            let name = crate::paths::clip_name(&name, crate::paths::NAME_TEXT_MAX);
            let name = name.trim_end().replace('%', "%%");
            let at = compiled_tpl.rfind(['/', '\\']).map_or(0, |i| i + 1);
            compiled_tpl.replace_range(at.., &format!("{name}.%(ext)s"));
        }
    }
    let trim_len = compute_safe_trim_length(home_dir, &tpl);
    push2(&mut args, "--output", &compiled_tpl);
    if spec.split_chapters {
        let mut chapter_tpl = compiled_tpl.replace(
            &untitled_template(),
            "%(section_number)02d - %(section_title)s",
        );
        if chapter_tpl == compiled_tpl {
            let at = chapter_tpl.rfind(['/', '\\']).map_or(0, |i| i + 1);
            chapter_tpl.insert_str(at, "%(section_number)02d - ");
        }
        push2(&mut args, "--output", &format!("chapter:{chapter_tpl}"));
    }
    push(&mut args, "--windows-filenames");
    push2(&mut args, "--trim-filenames", &trim_len.to_string());
    push(&mut args, "--no-mtime");

    // Playlists are expanded by Boladão into grouped jobs EXCEPT when concat_playlist is selected
    if spec.concat_playlist {
        push(&mut args, "--yes-playlist");
        push2(&mut args, "--concat-playlist", "always");
    } else {
        push(&mut args, "--no-playlist");
    }

    push2(&mut args, "--concurrent-fragments", "4");
    push2(&mut args, "--retries", "10");
    push2(&mut args, "--fragment-retries", "10");
    push2(&mut args, "--retry-sleep", "exp=1:20");

    // Large playlist anti-429 sleep preset (`-t sleep` verified in yt-dlp 2026.10.26)
    if ctx.apply_anti_429_sleep {
        push2(&mut args, "--sleep-subtitles", "5");
        push2(&mut args, "--sleep-requests", "0.75");
        push2(&mut args, "--sleep-interval", "10");
        push2(&mut args, "--max-sleep-interval", "20");
    }

    if let Some(target) = &ctx.impersonate_target {
        push2(&mut args, "--impersonate", target);
    }

    if spec.use_download_archive {
        if let Some(archive) = &ctx.archive_file {
            args.push(OsString::from("--download-archive"));
            args.push(archive.as_os_str().to_os_string());
        }
    }

    match &ctx.cookies {
        CookieSource::None => {}
        CookieSource::File(p) => {
            args.push(OsString::from("--cookies"));
            args.push(p.as_os_str().to_os_string());
        }
        CookieSource::FirefoxBrowser => {
            push2(&mut args, "--cookies-from-browser", "firefox");
        }
    }

    // Mode-specific flags
    match spec.mode {
        MediaMode::Audio => {
            match spec.audio_format {
                AudioFormat::Original
                | AudioFormat::Flac
                | AudioFormat::Alac
                | AudioFormat::Wav
                | AudioFormat::Aiff => {
                    push2(&mut args, "-f", "ba/b");
                    push(&mut args, "-x");
                    push2(&mut args, "--audio-format", "best");
                }
                AudioFormat::Mp3 => {
                    push2(&mut args, "-f", "ba/b");
                    push(&mut args, "-x");
                    push2(&mut args, "--audio-format", "mp3");
                    match spec.mp3_quality {
                        Mp3Quality::V0 => push2(&mut args, "--audio-quality", "0"),
                        Mp3Quality::Cbr320 => push2(&mut args, "--audio-quality", "320K"),
                    }
                }
                AudioFormat::M4a => {
                    push2(&mut args, "-f", "ba[acodec^=mp4a]/ba/b");
                    push(&mut args, "-x");
                    push2(&mut args, "--audio-format", "m4a");
                }
                AudioFormat::Opus => {
                    push2(&mut args, "-f", "ba/b");
                    push(&mut args, "-x");
                    push2(&mut args, "--audio-format", "opus");
                }
            }

            if spec.embed_metadata {
                push(&mut args, "--embed-metadata");
            }
            if spec.parse_artist_title {
                push2(
                    &mut args,
                    "--parse-metadata",
                    "title:%(artist)s - %(track)s",
                );
            }
            if spec.clean_music_title {
                push2(
                    &mut args,
                    "--replace-in-metadata",
                    "title,track",
                    // Remove common video noise suffixes
                );
                // Add regex pattern and empty replacement for --replace-in-metadata (takes 3 args: FIELDS REGEX REPLACE)
                push(
                    &mut args,
                    r"(?i)\s*[\(\[](official\s*(music\s*)?video|lyric\s*video|visualizer|official\s*audio|clipe\s*oficial|hd|4k)[\)\]]",
                );
                push(&mut args, "");
            }

            // Square 1:1 album cover art using comma-free algebraic min(iw,ih) = (iw+ih-abs(iw-ih))/2
            // so Python shlex.split inside yt-dlp `--ppa` and FFmpeg filtergraph never clash on commas/quotes!
            if spec.embed_square_cover && spec.audio_format.supports_square_cover() {
                const SQUARE_CROP: &str = "crop=(iw+ih-abs(iw-ih))/2:(iw+ih-abs(iw-ih))/2";
                if spec.audio_format.uses_workshop_conversion() {
                    // Save square-cropped png alongside temp so Workshop embeds 1:1 art into FLAC/ALAC even if source was .jpg!
                    push(&mut args, "--write-thumbnail");
                    push2(&mut args, "--convert-thumbnails", "png");
                    push2(
                        &mut args,
                        "--ppa",
                        &format!("ThumbnailsConvertor+ffmpeg_o:-vf {SQUARE_CROP}"),
                    );
                } else {
                    push(&mut args, "--embed-thumbnail");
                    // Converting to png forces ThumbnailsConvertor to run even when YouTube serves a 16:9 .jpg!
                    push2(&mut args, "--convert-thumbnails", "png");
                    push2(
                        &mut args,
                        "--ppa",
                        &format!("ThumbnailsConvertor+ffmpeg_o:-vf {SQUARE_CROP}"),
                    );
                    push2(
                        &mut args,
                        "--ppa",
                        &format!("EmbedThumbnail+ffmpeg_o:-c:v mjpeg -q:v 2 -vf {SQUARE_CROP}"),
                    );
                }
            }
        }
        MediaMode::Video => {
            let mut sort_parts: Vec<String> = Vec::new();
            if let Some(h) = spec.max_height {
                sort_parts.push(format!("res:{h}"));
            }
            if let Some(lang) = &spec.audio_language {
                if !lang.is_empty() && lang != "original" {
                    sort_parts.push(format!("lang:{lang}"));
                }
            }

            match spec.video_profile {
                VideoProfile::Compatible => {
                    push2(&mut args, "-f", "bv*+ba/b");
                    sort_parts.push("vcodec:h264".to_string());
                    sort_parts.push("acodec:aac".to_string());
                    push2(&mut args, "-S", &sort_parts.join(","));
                    push2(&mut args, "--merge-output-format", "mp4");
                    push2(&mut args, "--remux-video", "mp4");
                }
                VideoProfile::MaxQuality => {
                    push2(&mut args, "-f", "bv*+ba/b");
                    if !sort_parts.is_empty() {
                        push2(&mut args, "-S", &sort_parts.join(","));
                    }
                    push2(&mut args, "--merge-output-format", "mkv");
                }
                VideoProfile::Custom => {
                    push2(&mut args, "-f", "bv*+ba/b");
                    if let Some(vc) = &spec.custom_vcodec {
                        if !vc.is_empty() {
                            sort_parts.push(format!("vcodec:{vc}"));
                        }
                    }
                    if !sort_parts.is_empty() {
                        push2(&mut args, "-S", &sort_parts.join(","));
                    }
                    push2(
                        &mut args,
                        "--merge-output-format",
                        spec.custom_container.as_str(),
                    );
                }
            }

            if spec.embed_metadata {
                push(&mut args, "--embed-metadata");
            }
            if spec.embed_chapters {
                push(&mut args, "--embed-chapters");
            }

            match spec.subtitle_mode {
                SubtitleMode::Off => {}
                SubtitleMode::Embed => {
                    push(&mut args, "--write-subs");
                    if spec.include_auto_subs {
                        push(&mut args, "--write-auto-subs");
                    }
                    if !spec.subtitle_langs.is_empty() {
                        push2(&mut args, "--sub-langs", &spec.subtitle_langs.join(","));
                    }
                    push(&mut args, "--embed-subs");
                }
                SubtitleMode::SidecarSrt => {
                    push(&mut args, "--write-subs");
                    if spec.include_auto_subs {
                        push(&mut args, "--write-auto-subs");
                    }
                    if !spec.subtitle_langs.is_empty() {
                        push2(&mut args, "--sub-langs", &spec.subtitle_langs.join(","));
                    }
                    push2(&mut args, "--convert-subs", "srt");
                }
            }

            // If burn_subtitles is enabled in Workshop and subtitles weren't already written, write sidecar srt
            if spec.workshop.burn_subtitles && spec.subtitle_mode == SubtitleMode::Off {
                push(&mut args, "--write-subs");
                if spec.include_auto_subs {
                    push(&mut args, "--write-auto-subs");
                }
                if !spec.subtitle_langs.is_empty() {
                    push2(&mut args, "--sub-langs", &spec.subtitle_langs.join(","));
                }
                push2(&mut args, "--convert-subs", "srt");
            }
        }
    }

    // SponsorBlock (works for both Audio e.g. music_offtopic and Video)
    match spec.sponsorblock_action {
        SponsorBlockAction::Off => {}
        SponsorBlockAction::Remove => {
            if !spec.sponsorblock_categories.is_empty() {
                push2(
                    &mut args,
                    "--sponsorblock-remove",
                    &spec.sponsorblock_categories.join(","),
                );
            }
        }
        SponsorBlockAction::Mark => {
            if !spec.sponsorblock_categories.is_empty() {
                push2(
                    &mut args,
                    "--sponsorblock-mark",
                    &spec.sponsorblock_categories.join(","),
                );
            }
        }
    }

    // Section trimming (`--download-sections "*start-end"`)
    if spec.section_start_s.is_some() || spec.section_end_s.is_some() {
        let start = spec
            .section_start_s
            .map(section_time)
            .unwrap_or_else(|| "0".to_string());
        let end = spec
            .section_end_s
            .map(section_time)
            .unwrap_or_else(|| "inf".to_string());
        push2(&mut args, "--download-sections", &format!("*{start}-{end}"));
        // The precise cut recodes the clip: it comes with the encoder of the app's policy
        // (`precise_cut_args`), never with yt-dlp's CPU default.
    }

    if spec.split_chapters {
        push(&mut args, "--split-chapters");
    }

    match spec.live_mode {
        LiveDownloadMode::FromNow => {}
        LiveDownloadMode::FromStart => {
            push(&mut args, "--live-from-start");
        }
        LiveDownloadMode::WaitForPremiere => {
            push2(&mut args, "--wait-for-video", "15-120");
        }
    }

    for extra in &spec.extra_ytdlp_args {
        let trimmed = extra.trim();
        if !trimmed.is_empty() {
            push(&mut args, trimmed);
        }
    }

    // Separate options from URL with `--` so a weird URL never parses as an option
    push(&mut args, "--");
    push(&mut args, url);

    Ok(args)
}

/// Where a precise cut is written: the profile's container (its extension and FFmpeg muxer),
/// the codec family that container takes, and its sound. The cut never depends on the format
/// the site offers: a lone WebM is recoded into the profile's MP4 or MKV as well.
struct CutTarget {
    container: &'static str,
    muxer: &'static str,
    family: &'static str,
    audio: [&'static str; 4],
}
fn cut_target(spec: &DownloadSpec) -> CutTarget {
    use crate::spec::VideoContainer;
    const AAC: [&str; 4] = ["-c:a", "aac", "-b:a", "192k"];
    const OPUS: [&str; 4] = ["-c:a", "libopus", "-b:a", "160k"];
    let container = match spec.video_profile {
        VideoProfile::Compatible => VideoContainer::Mp4,
        VideoProfile::MaxQuality => VideoContainer::Mkv,
        VideoProfile::Custom => spec.custom_container,
    };
    let codec = match spec.video_profile {
        VideoProfile::Custom => spec.custom_vcodec.as_deref().unwrap_or_default(),
        _ => "",
    };
    let hevc = ["hev", "hvc", "h265"].iter().any(|p| codec.starts_with(p));
    let family = match container {
        VideoContainer::Webm => "vp9",
        _ if hevc => "hevc",
        VideoContainer::Mov => "h264",
        _ if codec.starts_with("av01") || codec == "av1" => "av1",
        _ if codec.starts_with("vp9") || codec.starts_with("vp09") => "vp9",
        _ => "h264",
    };
    let (muxer, audio) = match container {
        VideoContainer::Mp4 => ("mp4", AAC),
        VideoContainer::Mkv => ("matroska", AAC),
        VideoContainer::Webm => ("webm", OPUS),
        VideoContainer::Mov => ("mov", AAC),
    };
    CutTarget {
        container: container.as_str(),
        muxer,
        family,
        audio,
    }
}

/// The encoder of a precise cut of a video (`--force-keyframes-at-cuts` recodes the clip), by
/// the app's single policy: none when nothing is cut precisely.
pub fn precise_cut_encoder(
    spec: &DownloadSpec,
    caps: &crate::bins::FfmpegCapabilities,
) -> Option<crate::studio::EncoderChoice> {
    let ranged = spec.section_start_s.is_some() || spec.section_end_s.is_some();
    (spec.force_keyframes_at_cuts && ranged && spec.mode == MediaMode::Video).then(|| {
        crate::studio::video_encoder_for(cut_target(spec).family, spec.workshop.prefers_gpu(), caps)
    })
}

/// yt-dlp options of a precise cut. Its FFmpeg recodes the clip in the downloader, and again
/// where `--force-keyframes-at-cuts` makes the chapter cutters recode: each gets the encoder
/// of `precise_cut_encoder`, after yt-dlp's own options (`ffmpeg_o`). Audio needs no encoder.
pub fn precise_cut_args(
    spec: &DownloadSpec,
    caps: &crate::bins::FfmpegCapabilities,
) -> Vec<OsString> {
    let ranged = spec.section_start_s.is_some() || spec.section_end_s.is_some();
    if !(spec.force_keyframes_at_cuts && ranged) {
        return Vec::new();
    }
    let mut args = vec![OsString::from("--force-keyframes-at-cuts")];
    let Some(choice) = precise_cut_encoder(spec, caps) else {
        return args;
    };
    let target = cut_target(spec);
    let mut video = vec!["-c:v".to_owned(), choice.encoder.to_owned()];
    let mut flags = Vec::new();
    crate::workshop::append_quality_flags(
        &mut flags,
        choice.encoder,
        crate::spec::ReencodeQuality::High,
    );
    video.extend(flags.iter().map(|a| a.to_string_lossy().into_owned()));
    match (target.family, choice.encoder) {
        // 8-bit 4:2:0 plays everywhere, also from a 10-bit source.
        ("h264", e) if e.ends_with("_qsv") => video.extend(["-pix_fmt".into(), "nv12".into()]),
        ("h264", _) => video.extend(["-pix_fmt".into(), "yuv420p".into()]),
        // Constant quality on libvpx needs no target rate.
        (_, "libvpx-vp9") => video.extend(["-b:v".into(), "0".into()]),
        _ => {}
    }
    let video = video.join(" ");
    // The downloader names its muxer after the site's format; the last `-f` wins, so the cut is
    // the profile's container, and the remux gives the file that extension (checked with yt-dlp
    // 2026.12.12 on a lone WebM: an H.264 MP4 cut to the frame).
    let cut = format!(
        "ffmpeg_o:-f {} {video} {}",
        target.muxer,
        target.audio.join(" ")
    );
    args.extend(
        ["--remux-video", target.container, "--downloader-args"]
            .map(OsString::from)
            .into_iter()
            .chain([OsString::from(cut)]),
    );
    // The chapter cutters run after the remux, on a file already in the profile's container.
    for cutter in ["ModifyChapters", "SplitChapters"] {
        args.extend([
            "--postprocessor-args".into(),
            format!("{cutter}+ffmpeg_o:{video}").into(),
        ]);
    }
    args
}

/// A failed download with a precise cut. A site that cannot seek is `format_unavailable` with
/// the way out; on the GPU, the encoder itself named as the cause is `gpu_encoder_failed`
/// (with "Try on the CPU"). A network, site or disk error keeps the usual reading (`None`).
pub fn precise_cut_failure(
    stderr: &str,
    choice: Option<crate::studio::EncoderChoice>,
) -> Option<crate::studio::StudioFailure> {
    let choice = choice?;
    if cannot_seek(stderr) {
        return Some(unseekable_cut(stderr));
    }
    choice.hardware.then_some(())?;
    let named = crate::studio::ffmpeg_failure(stderr, &[]);
    (named.error.code == "encoder_unavailable").then(|| crate::studio::gpu_failure(stderr, &[]))
}

/// The classified error of a failed download, when its clip explains it: a site that cannot
/// seek (any clip, sound or picture, precise or by keyframe) is `format_unavailable` with the
/// way out, and a precise cut whose GPU encoder failed is `gpu_encoder_failed`. A download
/// without a clip is never read as a cut (`None`: the usual reading of yt-dlp's log).
pub fn download_failure(
    stderr: &str,
    spec: &DownloadSpec,
    caps: &crate::bins::FfmpegCapabilities,
) -> Option<crate::studio::StudioFailure> {
    let ranged = spec.section_start_s.is_some() || spec.section_end_s.is_some();
    if ranged && cannot_seek(stderr) {
        return Some(unseekable_cut(stderr));
    }
    precise_cut_failure(stderr, precise_cut_encoder(spec, caps))
}

/// The site serves no byte ranges, so yt-dlp's FFmpeg cannot seek to the clip: an I/O error
/// while reading or seeking, without a network failure. AVERROR_INVALIDDATA (-1094995529)
/// ends it, shown on Windows as the exit code 3199971767 (checked with yt-dlp 2026.12.12).
fn cannot_seek(stderr: &str) -> bool {
    let lower = stderr.to_ascii_lowercase();
    let has = |needles: &[&str]| needles.iter().any(|n| lower.contains(n));
    let network = has(&[
        "connection reset",
        "connection refused",
        "timed out",
        "http error",
        "server returned",
    ]);
    !network
        && has(&[
            "error during demuxing: i/o error",
            "read error at pos",
            "seek to desired resync point failed",
            "exited with code 3199971767",
        ])
}

/// The failure of a precise cut on a site that cannot seek. Cutting by keyframe does not help
/// there (it reads the same way and leaves a broken file), so the way out is the whole video.
pub(crate) fn unseekable_cut(stderr: &str) -> crate::studio::StudioFailure {
    let mut f = crate::studio::ffmpeg_failure(stderr, &[]);
    f.error.code = "format_unavailable".into();
    f.error.message_pt = tr!(
        "Este site não deixa cortar o trecho direto.",
        "This site doesn't allow cutting the clip directly.",
        "Este sitio no permite cortar el fragmento directamente."
    );
    f.error.hint_pt = Some(tr!(
        "Baixe o vídeo inteiro e corte o trecho na Oficina.",
        "Download the whole video and cut the clip in the Workshop.",
        "Descarga el video completo y corta el fragmento en el Taller."
    ));
    f.error.action = crate::errors::ErrorAction::ChangeFormat;
    f.error.transient = false;
    f
}

/// Options whose value is private. A long name also hides under any prefix yt-dlp expands.
const SECRET_LONG: &[&str] = &[
    "--username",
    "--password",
    "--twofactor",
    "--video-password",
    "--ap-username",
    "--ap-password",
    "--cookies",
    "--cookies-from-browser",
    "--add-header",
    "--add-headers",
    "--extractor-args",
    "--client-certificate",
    "--client-certificate-key",
    "--client-certificate-password",
];
/// `-u` (username), `-p` (password) and `-2` (two-factor code).
const SECRET_SHORT: &[char] = &['u', 'p', '2'];

/// Where a private value starts in `token`: the part that may be shown, and whether the value
/// is the next argument instead of the rest of the token (`-pX`, `-xpX`, `--pass=X`).
fn secret_split(token: &str) -> Option<(&str, bool)> {
    if let Some(long) = token.strip_prefix("--") {
        let (name, inline) = match long.split_once('=') {
            Some((name, _)) => (name, true),
            None => (long, false),
        };
        let lower = name.to_ascii_lowercase();
        let secret = !lower.is_empty()
            && SECRET_LONG
                .iter()
                .any(|s| s.strip_prefix("--").is_some_and(|s| s.starts_with(&lower)));
        return secret.then(|| (token.get(..2 + name.len()).unwrap_or(token), !inline));
    }
    for (i, c) in token.strip_prefix('-')?.char_indices() {
        if SECRET_SHORT.contains(&c) {
            let cut = 1 + i + c.len_utf8();
            return Some((token.get(..cut).unwrap_or(token), cut >= token.len()));
        }
        if SHORT_WITH_VALUE.contains(&c) {
            return None;
        }
    }
    None
}

/// Formats an executable + `OsString` slice as a readable, copy-pasteable Windows command line
/// (redacting session proxy credentials so copying to share doesn't leak local session tokens, or optional).
pub fn format_equivalent_command(exe: &Path, args: &[OsString], redact_proxy_auth: bool) -> String {
    let quote = |s: &str| -> String {
        if s.is_empty()
            || s.contains(|c: char| c.is_whitespace() || matches!(c, '"' | '&' | '|' | '(' | ')'))
        {
            format!("\"{}\"", s.replace('"', "\\\""))
        } else {
            s.to_string()
        }
    };

    let mut parts = Vec::with_capacity(args.len() + 1);
    parts.push(quote(&exe.to_string_lossy()));

    let mut secret = false;
    let mut redact_next = false;
    for arg in args {
        let raw = arg.to_string_lossy();
        if redact_proxy_auth {
            if secret {
                parts.push("<privado>".into());
                secret = false;
                continue;
            }
            if let Some((visible, next)) = secret_split(&raw) {
                parts.push(quote(visible));
                if next {
                    secret = true
                } else {
                    parts.push("<privado>".into())
                }
                continue;
            }
            if raw.starts_with("https://") || raw.starts_with("http://") && !redact_next {
                if let Ok(mut url) = url::Url::parse(&raw) {
                    let _ = url.set_username("");
                    let _ = url.set_password(None);
                    url.set_fragment(None);
                    let safe = url
                        .query_pairs()
                        .filter(|(k, _)| matches!(k.as_ref(), "v" | "list" | "t" | "index"))
                        .map(|(k, v)| (k.into_owned(), v.into_owned()))
                        .collect::<Vec<_>>();
                    url.set_query(None);
                    if !safe.is_empty() {
                        url.query_pairs_mut().extend_pairs(safe);
                    }
                    parts.push(quote(url.as_str()));
                    continue;
                }
            }
        }
        if redact_next && redact_proxy_auth {
            redact_next = false;
            if let Some(at_pos) = raw.find('@') {
                let redacted = format!("http://<sessao>{}", &raw[at_pos..]);
                parts.push(quote(&redacted));
                continue;
            }
        }
        if raw == "--proxy" {
            redact_next = true;
        }
        parts.push(quote(&raw));
    }
    parts.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(windows)]
    use crate::spec::builtin_presets;

    #[test]
    fn a_precise_cut_recodes_with_the_encoder_policy() {
        use crate::studio::CpuReason;
        let nv = crate::bins::FfmpegCapabilities {
            hw_encoders: vec!["h264_nvenc".into(), "av1_nvenc".into()],
            gpu_checked: true,
            ..Default::default()
        };
        let mut spec = DownloadSpec {
            mode: MediaMode::Video,
            video_profile: VideoProfile::Compatible,
            section_start_s: Some(10.),
            section_end_s: Some(20.),
            force_keyframes_at_cuts: true,
            ..Default::default()
        };
        // yt-dlp never recodes with its own CPU default: the flag comes only with the encoder.
        let args = build_ytdlp_args("https://site.test/v", &spec, &test_ctx()).unwrap();
        assert!(!args.iter().any(|a| a == "--force-keyframes-at-cuts"));
        let c = precise_cut_encoder(&spec, &nv).unwrap();
        assert_eq!((c.encoder, c.cpu_reason), ("h264_nvenc", None));
        // The cut is written in the profile's container whatever format the site offers (a
        // lone WebM included), and the file ends with that extension.
        let video = "-c:v h264_nvenc -cq 19 -preset p5 -pix_fmt yuv420p";
        let cut = format!("ffmpeg_o:-f mp4 {video} -c:a aac -b:a 192k");
        let expected = [
            "--force-keyframes-at-cuts".to_string(),
            "--remux-video".into(),
            "mp4".into(),
            "--downloader-args".into(),
            cut,
            "--postprocessor-args".into(),
            format!("ModifyChapters+ffmpeg_o:{video}"),
            "--postprocessor-args".into(),
            format!("SplitChapters+ffmpeg_o:{video}"),
        ]
        .map(OsString::from);
        assert_eq!(precise_cut_args(&spec, &nv), expected);
        let downloader = |spec: &DownloadSpec| {
            let args = precise_cut_args(spec, &nv);
            let at = args.iter().position(|a| a == "--downloader-args").unwrap();
            let remux = args.iter().position(|a| a == "--remux-video").unwrap();
            (
                args[remux + 1].to_string_lossy().into_owned(),
                args[at + 1].to_string_lossy().into_owned(),
            )
        };
        // Max quality: Matroska.
        spec.video_profile = VideoProfile::MaxQuality;
        assert_eq!(
            downloader(&spec),
            (
                "mkv".into(),
                format!("ffmpeg_o:-f matroska {video} -c:a aac -b:a 192k")
            )
        );
        // A WebM of the person's own takes a WebM codec and sound.
        spec.video_profile = VideoProfile::Custom;
        spec.custom_container = crate::spec::VideoContainer::Webm;
        assert_eq!(
            precise_cut_encoder(&spec, &nv).unwrap().encoder,
            "av1_nvenc"
        );
        assert_eq!(
            downloader(&spec),
            (
                "webm".into(),
                "ffmpeg_o:-f webm -c:v av1_nvenc -cq 19 -preset p5 -c:a libopus -b:a 160k".into()
            )
        );
        // The CPU only with its reason ("Try on the CPU").
        spec.video_profile = VideoProfile::Compatible;
        spec.workshop.gpu_off = true;
        let c = precise_cut_encoder(&spec, &nv).unwrap();
        assert_eq!(
            (c.encoder, c.cpu_reason),
            ("libx264", Some(CpuReason::GpuOff))
        );
        // Without a range, or without the precise cut, nothing is recoded.
        spec.force_keyframes_at_cuts = false;
        assert!(precise_cut_encoder(&spec, &nv).is_none());
        assert!(precise_cut_args(&spec, &nv).is_empty());
        spec.force_keyframes_at_cuts = true;
        spec.section_start_s = None;
        spec.section_end_s = None;
        assert!(precise_cut_args(&spec, &nv).is_empty());
        // Audio: yt-dlp's FFmpeg recodes only the sound.
        spec.section_end_s = Some(20.);
        spec.mode = MediaMode::Audio;
        assert!(precise_cut_encoder(&spec, &nv).is_none());
        assert_eq!(
            precise_cut_args(&spec, &nv),
            [OsString::from("--force-keyframes-at-cuts")]
        );
    }

    /// The real engines, and yt-dlp where `vendor/bin` keeps it: the installed app has it in a
    /// folder per version, which is what `ytdlp_exe` answers.
    fn vendor_engines() -> Option<(std::sync::Arc<crate::bins::BinManager>, PathBuf)> {
        let bins = crate::studio::vendor_bins()?;
        let folder = bins.deno_exe().parent()?.with_file_name("ytdlp");
        let ytdlp = folder.join(if cfg!(windows) {
            "yt-dlp.exe"
        } else {
            "yt-dlp"
        });
        if !ytdlp.is_file() {
            eprintln!("sem o yt-dlp em vendor/bin: o teste pula");
            return None;
        }
        Some((bins, ytdlp))
    }

    /// Six seconds of picture (AV1 on the GPU, no CPU fallback) and tone, written by `format`
    /// (`webm` one file; `dash` a manifest with a video-only and an audio-only stream).
    fn gpu_source(bins: &crate::bins::BinManager, folder: &Path, format: &str) -> bool {
        let mut cmd = std::process::Command::new(bins.ffmpeg_exe());
        cmd.current_dir(folder)
            .args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-y",
                "-f",
                "lavfi",
                "-i",
            ])
            .arg("testsrc2=size=640x360:rate=30:duration=6")
            .args(["-f", "lavfi", "-i", "sine=frequency=440:duration=6"])
            .args(["-map", "0:v", "-map", "1:a", "-shortest"])
            .args([
                "-c:v",
                "av1_nvenc",
                "-preset",
                "p4",
                "-cq",
                "30",
                "-b:v",
                "0",
            ]);
        if format == "dash" {
            cmd.args(["-g", "60", "-c:a", "aac", "-b:a", "96k", "-f", "dash"])
                .args([
                    "-seg_duration",
                    "2",
                    "-use_template",
                    "1",
                    "-use_timeline",
                    "0",
                ])
                .args(["-adaptation_sets", "id=0,streams=v id=1,streams=a"])
                .arg("manifest.mpd");
        } else {
            cmd.args(["-c:a", "libopus", "-b:a", "96k", "clip.webm"]);
        }
        cmd.status().is_ok_and(|s| s.success())
    }

    /// A local site that serves `folder` and answers byte ranges, as yt-dlp's FFmpeg seeks.
    async fn local_site(folder: PathBuf) -> u16 {
        use axum::extract::Path as Name;
        use axum::http::{header, HeaderMap, StatusCode};
        use axum::response::IntoResponse;
        let serve = move |Name(name): Name<String>, headers: HeaderMap| {
            let folder = folder.clone();
            async move {
                let kind = match name.rsplit('.').next() {
                    Some("webm") => "video/webm",
                    Some("mpd") => "application/dash+xml",
                    _ => "video/mp4",
                };
                let Ok(bytes) = std::fs::read(folder.join(&name)) else {
                    return StatusCode::NOT_FOUND.into_response();
                };
                let size = bytes.len();
                let range = headers
                    .get(header::RANGE)
                    .and_then(|v| v.to_str().ok())
                    .and_then(|v| v.strip_prefix("bytes="))
                    .and_then(|v| v.split_once('-'));
                let start = range.and_then(|(a, _)| a.parse().ok()).unwrap_or(0);
                let end = range
                    .and_then(|(_, b)| b.parse().ok())
                    .map_or(size - 1, |e: usize| e.min(size - 1));
                let status = if range.is_some() {
                    StatusCode::PARTIAL_CONTENT
                } else {
                    StatusCode::OK
                };
                (
                    status,
                    [
                        (header::CONTENT_TYPE, kind.to_owned()),
                        (header::ACCEPT_RANGES, "bytes".to_owned()),
                        (header::CONTENT_RANGE, format!("bytes {start}-{end}/{size}")),
                    ],
                    bytes[start..=end].to_vec(),
                )
                    .into_response()
            }
        };
        let site = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = site.local_addr().unwrap().port();
        let app = axum::Router::new().route("/{name}", axum::routing::get(serve));
        tokio::spawn(async move { axum::serve(site, app).await });
        port
    }

    /// Runs the app's own yt-dlp command with a precise cut from 1 s to 3 s and returns the
    /// file it made. Before yt-dlp starts, the command must recode on `encoder` (N5): a
    /// regression fails here, never by encoding on the CPU.
    async fn precise_cut(url: &str, mut spec: DownloadSpec, out: &Path, encoder: &str) -> PathBuf {
        let (bins, ytdlp) = vendor_engines().unwrap();
        spec.mode = MediaMode::Video;
        spec.section_start_s = Some(1.);
        spec.section_end_s = Some(3.);
        spec.force_keyframes_at_cuts = true;
        spec.output_root = out.to_owned();
        spec.output_template = "{titulo}".into();
        let ctx = ExecContext {
            ffmpeg_dir: bins.ffmpeg_dir(),
            deno_exe: bins.deno_exe(),
            proxy_url: None,
            archive_file: None,
            ..test_ctx()
        };
        let caps = crate::bins::FfmpegCapabilities {
            hw_encoders: vec![encoder.to_owned()],
            gpu_checked: true,
            ..Default::default()
        };
        let mut args = build_ytdlp_args(url, &spec, &ctx).unwrap();
        args.splice(0..0, precise_cut_args(&spec, &caps));
        args.insert(0, "--no-cache-dir".into());
        let text: Vec<String> = args
            .iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        let at = text.iter().position(|a| a == "--downloader-args");
        let cut = at
            .and_then(|i| text.get(i + 1))
            .cloned()
            .unwrap_or_default();
        assert!(
            cut.contains(&format!("-c:v {encoder} "))
                && text.contains(&"--force-keyframes-at-cuts".to_string()),
            "the cut must recode on {encoder} before yt-dlp runs: {text:?}"
        );
        assert!(!text.iter().any(|a| a.contains("libx264")), "{text:?}");
        let run = tokio::process::Command::new(&ytdlp)
            .args(&args)
            .output()
            .await
            .unwrap();
        let log = String::from_utf8_lossy(&run.stdout).into_owned()
            + &String::from_utf8_lossy(&run.stderr);
        assert!(run.status.success(), "{log}");
        crate::paths::walk_files(out)
            .into_iter()
            .find(|p| p.extension().is_some_and(|e| e == "mp4" || e == "mkv"))
            .unwrap_or_else(|| panic!("no video in {out:?}: {log}"))
    }

    /// Codec, encoder tag and length of `file`'s first stream.
    fn video_facts(file: &Path) -> (String, String, f64) {
        let (bins, _) = vendor_engines().unwrap();
        let probe = std::process::Command::new(bins.ffprobe_exe())
            .args(["-v", "error", "-select_streams", "v:0"])
            .args(["-show_entries", "stream=codec_name:stream_tags=encoder"])
            .args(["-show_entries", "format=duration", "-of", "json"])
            .arg(file)
            .output()
            .unwrap();
        let info: serde_json::Value = serde_json::from_slice(&probe.stdout).unwrap();
        let tags = &info["streams"][0]["tags"];
        let encoder = tags["encoder"].as_str().or(tags["ENCODER"].as_str());
        (
            info["streams"][0]["codec_name"]
                .as_str()
                .unwrap_or_default()
                .to_owned(),
            encoder.unwrap_or_default().to_owned(),
            info["format"]["duration"]
                .as_str()
                .and_then(|d| d.parse().ok())
                .unwrap_or_default(),
        )
    }

    /// A site that offers one WebM only: the precise cut of the Compatible profile still makes
    /// an H.264 MP4 cut to the frame, on the GPU. It needs the real engines and NVENC; the test
    /// skips without them and never encodes video on the CPU.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_lone_webm_is_cut_precisely_into_the_profiles_mp4_on_the_gpu() {
        let Some((bins, _)) = vendor_engines() else {
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        if !gpu_source(&bins, dir.path(), "webm") {
            eprintln!("sem AV1 na GPU: o teste pula");
            return;
        }
        let port = local_site(dir.path().to_owned()).await;
        let spec = DownloadSpec {
            video_profile: VideoProfile::Compatible,
            ..Default::default()
        };
        let url = format!("http://127.0.0.1:{port}/clip.webm");
        let made = precise_cut(&url, spec, &dir.path().join("out"), "h264_nvenc").await;
        assert_eq!(made.extension().unwrap(), "mp4");
        let (codec, encoder, seconds) = video_facts(&made);
        assert_eq!(codec, "h264");
        assert!(encoder.contains("h264_nvenc"), "{encoder}");
        assert!((seconds - 2.).abs() < 0.1, "cut to the frame: {seconds}");
    }

    /// DASH: a video-only and an audio-only stream, joined by yt-dlp's FFmpeg in the cut. The
    /// Max quality profile makes an H.264 MKV cut to the frame, on the GPU (N4).
    #[tokio::test(flavor = "multi_thread")]
    async fn separate_video_and_sound_are_cut_precisely_into_the_profiles_mkv_on_the_gpu() {
        let Some((bins, _)) = vendor_engines() else {
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        if !gpu_source(&bins, dir.path(), "dash") {
            eprintln!("sem AV1 na GPU: o teste pula");
            return;
        }
        let port = local_site(dir.path().to_owned()).await;
        let spec = DownloadSpec {
            video_profile: VideoProfile::MaxQuality,
            ..Default::default()
        };
        let url = format!("http://127.0.0.1:{port}/manifest.mpd");
        let made = precise_cut(&url, spec, &dir.path().join("out"), "h264_nvenc").await;
        assert_eq!(made.extension().unwrap(), "mkv");
        let (codec, encoder, seconds) = video_facts(&made);
        assert_eq!(codec, "h264");
        assert!(encoder.contains("h264_nvenc"), "{encoder}");
        assert!((seconds - 2.).abs() < 0.1, "cut to the frame: {seconds}");
        // Both streams made it: the sound was joined to the picture.
        let streams = std::process::Command::new(bins.ffprobe_exe())
            .args([
                "-v",
                "error",
                "-show_entries",
                "stream=codec_type",
                "-of",
                "csv=p=0",
            ])
            .arg(&made)
            .output()
            .unwrap();
        let kinds = String::from_utf8_lossy(&streams.stdout).into_owned();
        assert!(
            kinds.contains("video") && kinds.contains("audio"),
            "{kinds}"
        );
    }

    #[test]
    fn a_site_that_cannot_seek_says_so_instead_of_unknown() {
        let gpu = crate::studio::EncoderChoice {
            encoder: "h264_nvenc",
            hardware: true,
            cpu_reason: None,
        };
        let cpu = crate::studio::EncoderChoice {
            encoder: "libx264",
            hardware: false,
            cpu_reason: Some(crate::studio::CpuReason::NoHardware),
        };
        // A server without byte ranges (yt-dlp 2026.12.12, MP4 and WebM): AVERROR_INVALIDDATA,
        // -1094995529, is the exit code 3199971767 on Windows.
        let mp4 = "[in#0/mov,mp4,m4a,3gp,3g2,mj2 @ 0] Error during demuxing: I/O error\n[vf#0:0 @ 0] Task finished with error code: -1094995529 (Invalid data found when processing input)\nERROR: ffmpeg exited with code 3199971767";
        let webm = "[in#0/matroska,webm @ 0] Seek to desired resync point failed. Seeking to earliest point available instead.\n[in#0/matroska,webm @ 0] Read error at pos. 859531 (0xd1d8b)\nERROR: Postprocessing: Error opening output files: Invalid argument";
        for (log, choice) in [(mp4, gpu), (mp4, cpu), (webm, gpu)] {
            let f = precise_cut_failure(log, Some(choice)).unwrap();
            assert_eq!(f.error.code, "format_unavailable", "{log}");
            assert!(matches!(
                f.error.action,
                crate::errors::ErrorAction::ChangeFormat
            ));
            assert!(f.error.hint_pt.is_some());
            assert!(!f.error.transient);
        }
        // A dropped connection is the network's, read as usual; no precise cut, nothing here.
        let reset = "[https @ 0] Connection reset by peer\nError during demuxing: I/O error";
        assert!(precise_cut_failure(reset, Some(gpu)).is_none());
        assert!(precise_cut_failure(mp4, None).is_none());
    }

    #[test]
    fn a_clip_of_sound_from_a_site_that_cannot_seek_says_so_too() {
        let caps = crate::bins::FfmpegCapabilities::default();
        let log = "[in#0/mov,mp4,m4a,3gp,3g2,mj2 @ 0] Error during demuxing: I/O error\nERROR: ffmpeg exited with code 3199971767";
        let mut spec = DownloadSpec {
            mode: MediaMode::Audio,
            section_start_s: Some(10.),
            section_end_s: Some(20.),
            force_keyframes_at_cuts: true,
            ..Default::default()
        };
        // Sound has no video encoder, and the site is still the one that cannot seek.
        let code = download_failure(log, &spec, &caps).map(|f| f.error.code);
        assert_eq!(code.as_deref(), Some("format_unavailable"));
        // A cut by keyframe reads the same way.
        spec.force_keyframes_at_cuts = false;
        let code = download_failure(log, &spec, &caps).map(|f| f.error.code);
        assert_eq!(code.as_deref(), Some("format_unavailable"));
        // Without a clip (a whole file, a live stream), an I/O error is no cut's fault.
        spec.section_start_s = None;
        spec.section_end_s = None;
        assert!(download_failure(log, &spec, &caps).is_none());
        // The GPU case still holds through the same door.
        let video = DownloadSpec {
            mode: MediaMode::Video,
            section_start_s: Some(10.),
            section_end_s: Some(20.),
            force_keyframes_at_cuts: true,
            ..Default::default()
        };
        let nv = crate::bins::FfmpegCapabilities {
            hw_encoders: vec!["h264_nvenc".into()],
            gpu_checked: true,
            ..Default::default()
        };
        let nvenc = "[h264_nvenc @ 0] OpenEncodeSessionEx failed: out of memory (10)";
        let code = download_failure(nvenc, &video, &nv).map(|f| f.error.code);
        assert_eq!(code.as_deref(), Some("gpu_encoder_failed"));
    }

    #[test]
    fn a_gpu_failure_in_yt_dlps_cut_is_the_gpus_and_nothing_else_is() {
        let gpu = crate::studio::EncoderChoice {
            encoder: "h264_nvenc",
            hardware: true,
            cpu_reason: None,
        };
        let nvenc = "[h264_nvenc @ 0] OpenEncodeSessionEx failed: out of memory (10)\nERROR: ffmpeg exited with code 1";
        let code = precise_cut_failure(nvenc, Some(gpu)).map(|f| f.error.code);
        assert_eq!(code.as_deref(), Some("gpu_encoder_failed"));
        // A network or site error, the CPU, or no precise cut: the usual reading of yt-dlp.
        let http = "[https @ 0] HTTP error 403 Forbidden\nERROR: ffmpeg exited with code 1";
        assert!(precise_cut_failure(http, Some(gpu)).is_none());
        let cpu = crate::studio::EncoderChoice {
            hardware: false,
            encoder: "libx264",
            ..gpu
        };
        assert!(precise_cut_failure(nvenc, Some(cpu)).is_none());
        assert!(precise_cut_failure(nvenc, None).is_none());
    }

    #[test]
    fn redact_auth() {
        let args = [
            "--cookies",
            "private.txt",
            "--add-header=Authorization:token",
            "https://site.test/path?v=abc&key=secret",
        ]
        .map(OsString::from);
        let cmd = format_equivalent_command(Path::new("yt-dlp"), &args, true);
        assert!(
            cmd.contains("v=abc")
                && !cmd.contains("secret")
                && !cmd.contains("private.txt")
                && !cmd.contains("token")
        )
    }
    fn test_ctx() -> ExecContext {
        ExecContext {
            ffmpeg_dir: PathBuf::from(r"C:\App\bin\ffmpeg"),
            deno_exe: PathBuf::from(r"C:\App\bin\deno\deno.exe"),
            proxy_url: Some("http://u:p@127.0.0.1:54321".to_string()),
            fallback_limit_bps: None,
            cookies: CookieSource::None,
            archive_file: Some(PathBuf::from(r"C:\Music\Boladão\.archive.txt")),
            apply_anti_429_sleep: false,
            impersonate_target: None,
            playlist_index_override: None,
            staging_dir: None,
            partial_dir: None,
        }
    }

    #[test]
    fn keep_both_downloads_into_the_job_folder_and_keeps_partial_files_in_the_root() {
        let root = if cfg!(windows) {
            PathBuf::from(r"D:\Musica")
        } else {
            PathBuf::from("/media/Musica")
        };
        let mut ctx = test_ctx();
        ctx.staging_dir = Some(root.join(".boladao-tmp").join("1a2b3c4d"));
        let spec = DownloadSpec {
            output_root: root.clone(),
            ..Default::default()
        };
        let args: Vec<String> = build_ytdlp_args("https://www.youtube.com/watch?v=x", &spec, &ctx)
            .unwrap()
            .into_iter()
            .map(|s| s.to_string_lossy().into_owned())
            .collect();

        // An existing file in the destination is out of yt-dlp's sight, so it never skips the download.
        let home = format!(
            "home:{}",
            root.join(".boladao-tmp").join("1a2b3c4d").display()
        );
        assert!(args.contains(&home), "{args:?}");
        // Partial files stay where earlier versions left them, so paused downloads still resume.
        let temp = format!("temp:{}", root.join(".boladao-tmp").display());
        assert!(args.contains(&temp), "{args:?}");
    }

    // The snapshots hold the exact Windows argument lists (backslashes, MAX_PATH trimming).
    #[cfg(windows)]
    #[test]
    fn snapshots_all_builtin_presets() {
        let music = PathBuf::from(r"C:\Users\leo\Music\Boladão");
        let video = PathBuf::from(r"C:\Users\leo\Videos\Boladão");
        let presets = builtin_presets(&music, &video);
        let ctx = test_ctx();

        let rendered: Vec<(String, Vec<String>)> = presets
            .into_iter()
            .map(|p| {
                let args =
                    build_ytdlp_args("https://www.youtube.com/watch?v=dQw4w9WgXcQ", &p.spec, &ctx)
                        .unwrap()
                        .into_iter()
                        .map(|s| s.to_string_lossy().into_owned())
                        .collect();
                (p.id, args)
            })
            .collect();

        insta::assert_yaml_snapshot!("builtin_presets_args", rendered);
    }

    #[cfg(windows)]
    #[test]
    fn snapshots_rich_extras_combination() {
        let mut ctx = test_ctx();
        ctx.cookies = CookieSource::File(PathBuf::from(r"C:\App\cookies\youtube.txt"));
        ctx.apply_anti_429_sleep = true;

        let spec = DownloadSpec {
            mode: MediaMode::Video,
            video_profile: VideoProfile::MaxQuality,
            max_height: Some(2160),
            audio_language: Some("pt".to_string()),
            subtitle_mode: SubtitleMode::Embed,
            subtitle_langs: vec!["pt.*".to_string(), "en".to_string()],
            include_auto_subs: true,
            sponsorblock_action: SponsorBlockAction::Remove,
            sponsorblock_categories: vec!["sponsor".to_string(), "selfpromo".to_string()],
            section_start_s: Some(12.5),
            section_end_s: Some(95.0),
            force_keyframes_at_cuts: true,
            split_chapters: true,
            live_mode: LiveDownloadMode::FromStart,
            output_root: PathBuf::from(r"D:\Videos"),
            output_template: "{plataforma}\\{canal}\\{titulo}".to_string(),
            playlist_numbering: true,
            use_download_archive: true,
            ..Default::default()
        };

        let args: Vec<String> =
            build_ytdlp_args("https://www.youtube.com/watch?v=test4K", &spec, &ctx)
                .unwrap()
                .into_iter()
                .map(|s| s.to_string_lossy().into_owned())
                .collect();

        insta::assert_yaml_snapshot!("rich_video_extras_args", args);
    }

    #[test]
    fn templates_accept_any_language_and_fill_the_media_type() {
        let ctx = test_ctx();
        let output_of = |template: &str, mode: MediaMode| -> String {
            let spec = DownloadSpec {
                mode,
                output_root: PathBuf::from(r"D:\Media"),
                output_template: template.to_string(),
                ..Default::default()
            };
            let args: Vec<String> =
                build_ytdlp_args("https://www.youtube.com/watch?v=x", &spec, &ctx)
                    .unwrap()
                    .into_iter()
                    .map(|s| s.to_string_lossy().into_owned())
                    .collect();
            let i = args.iter().position(|a| a == "--output").unwrap();
            args[i + 1].clone()
        };

        let original = output_of("{tipo}\\{artista}\\{faixa}", MediaMode::Audio);
        assert_eq!(
            output_of("{type}\\{artist}\\{track}", MediaMode::Audio),
            original
        );
        assert_eq!(
            output_of("{tipo}\\{artista}\\{pista}", MediaMode::Audio),
            original
        );
        // `{tipo}` is the media folder itself, not a yt-dlp field that never exists.
        let sep = std::path::MAIN_SEPARATOR;
        assert!(original.starts_with(&format!("Música{sep}")), "{original}");
        assert!(
            output_of("{tipo}\\{titulo}", MediaMode::Video).starts_with(&format!("Vídeos{sep}"))
        );
    }

    #[cfg(unix)]
    #[test]
    fn unix_paths_use_slashes_and_names_fit_in_255_bytes() {
        let spec = DownloadSpec {
            output_root: PathBuf::from("/home/ana/Música/Boladão"),
            output_template: "{artista}\\{album}\\{faixa}".to_string(),
            ..Default::default()
        };
        let args: Vec<String> =
            build_ytdlp_args("https://www.youtube.com/watch?v=x", &spec, &test_ctx())
                .unwrap()
                .into_iter()
                .map(|s| s.to_string_lossy().into_owned())
                .collect();
        let after = |flag: &str| args[args.iter().position(|a| a == flag).unwrap() + 1].clone();
        assert_eq!(
            after("--output"),
            "%(artist,creator,uploader,channel|Artista).180B/%(album,playlist_title|Singles).180B/%(track,title|Faixa).180B.%(ext)s"
        );
        assert!(
            args.contains(&"home:/home/ana/Música/Boladão".to_string()),
            "{args:?}"
        );
        assert!(
            args.contains(&"temp:/home/ana/Música/Boladão/.boladao-tmp".to_string()),
            "{args:?}"
        );
        assert_eq!(after("--trim-filenames"), "80");
    }

    fn refused(arg: &str) -> bool {
        validate_extra_args(&[arg.to_string()]).is_err()
    }

    #[test]
    fn blocks_flags_that_run_programs_read_accounts_or_break_the_parser() {
        for bad in [
            "--alias",
            "--cookies",
            "--cookies=private.txt",
            "--cookies-from-browser",
            "--cookies-from-browser=chrome",
            "-U",
            "--update",
            "--update-to=nightly",
            "--print",
            "--print=after_move:x",
            "-O",
            "-Ofilename",
            "--exec-before-download",
            "--config-location",
            "--config-location=evil.conf",
            "--progress-template",
            "--newline",
            "--rm-cache-dir",
            "--downloader=aria2c",
            "--external-downloader-args",
            "--",
            "-n",
        ] {
            assert!(refused(bad), "should refuse {bad}");
        }
    }

    #[test]
    fn blocks_flags_that_skip_the_download_or_write_where_boladao_does_not_look() {
        for bad in [
            "--ppa",
            "--postprocessor-args=ffmpeg:-y",
            "--download-archive",
            "--cache-dir",
            "--geo-verification-proxy",
            "--enable-file-urls",
            "--use-postprocessor",
            "--encoding",
            "--color=always",
            "--compat-options",
            "-s",
            "--simulate",
            "--skip-download",
            "-j",
            "-J",
            "--dump-json",
            "--dump-single-json",
            "--dump-pages",
            "--print-json",
            "-F",
            "--list-formats",
            "-g",
            "--get-url",
            "--write-pages",
        ] {
            assert!(refused(bad), "should refuse {bad}");
        }
        // Quiet keeps the progress and file lines; Boladão passes `--progress` itself.
        for ok in ["-q", "--quiet", "--progress", "-S", "res:720"] {
            assert!(!refused(ok), "should keep {ok}");
        }
    }

    #[test]
    fn blocks_traffic_dumps_and_remote_code_and_never_loads_plugins() {
        // Headers with cookies would land in the log; remote components are code from the web.
        for bad in [
            "--print-traffic",
            "--remote-components",
            "--remote-components=ejs:github",
        ] {
            assert!(refused(bad), "should refuse {bad}");
        }
        let args: Vec<String> = build_ytdlp_args(
            "https://www.youtube.com/watch?v=x",
            &DownloadSpec::default(),
            &test_ctx(),
        )
        .unwrap()
        .into_iter()
        .map(|s| s.to_string_lossy().into_owned())
        .collect();
        assert!(args.iter().any(|a| a == "--no-plugin-dirs"), "{args:?}");
    }

    #[test]
    fn blocks_the_hidden_short_form_of_get_title() {
        // `-e` is `--get-title` without help text: the job would end with no file.
        for bad in ["-e", "-xe"] {
            assert!(refused(bad), "should refuse {bad}");
        }
    }

    #[test]
    fn blocks_abbreviations_and_bundled_short_flags() {
        // yt-dlp's optparse accepts any unambiguous prefix of a long option.
        for bad in [
            "--exe",
            "--exec-b",
            "--config-loc",
            "--cookies-f",
            "--ali=x",
        ] {
            assert!(refused(bad), "should refuse {bad}");
        }
        // Short flags bundle: `-xo PATH` is `-x -o PATH`.
        for bad in ["-xo", "-xoC:\\evil.exe", "-kU", "-iO"] {
            assert!(refused(bad), "should refuse {bad}");
        }
    }

    #[test]
    fn keeps_ordinary_options_and_case_sensitive_short_flags() {
        for ok in [
            "--embed-thumbnail",
            "--no-exec",
            "--no-cookies",
            "--add-header=User-Agent: Foo Bar",
            "--limit-rate",
            "-x",
            "-k",
            "-p",
            "-u",
            "-fbestaudio",
            "-I1:3",
            "C:\\Music\\a.txt",
        ] {
            assert!(!refused(ok), "should keep {ok}");
        }
    }

    #[test]
    fn splits_extra_arguments_like_a_shell_without_eating_windows_paths() {
        assert_eq!(
            split_extra_args(r#"--add-header "User-Agent: Foo Bar"  --sub-langs 'pt.*,en'"#)
                .unwrap(),
            [
                "--add-header",
                "User-Agent: Foo Bar",
                "--sub-langs",
                "pt.*,en"
            ]
        );
        assert_eq!(
            split_extra_args(r#"--load-x C:\Users\a\b.txt --title="Say \"hi\"""#).unwrap(),
            ["--load-x", r"C:\Users\a\b.txt", r#"--title=Say "hi""#]
        );
        assert_eq!(split_extra_args("  \n\t ").unwrap(), Vec::<String>::new());
        assert_eq!(split_extra_args(r#""""#).unwrap(), [""]);
        assert!(split_extra_args(r#"--add-header "open"#).is_err());
        assert!(split_extra_args("--x 'open").is_err());
    }

    #[test]
    fn parse_command_splits_and_validates() {
        assert_eq!(
            parse_extra_args(r#"--embed-thumbnail --add-header "A: B""#.into()).unwrap(),
            ["--embed-thumbnail", "--add-header", "A: B"]
        );
        assert!(parse_extra_args("--embed-thumbnail --exec calc".into()).is_err());
    }

    #[test]
    fn equivalent_command_hides_short_credentials() {
        let args = ["-u", "ana", "-p", "segredo", "-2", "123456"].map(OsString::from);
        let cmd = format_equivalent_command(Path::new("yt-dlp"), &args, true);
        assert!(
            !cmd.contains("ana") && !cmd.contains("segredo") && !cmd.contains("123456"),
            "{cmd}"
        );
    }

    #[test]
    fn equivalent_command_hides_every_form_of_a_secret() {
        for args in [
            vec!["-pSENHA"],
            vec!["-uNOME"],
            vec!["-xpSENHA"],
            vec!["-kuNOME"],
            vec!["-p", "SENHA"],
            vec!["-xp", "SENHA"],
            vec!["-2", "SENHA"],
            vec!["--pass", "SENHA"],
            vec!["--passw=SENHA"],
            vec!["--video-pass", "SENHA"],
            vec!["--ap-pass", "SENHA"],
            vec!["--ap-user=NOME"],
            vec!["--password=SENHA"],
            vec!["--twofactor", "SENHA"],
        ] {
            let os: Vec<OsString> = args.iter().map(OsString::from).collect();
            let cmd = format_equivalent_command(Path::new("yt-dlp"), &os, true);
            assert!(
                !cmd.contains("SENHA") && !cmd.contains("NOME"),
                "{args:?} -> {cmd}"
            );
        }
        // A value of another option, even with a `p` in it, stays readable.
        let os = ["-fbestaudio", "-x", "--embed-thumbnail"].map(OsString::from);
        let cmd = format_equivalent_command(Path::new("yt-dlp"), &os, true);
        assert!(
            cmd.contains("-fbestaudio") && cmd.contains("--embed-thumbnail"),
            "{cmd}"
        );
    }

    #[test]
    fn blocks_dangerous_extra_flags() {
        for bad in [
            "--exec calc.exe",
            "--exec=calc.exe",
            "-o C:\\evil.exe",
            "--proxy=http://evil",
            "--netrc-cmd",
            "--load-info-json",
        ] {
            let first_tok = bad.split_whitespace().next().unwrap().to_string();
            assert!(
                validate_extra_args(&[first_tok]).is_err(),
                "Should reject {bad}"
            );
        }
    }
}
