export const audioFormats: [string, string][] = [
  ["mp3", "MP3 V0"],
  ["320", "MP3 320 kbps"],
  ["m4a", "M4A"],
  ["original", "Original"],
  ["opus", "Opus"],
  ["flac", "FLAC"],
  ["alac", "ALAC"],
  ["wav", "WAV"],
  ["aiff", "AIFF"],
];
export const videoFormats: [string, string][] = [
  ["mp4", "MP4 · H.264"],
  ["mkv", "MKV"],
  ["custom_mp4", "MP4 · Custom"],
  ["custom_mkv", "MKV · Custom"],
  ["webm", "WebM"],
  ["mov", "MOV"],
];
export const formats = [...videoFormats, ...audioFormats];
/** The main format plus up to three more per request. */
export const MAX_FORMATS = 4;
/** A format's label in the app language ("MP4 · Personalizado"); an unknown id is shown in capitals. */
export function formatName(id: string, lang: string) {
  const label = formats.find(([v]) => v === id)?.[1] ?? id.toUpperCase();
  return lang === "en" ? label : label.replace("Custom", "Personalizado");
}
/** "Nenhum arquivo", "1 arquivo", "2 arquivos". */
export function fileCount(n: number, lang: string) {
  const [none, one, many] =
    lang === "en" ? ["No files", "file", "files"] : lang === "es" ? ["Ningún archivo", "archivo", "archivos"] : ["Nenhum arquivo", "arquivo", "arquivos"];
  return n === 0 ? none : n + " " + (n === 1 ? one : many);
}
export type Options = {
  destination?: "phone" | "both" | "computer";
  at?: number;
  now?: boolean;
  name?: string;
  names?: Record<number, string>;
  artwork?: string;
  tags?: Record<string, string>;
  bits?: string;
  hz?: number;
  language?: string;
  metadata?: boolean;
  square?: boolean;
  parse?: boolean;
  clean?: boolean;
  subtitles?: string;
  subtitle?: string;
  automatic?: boolean;
  chapters?: boolean;
  split?: boolean;
  sponsor?: string;
  categories?: string[];
  precise?: boolean;
  cuts?: [number, number][];
  cut_names?: string[];
  join?: boolean;
  number?: boolean;
  loudness?: number;
  trim?: boolean;
  speed?: number;
  pitch?: number;
  channels?: number;
  fade_in?: number;
  fade_out?: number;
  limit?: number;
  scale?: number;
  fps?: number;
  burn?: boolean;
  codec?: "h264" | "hevc" | "av1";
  quality?: "high" | "medium" | "small";
  gpu?: boolean;
  mute?: boolean;
  gif?: boolean;
  frame?: number;
  speech?: boolean;
  live?: string;
  /** Join a whole collection into one file (no selection and no cuts). */
  concat?: boolean;
};
/**
 * A desktop preset from the probe (`id`, with `unavailable` holding the reason it
 * can't run here) or one saved on this page for the session (no `id`).
 */
export type Preset = {
  id?: string;
  name: string;
  options: Options;
  format: string;
  height?: number | null;
  unavailable?: string | null;
  extras?: boolean;
};
export function links(value: string) {
  const rows = value.trim().split(/\s+/).filter(Boolean);
  const unique = Array.from(new Set(rows));
  return {
    unique,
    duplicates: rows.length - unique.length,
    invalid: rows.findIndex((row) => {
      try {
        const url = new URL(row);
        return !/^https?:$/.test(url.protocol) || !!url.username || !!url.password;
      } catch {
        return true;
      }
    }),
  };
}
/**
 * What the link field holds after a paste: the links of a shared text ("Look: https://… nice"),
 * one per line or not, apart from the ones already there (the iPhone's URL keyboard has no
 * space key). `undefined` when there is no link in it: the browser pastes as usual.
 */
