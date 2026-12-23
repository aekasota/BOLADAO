import { clockTime } from "../../ui/clock";
import { PLATFORM } from "../../lib/platform";

export interface Asset {
  path: string;
  duration: number;
  width: number;
  height: number;
  audio: string[];
  video: string | null;
  size: number;
  token: string;
  modified: number;
  streams?: unknown;
}
export interface Cut {
  /** Stable identity: survives time edits, reordering and merges. A duplicate gets a new one. */
  id: string;
  asset: Asset;
  start: number;
  end: number;
  label: string;
  tags?: Partial<import("./metadataModel").Tags>;
}
let sequence = 0;
export const cutId = () => "cut-" + (++sequence).toString(36);
/**
 * GTK hands a link dragged from a browser over as if it were a file, percent-decoded, and the page
 * never gets the drop. On Windows the app's own drop target does the same (linkdrop.rs), with the
 * address as the browser wrote it: encoding it again would break it. Null when these are files.
 */
export function droppedLinks(paths: string[], decoded = PLATFORM !== "windows"): string | null {
  const links = paths.filter((p) => /^https?:\/\//i.test(p));
  return links.length ? (decoded ? links.map(encodeURI) : links).join("\n") : null;
}
export const filename = (path: string) =>
  path
    .split(/[\\/]/)
    .pop()!
    .replace(/\.[^.]+$/, "");
export const sizeBytes = (s: string, unit: string) => {
  if (!/^\d+(?:[.,]\d{1,3})?$/.test(s)) return null;
  const value = Math.round(Number(s.replace(",", ".")) * (unit === "GB" ? 1e9 : 1e6));
  return Number.isSafeInteger(value) && value > 0 ? value : null;
};
export const full = (asset: Asset): Cut => ({
  id: cutId(),
  asset,
  start: 0,
  end: asset.duration,
  label: filename(asset.path),
});
export const audioFormats = ["mp3", "m4a", "opus", "flac", "wav", "alac", "aiff"];
/** The backend refuses a batch above this; the editor says so before sending. */
export const MAX_PLANS = 256;
/** One GIF rule for link, phone upload and Workshop: the output lasts at most this long. */
export const GIF_SECONDS = 60;
/** Whether a GIF output, after the speed change, runs past GIF_SECONDS. */
export function gifTooLong(plans: { format: string; speed?: unknown; parts: { start: number; end: number }[] }[]) {
  return plans.some((p) => {
    if (p.format !== "gif") return false;
    const length = p.parts.reduce((n, v) => n + v.end - v.start, 0);
    return length / (Number(p.speed) || 1) > GIF_SECONDS + 0.001;
  });
}
/** Shortest cut the keys I and O can mark. */
export const MIN_CUT = 0.01;

// Only templates expand markers; a name the person typed is kept as written.
const expand = (template: string, n: number, format: string) =>
  template.replaceAll("{n}", String(n).padStart(2, "0")).replaceAll("{format}", format);
export function joinName(group: Cut[]) {
  const names = [...new Set(group.map((p) => filename(p.asset.path)))];
  return (names.slice(0, 2).join(" + ") + (names.length > 2 ? " + …" : "")).slice(0, 120);
}

/** Key for per-output name and folder exceptions: the cut identity and format, never its times. */
export function outputKey(parts: Cut[], join: boolean, formats: string[], i: number) {
  const format = formats[i % formats.length];
  return JSON.stringify([format, join ? "*" : parts[Math.floor(i / formats.length)]?.id]);
}

/** Undo steps kept per editor. A step shares its cuts with its neighbours, so it is cheap. */
export const UNDO_LIMIT = 100;
/**
 * Undo history of an editor. `blank` marks the placeholder shown before the first file arrives:
 * it is never an undo step. `group` joins consecutive edits of one field (typing) into one step.
 */
export type History<T> = { past: T[]; present: T; future: T[]; group?: string; blank?: boolean };
export const history = <T>(present: T, blank = false): History<T> =>
  blank ? { past: [], present, future: [], blank } : { past: [], present, future: [] };
export function commit<T>(h: History<T>, next: T | ((present: T) => T), group?: string): History<T> {
  const value = typeof next === "function" ? (next as (present: T) => T)(h.present) : next;
  if (value === h.present) return h;
  if (h.blank) return history(value);
  if (group && h.group === group && !h.future.length) return { ...h, present: value };
  return { past: [...h.past, h.present].slice(-UNDO_LIMIT), present: value, future: [], group };
}
export function undo<T>(h: History<T>): History<T> {
  if (!h.past.length) return h;
  return { past: h.past.slice(0, -1), present: h.past[h.past.length - 1], future: [h.present, ...h.future] };
}
export function redo<T>(h: History<T>): History<T> {
  if (!h.future.length) return h;
  const [next, ...rest] = h.future;
  return { past: [...h.past, h.present], present: next, future: rest };
}
/**
 * Whether an edit document still says what was opened: same cuts (identity, times, name, tags and
 * file) and same decisions. A renewed file authorization (token) is not an edit.
 */
export function sameEdit<T extends { parts: Cut[] }>(a: T, b: T) {
  if (a === b) return true;
  const cut = (p: Cut) => [p.id, p.start, p.end, p.label, p.tags ?? null, p.asset.path];
  const rest = (d: T) => Object.entries(d).filter(([k]) => k !== "parts");
  return (
    a.parts.length === b.parts.length &&
    JSON.stringify(a.parts.map(cut)) === JSON.stringify(b.parts.map(cut)) &&
    JSON.stringify(rest(a)) === JSON.stringify(rest(b))
  );
}
/** Applies a change to every kept state, so undo never brings back something that no longer exists. */
export function mapHistory<T>(h: History<T>, fn: (v: T) => T): History<T> {
  return { ...h, past: h.past.map(fn), present: fn(h.present), future: h.future.map(fn) };
}

/** Most cuts the Workshop opens at once (the backend joins at most this many). */
export const MAX_CUTS = 64;
export function appendCuts(parts: Cut[], added: Cut[]) {
  const room = Math.max(0, MAX_CUTS - parts.length);
  return { parts: [...parts, ...added.slice(0, room)], dropped: Math.max(0, added.length - room) };
}
export function insertAfter(parts: Cut[], index: number, cut: Cut) {
  const list = parts.slice();
  list.splice(index + 1, 0, cut);
  return list;
}
/** "praia" → "praia 2"; "praia 2" → the next number no cut uses yet. A year in the name stays. */
export function uniqueLabel(parts: Pick<Cut, "label">[], label: string) {
  const counter = / (\d+)$/.exec(label);
  const base = counter && +counter[1] <= MAX_CUTS && counter.index > 0 ? label.slice(0, counter.index) : label;
  const used = new Set(parts.map((p) => p.label));
  let n = 2;
  while (used.has(base + " " + n)) n++;
  return (base + " " + n).slice(0, 128);
}
/**
 * Points every cut of `asset.path` to a fresh inspection of the file (it changed on disk). Times stay
 * inside the new duration and keep at least MIN_CUT; a cut of the whole file follows the new length.
 */
export function relink(parts: Cut[], asset: Asset): Cut[] {
  const d = asset.duration;
  return parts.map((p) => {
    if (p.asset.path !== asset.path) return p;
    const whole = p.start === 0 && Math.abs(p.end - p.asset.duration) < 1e-6;
    const end = whole ? d : Math.min(p.end, d);
    const start = Math.max(0, Math.min(p.start, end - MIN_CUT));
    return { ...p, asset, start, end: Math.max(end, start + MIN_CUT) };
  });
}
/** Shortens the cuts that would make a GIF run past GIF_SECONDS at this speed. */
export function gifTrim(parts: Cut[], speed = 1) {
  const most = GIF_SECONDS * (speed || 1);
  return parts.map((p) => (p.end - p.start > most + 1e-9 ? { ...p, end: Math.round((p.start + most) * 1e6) / 1e6 } : p));
}
/** Length of an output after the speed change. */
export function planSeconds(plan: { speed?: unknown; parts: { start: number; end: number }[] }) {
  return plan.parts.reduce((n, p) => n + p.end - p.start, 0) / (Number(plan.speed) || 1);
}
/** A format's own settings start from the shared ones, but never from the joined file's name. */
export function forkRecipe<R extends { opts: Record<string, unknown> }>(shared: R): R {
  return { ...shared, opts: { ...shared.opts, outputName: "" } };
}
/** Why "Add to queue" is off, in the order a person fixes it. */
export function blocker(s: {
  formats: number;
  plans: number;
  invalidCut: number;
  invalidSize: boolean;
  gif: boolean;
  warning: string;
  root: string | undefined | null;
  /** The schedule is set to a time that already passed. */
  past?: boolean;
}): { code: "formats" | "plans" | "gif" | "size" | "warning" | "folder" | "time" } | { code: "cut"; index: number } | null {
  if (!s.formats || !s.plans) return { code: "formats" };
  if (s.invalidCut >= 0) return { code: "cut", index: s.invalidCut };
  if (s.plans > MAX_PLANS) return { code: "plans" };
  if (s.gif) return { code: "gif" };
  if (s.invalidSize) return { code: "size" };
  if (s.warning) return { code: "warning" };
  if (!s.root) return { code: "folder" };
  if (s.past) return { code: "time" };
  return null;
}
/** One row of `describe_plans`: the output's file name and what the backend will do. */
export type PlanSummary = {
  name: string;
  /** Only the kind of conversion, already in the app language. */
  note: string;
  seconds: number;
  limit: number | null;
  kbps: number | null;
  codec: string | null;
  height: number | null;
  fps: number | null;
  /** Only for MP3, Opus and M4A re-encoded at a bitrate and without a limit. */
  estimate_bytes: number | null;
  /** The video encoder by the single policy (GPU first), when the output encodes video. */
  encoder?: string | null;
  /** Why this output's video goes to the CPU; null when it does not. */
  cpu_reason?: CpuReason | null;
};
export type CpuReason = "gpu_off" | "no_hardware" | "size_limit" | "checking";
const LOCALES = { pt: "pt-BR", en: "en-US", es: "es-ES" } as const;
const CODECS: Record<string, string> = { h264: "H.264", hevc: "HEVC", av1: "AV1" };
const ENCODERS: [RegExp, string][] = [
  [/_nvenc$/, "NVENC"],
  [/_qsv$/, "Quick Sync"],
  [/_amf$/, "AMF"],
  [/_videotoolbox$/, "VideoToolbox"],
  [/_vaapi$/, "VA-API"],
  [/^libx264$/, "x264"],
  [/^libx265$/, "x265"],
  [/^libsvtav1$/, "SVT-AV1"],
  [/^libvpx-vp9$/, "VP9"],
];
/** "h264_nvenc" → "NVENC", "libx264" → "x264": the encoder as people know it. */
export const encoderName = (encoder: string) => ENCODERS.find(([re]) => re.test(encoder))?.[1] ?? encoder;
/** The codec an encoder writes, for an output whose codec is automatic. */
const codecOf = (encoder: string) =>
  /^(h264|libx264)/.test(encoder) ? "h264" : /^(hevc|libx265)/.test(encoder) ? "hevc" : /^(av1|libsvtav1|libaom)/.test(encoder) ? "av1" : null;
/** The discreet line under an output whose video goes to the CPU. */
export function cpuReasonText(reason: CpuReason | null | undefined, lang: "pt" | "en" | "es") {
  if (!reason) return "";
  const texts: Record<CpuReason, [string, string, string]> = {
    gpu_off: [
      "Na CPU: a GPU está desligada para este arquivo.",
      "On the CPU: the GPU is off for this file.",
      "En la CPU: la GPU está desactivada para este archivo.",
    ],
    no_hardware: [
      "Na CPU: esta GPU não tem encoder para este formato.",
      "On the CPU: this GPU has no encoder for this format.",
      "En la CPU: esta GPU no tiene codificador para este formato.",
    ],
    size_limit: [
      "Na CPU: o limite de tamanho exige duas passadas.",
      "On the CPU: the size limit needs two passes.",
      "En la CPU: el límite de tamaño requiere dos pasadas.",
    ],
    // The GPU startup test had not finished after 30 s.
    checking: [
      "Na CPU: a verificação da GPU não terminou a tempo.",
      "On the CPU: the GPU check didn't finish in time.",
      "En la CPU: la comprobación de la GPU no terminó a tiempo.",
    ],
  };
  return texts[reason][lang === "en" ? 1 : lang === "es" ? 2 : 0];
}
/** Sizes in base 1000 with formatBytes' places: KB whole, MB 1 below 100, GB 2. */
function bytesIn(n: number, lang: "pt" | "en" | "es") {
  const [value, unit, places] = n >= 1e9 ? [n / 1e9, "GB", 2] : n >= 1e6 ? [n / 1e6, "MB", n >= 1e8 ? 0 : 1] : [n / 1e3, "KB", 0];
  const text = new Intl.NumberFormat(LOCALES[lang], {
    minimumFractionDigits: places,
    maximumFractionDigits: places,
    useGrouping: false,
  }).format(value);
  return text + "\u00a0" + unit;
}
/** The line under an output in "Review outputs", built from the fields in the app's units. */
export function outputLine(s: PlanSummary, lang: "pt" | "en" | "es") {
  const sp = "\u00a0";
  const fields = [s.note, clock(s.seconds, lang)];
  const codec = s.codec || (s.encoder ? codecOf(s.encoder) : null);
  if (codec) fields.push(CODECS[codec] ?? codec.toUpperCase());
  if (s.encoder) fields.push(encoderName(s.encoder));
  if (s.height) fields.push("≤" + sp + s.height + "p");
  if (s.fps) fields.push(s.fps + sp + "fps");
  if (s.kbps !== null) fields.push("≈" + sp + new Intl.NumberFormat(LOCALES[lang]).format(s.kbps) + sp + "kbps");
  if (s.limit !== null) fields.push("≤" + sp + bytesIn(s.limit, lang));
  else if (s.estimate_bytes !== null) fields.push("≈" + sp + bytesIn(s.estimate_bytes, lang));
  return fields.filter(Boolean).join(" · ");
}
/** Codes of a Workshop command that failed: inspect_media, queue_media and gif_preview. */
export const STUDIO_CODES = [
  "missing",
  "unreadable",
  // The file was not examined (ffprobe out of time or not started): the same file may work.
  "unchecked",
  "too_long",
  "no_tracks",
  "source_changed",
  "busy",
  "game_mode",
  "changed",
  "invalid",
  // A job error (the Queue); handled here too in case a command reports it.
  "gpu_encoder_failed",
] as const;
export type StudioCode = (typeof STUDIO_CODES)[number];
export type StudioError = { code: StudioCode; message: string; path?: string };
/**
 * Reads what a Workshop command rejected with: the `{ code, message, path? }` object (message
 * already in the app language) or, from older commands, plain text. Never "[object Object]".
 */
export function studioError(e: unknown): StudioError {
  if (typeof e === "string") return { code: "invalid", message: e };
  if (e instanceof Error) return { code: "invalid", message: e.message };
  if (e && typeof e === "object") {
    const { code, message, path } = e as Record<string, unknown>;
    const known = STUDIO_CODES.find((c) => c === code);
    return {
      code: known ?? "invalid",
      message: typeof message === "string" ? message : "",
      ...(known && typeof path === "string" ? { path } : {}),
    };
  }
  return { code: "invalid", message: "" };
}
/**
 * Whether a time field really changed the time. The field shows centiseconds; leaving it without
 * editing the text gives back the rounded time, which must not overwrite a finer mark (I and O).
 */
export const timeEdited = (before: number, after: number) => Math.round(before * 100) !== Math.round(after * 100);
/** Playback time outside React state: only the readout and the ruler re-render while it plays. */
export function mediaClock(initial = 0) {
  let value = initial;
  const listeners = new Set<() => void>();
  return {
    get: () => value,
    set(next: number) {
      if (next === value) return;
      value = next;
      for (const f of listeners) f();
    },
    subscribe(f: () => void) {
      listeners.add(f);
      return () => void listeners.delete(f);
    },
  };
}
/**
 * Editing time: "1:05,25", hours only from 1 h, decimals in the app language. The
 * same clock as the fields and the ruler (src/ui/clock.ts): hundredths at most.
 */
export const clock = (seconds: number, lang: "pt" | "en" | "es", places: 0 | 1 | 2 = 2) =>
  clockTime(seconds, places, lang === "en" ? "." : ",");

/** Audio track for playback, waveform and output: the chosen one if the source has it. */
export const trackOf = (index: number, asset: Pick<Asset, "audio">) =>
  Number.isInteger(index) && index >= 0 && index < asset.audio.length ? index : 0;

/** I and O marks keep at least MIN_CUT between start and end. */
export function markAt(cut: Pick<Cut, "start" | "end">, side: "start" | "end", time: number) {
  const t = Math.round(time * 1e6) / 1e6;
  if (side === "start") return t >= 0 && t <= cut.end - MIN_CUT + 1e-9 ? { start: t } : null;
  return t >= cut.start + MIN_CUT - 1e-9 ? { end: t } : null;
}

export function makePlans(
  parts: Cut[],
  formats: string[],
  join: boolean,
  options: Record<string, unknown>,
  limit: number | null,
  recipes: Record<string,{opts:Record<string,unknown>;amount:string;unit:string}> = {},
) {
  return (join ? [parts] : parts.map((p) => [p])).flatMap((group, i) =>
    formats.map((format) => {
      const recipe=recipes[format];
      const effective=recipe?.opts??options;
      const cap=recipe?sizeBytes(recipe.amount,recipe.unit):limit;
      const fields = { ...effective, ...(!join ? group[0].tags : undefined) } as Record<string, unknown>;
      const external=effective.subtitles as Record<string,string>|undefined;
      const video = ["mp4", "mkv", "webm"].includes(format);
      return {
        ...Object.fromEntries(Object.entries(fields).filter(([key])=>key!=="outputName"&&key!=="loudness")),
        format,
        keep_tracks:format==="mkv"&&!!fields.keep_tracks,
      quick: !!fields.quick && group.length === 1,
        cover: ["mp3", "m4a", "mp4", "flac", "alac"].includes(format) ? fields.cover : null,
        subtitle: ["mp4", "mkv"].includes(format) ? effective.subtitle : null,
        subtitles: ["mp4","mkv"].includes(format)&&external?
          Object.fromEntries(group.flatMap(p=>external[p.asset.path]?[[p.asset.path,external[p.asset.path]]]:[])):{},
        limit: video ? cap : null,
        mute: video && !!effective.mute,
        silence: audioFormats.includes(format) && !!effective.silence,
        // Target in LUFS (−14 or −23). Left out for the backend default, −16.
        ...(effective.normalize && typeof effective.loudness === "number" && effective.loudness !== -16
          ? { loudness: effective.loudness }
          : {}),
        codec: video && format !== "webm" ? effective.codec : "",
        name: (() => {
          const template = recipe?.opts.outputName || (join ? options.outputName : "");
          if (template) return expand(String(template), i + 1, format);
          return join ? joinName(group) : group[0].label;
        })(),
        parts: group.map(({ asset, start, end }) => ({
          asset: { ...asset, streams: undefined },
          start: Math.round(start * 1e6) / 1e6,
          end: Math.round(end * 1e6) / 1e6,
        })),
      };
    }),
  );
}

export function hasOverlaps(parts: Cut[]) {
  return parts.some((a, i) =>
    parts.slice(i + 1).some((b) => a.asset.path === b.asset.path && a.start < b.end && b.start < a.end),
  );
}
export function mergeOverlaps(parts: Cut[]) {
  const output: Cut[] = [];
  for (const part of parts) {
    let next = { ...part },
      slot = output.length;
    for (let k = 0; k < output.length; ) {
      const prior = output[k];
      if (prior.asset.path !== next.asset.path || prior.end <= next.start || prior.start >= next.end) {
        k++;
        continue;
      }
      if (k < slot) {
        next.id = prior.id;
        next.label = prior.label;
        next.tags = prior.tags;
        slot = k;
      }
      next.start = Math.min(next.start, prior.start);
      next.end = Math.max(next.end, prior.end);
      output.splice(k, 1);
    }
    output.splice(slot, 0, next);
  }
  return output;
}
