import {
  siYoutube,
  siYoutubemusic,
  siInstagram,
  siTiktok,
  siX,
  siReddit,
  siTwitch,
  siVimeo,
  siSoundcloud,
  siBandcamp,
  siFacebook,
  siKick,
  siDailymotion,
  siBilibili,
  siSpotify,
  siNetflix,
  siApplemusic,
} from "simple-icons";
import { SourceKind, SpeedUnit } from "./ipc";
import { formatDecimal, getT } from "../i18n";

const BRAND_PATHS: Record<string, string> = {
  youtube: siYoutube.path,
  youtubemusic: siYoutubemusic.path,
  instagram: siInstagram.path,
  tiktok: siTiktok.path,
  x: siX.path,
  reddit: siReddit.path,
  twitch: siTwitch.path,
  vimeo: siVimeo.path,
  soundcloud: siSoundcloud.path,
  bandcamp: siBandcamp.path,
  facebook: siFacebook.path,
  kick: siKick.path,
  dailymotion: siDailymotion.path,
  bilibili: siBilibili.path,
  spotify: siSpotify.path,
  netflix: siNetflix.path,
  applemusic: siApplemusic.path,
};

export function getBrandSvgPath(slug: string): string | null {
  return BRAND_PATHS[slug] ?? null;
}

export function formatKind(kind: SourceKind): string {
  return getT().kinds[kind];
}

// Sizes and speeds use base 1000: the "25 MB" of a limit matches the finished file.
// A no-break space keeps the number and its unit together.
const NBSP = "\u00a0";

export function formatBytes(bytes: number | null | undefined): string {
  if (bytes == null || !Number.isFinite(bytes) || bytes <= 0) return "—";
  if (bytes >= 1e9) return `${formatDecimal(bytes / 1e9, 2)}${NBSP}GB`;
  if (bytes >= 1e6) {
    const val = bytes / 1e6;
    return `${formatDecimal(val, val >= 100 ? 0 : 1)}${NBSP}MB`;
  }
  return `${Math.max(1, Math.round(bytes / 1e3))}${NBSP}KB`;
}

export function formatSpeedPrimary(bps: number, unit: SpeedUnit = "bytes_per_sec"): string {
  if (!bps || bps < 500) {
    return `${formatDecimal(0, 1)}${NBSP}${unit === "bits_per_sec" ? "Mbps" : "MB/s"}`;
  }
  if (unit === "bits_per_sec") {
    const mbps = (bps * 8) / 1e6;
    if (mbps < 1) return `${Math.round((bps * 8) / 1000)}${NBSP}Kbps`;
    return `${formatDecimal(mbps, 1)}${NBSP}Mbps`;
  }
  const mbs = bps / 1e6;
  if (mbs < 0.95) return `${Math.round(bps / 1000)}${NBSP}KB/s`;
  return `${formatDecimal(mbs, 1)}${NBSP}MB/s`;
}

/** Formats bandwidth in BOTH ISP units (Mbps) and OS units (MB/s), e.g. "5,0 MB/s · 42 Mbps". */
export function formatDualBandwidth(bps: number, primary: SpeedUnit = "bytes_per_sec"): string {
  const bytesPart = formatSpeedPrimary(bps, "bytes_per_sec");
  const bitsPart = formatSpeedPrimary(bps, "bits_per_sec");
  return primary === "bytes_per_sec" ? `${bytesPart} · ${bitsPart}` : `${bitsPart} · ${bytesPart}`;
}

export function formatDuration(seconds: number | null | undefined): string {
  if (seconds == null || !Number.isFinite(seconds) || seconds <= 0) return "—";
  const total = Math.round(seconds);
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = total % 60;
  if (h > 0) {
    return `${h}:${String(m).padStart(2, "0")}:${String(s).padStart(2, "0")}`;
  }
  return `${m}:${String(s).padStart(2, "0")}`;
}

export function formatEta(seconds: number | null | undefined): string {
  if (seconds == null || !Number.isFinite(seconds) || seconds < 0) return "—";
  if (seconds === 0) return "0 s";
  if (seconds < 60) return `${Math.round(seconds)} s`;
  const m = Math.floor(seconds / 60);
  const s = Math.round(seconds % 60);
  if (m < 60) return `${m}m ${String(s).padStart(2, "0")}s`;
  const h = Math.floor(m / 60);
  const rm = m % 60;
  return `${h}h ${String(rm).padStart(2, "0")}m`;
}

// Logarithmic bandwidth slider conversion: [0..100] <-> [256 KB/s .. 100 MB/s]
const MIN_LIMIT_BPS = 256 * 1024;
const MAX_LIMIT_BPS = 100 * 1024 * 1024;

export function bpsToLogSlider(bps: number): number {
  const clamped = Math.max(MIN_LIMIT_BPS, Math.min(MAX_LIMIT_BPS, bps));
  const ratio = Math.log(clamped / MIN_LIMIT_BPS) / Math.log(MAX_LIMIT_BPS / MIN_LIMIT_BPS);
  return Math.round(ratio * 1000) / 10;
}

export function logSliderToBps(sliderVal: number): number {
  const t = Math.max(0, Math.min(100, sliderVal)) / 100;
  return Math.round(MIN_LIMIT_BPS * Math.pow(MAX_LIMIT_BPS / MIN_LIMIT_BPS, t));
}

/**
 * Extra yt-dlp arguments as text that `parse_extra_args` reads back unchanged: a token with
 * spaces, quotes or backslashes goes between double quotes, with \" and \\ escaped.
 */
export function quoteArgs(args: string[]): string {
  return args
    .map((a) => (a === "" || /[\s"'\\]/.test(a) ? '"' + a.replace(/\\/g, "\\\\").replace(/"/g, '\\"') + '"' : a))
    .join(" ");
}