export function pasteLinks(raw: string, before = "", after = ""): string | undefined {
  const found = raw.match(/https?:\/\/\S+/gi);
  if (!found) return undefined;
  const prose = raw.trim().split(/\s+/).length > found.length;
  const links = prose ? found.map((v) => v.replace(/[.,;:!?)\]}"'”’»…]+$/, "")) : found;
  return [before.replace(/https?:?\/*$/i, ""), ...links, after].map((v) => v.trim()).filter(Boolean).join(" ");
}
// getRandomValues works on a paired LAN page served via HTTP.
export function requestId() {
  const bytes = crypto.getRandomValues(new Uint8Array(16));
  bytes[6] = (bytes[6] & 15) | 64;
  bytes[8] = (bytes[8] & 63) | 128;
  return Array.from(
    bytes,
    (b, i) => ([4, 6, 8, 10].includes(i) ? "-" : "") + b.toString(16).padStart(2, "0"),
  ).join("");
}
export function move<T>(items: T[], i: number, step: number) {
  const next = [...items];
  const k = i + step;
  if (i < 0 || i >= items.length || k < 0 || k >= items.length) return items;
  [next[i], next[k]] = [next[k], next[i]];
  return next;
}
export function receiptKey(previous: { body: string; id: string } | undefined, body: string) {
  return previous?.body === body ? previous : { body, id: requestId() };
}

export function effectiveOptions(options: Options, format: string, additional: string[]): Options {
  const outputs = [format, ...additional];
  const hasVideo = outputs.some((f) => videoFormats.some(([id]) => id === f));
  const hasAudio = outputs.some((f) => audioFormats.some(([id]) => id === f));
  const result = { ...options };
  if (!supportsArt(format)) delete result.artwork;
  if (!hasVideo) {
    delete result.limit;
    delete result.scale;
    delete result.fps;
    delete result.burn;
    delete result.gif;
    delete result.mute;
    delete result.frame;
    delete result.codec;
  }
  if (result.limit) delete result.codec;
  if (!result.codec) {
    delete result.quality;
    delete result.gpu;
  }
  if (result.burn) result.subtitles = "sidecar_srt";
  if (!hasAudio) {
    delete result.trim;
    delete result.square;
    delete result.parse;
    delete result.clean;
  }
  if (!outputs.some((f) => f === "wav" || f === "aiff")) {
    delete result.bits;
    delete result.hz;
  }
  if (!result.cuts?.length) {
    delete result.join;
    delete result.precise;
  }
  if (!result.cuts?.length || result.join) delete result.cut_names;
  // One file from the whole list: no selection, cuts, batch names or numbering.
  if (result.concat) {
    for (const key of ["cuts", "cut_names", "join", "precise", "names", "number"] as const) delete result[key];
  } else delete result.concat;
  return result;
}

export function supportsArt(format: string) {
  return ["mp3", "320", "alac", "m4a", "flac", "mp4", "custom_mp4"].includes(format);
}

/** The link when the whole message is one public http(s) link, else "". */
export function sharedLink(text: string) {
  const value = text.trim();
  try {
    const url = new URL(value);
    return /^https?:$/.test(url.protocol) && !url.username && !url.password && !/\s/.test(value) ? url.href : "";
  } catch {
    return "";
  }
}
/** Non-negative decimal typed with a comma or a point; NaN when it is not one. */
export function parseDecimal(text: string) {
  const value = text.trim();
  return /^(\d+([.,]\d+)?|[.,]\d+)$/.test(value) ? Number(value.replace(",", ".")) : Number.NaN;
}
/** Comma in Portuguese and Spanish, point in English, without trailing zeros. */
export function decimal(n: number, lang: string, digits = 2) {
  if (!Number.isFinite(n)) return "";
  const text = String(Number(n.toFixed(digits)));
  return lang === "en" ? text : text.replace(".", ",");
}

/** What the Workshop makes from a local file (mirror of `studio::phone_formats`). */
export const PHONE_FORMATS = ["mp4", "mkv", "webm", "mp3", "m4a", "opus", "flac", "alac", "wav", "aiff", "gif", "png", "srt"];
const VISUAL = ["mp4", "mkv", "webm", "gif", "png"];
/** Formats offered for a file: the server's list when it sends one, and no picture formats from audio. */
export function outputs(view: { formats?: string[] }, file?: { type: string; name: string }) {
  const list = view.formats?.length ? view.formats : PHONE_FORMATS;
  const audio = !!file && (file.type.startsWith("audio/") || /\.(mp3|flac|opus|m4a|ogg|wav|aac|aiff?)$/i.test(file.name));
  return audio ? list.filter((f) => !VISUAL.includes(f)) : list;
}

/** One GIF length rule for links, uploads and the Workshop (mirror of `output::GIF_MAX_SECONDS`). */
export const GIF_MAX_SECONDS = 60;
