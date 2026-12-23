// Pure rules of the Baixar screen, kept apart from the component so they are tested on their own.
import type { DownloadSpec, PlaylistEntryPreview, ProbeResult, VideoFormatOption } from "../../lib/ipc";
import { safeStem } from "../studio/metadataModel";
import { rangeUs } from "../studio/linkRange";
import { timeEdited } from "../studio/model";

/** Extension of the main output, for the path preview. */
export function outputExtension(spec: DownloadSpec, bestAudioCodec: string | null | undefined): string {
  if (spec.mode === "audio") {
    if (spec.audio_format === "original") return bestAudioCodec?.includes("mp4a") ? "m4a" : "opus";
    return spec.audio_format === "alac" ? "m4a" : spec.audio_format;
  }
  if (spec.video_profile === "compatible") return "mp4";
  if (spec.video_profile === "max_quality") return "mkv";
  return spec.custom_container;
}

export type CodecWarning = { requestedH: number; lowerH264: number | null; codecs: string };

/** "Compatible" asks for H.264; above some heights the source only has VP9/AV1. */
export function codecWarning(spec: DownloadSpec, probe: ProbeResult | null): CodecWarning | null {
  if (spec.mode !== "video" || spec.video_profile !== "compatible" || !probe || probe.video_resolutions.length === 0) return null;
  const requestedH = spec.max_height ?? probe.video_resolutions[0]?.height ?? 1080;
  const match = probe.video_resolutions.find((r) => r.height <= requestedH);
  if (!match || match.has_h264 || spec.workshop.video_reencode) return null;
  const lowerH264 = probe.video_resolutions.find((r) => r.has_h264 && r.height < requestedH)?.height ?? null;
  return { requestedH, lowerH264, codecs: match.vcodecs.join("/").toUpperCase() };
}

export function estimatedBytes(spec: DownloadSpec, probe: ProbeResult | null): number | null {
  if (!probe) return null;
  if (spec.mode === "audio") return probe.best_audio_bytes;
  const target = spec.max_height
    ? probe.video_resolutions.find((r) => r.height <= spec.max_height!)
    : probe.video_resolutions[0];
  return target?.estimated_total_bytes ?? null;
}

export function visibleEntries(entries: PlaylistEntryPreview[], hideShorts: boolean, hideLives: boolean) {
  return entries.filter((item) => !(hideShorts && item.is_short) && !(hideLives && item.is_live));
}

/** Indices of the visible items between two typed positions (either order; empty = open end). */
export function rangeIndices(entries: PlaylistEntryPreview[], from: string, to: string, total: number): Set<number> {
  const a = parseInt(from, 10) || 1;
  const b = parseInt(to, 10) || total;
  const lo = Math.min(a, b), hi = Math.max(a, b);
  return new Set(entries.filter((e) => e.index >= lo && e.index <= hi).map((e) => e.index));
}

/** Names from the batch pattern: `{n}` is the original position, `{title}` the item title. */
export function batchNames(pattern: string, items: { index: number; title: string }[], custom: Record<number, string>): string[] | undefined {
  if (!pattern.trim()) return undefined;
  return items.map((e) => {
    const stem = pattern.replace(/\{(n|title)\}/g, (_, v) => (v === "n" ? String(e.index).padStart(2, "0") : e.title));
    return Array.from(safeStem(custom[e.index] ?? stem) || String(e.index)).slice(0, 120).join("");
  });
}

export type AudioNote = "original" | "mp3" | "wav" | "lossless";

export function audioNote(spec: DownloadSpec): AudioNote | null {
  if (spec.mode !== "audio") return null;
  switch (spec.audio_format) {
    case "original": return "original";
    case "mp3": return "mp3";
    case "wav":
    case "aiff": return "wav";
    case "flac":
    case "alac": return "lossless";
    default: return null;
  }
}

/** One chip per height; the last format seen for a height wins, as the Map did. */
export function uniqueResolutions(list: VideoFormatOption[]): VideoFormatOption[] {
  return Array.from(new Map(list.map((r) => [r.height, r])).values());
}

/** The path preview with the edited name in place of the template's file stem. */
export function renamedPath(path: string, name: string): string {
  return name ? path.replace(/[^/\\]+(\.[^.]+)$/, (_, ext) => name + ext) : path;
}

export function hasEdits(edits: Record<string, unknown>): boolean {
  return Object.values(edits).some((v) => (Array.isArray(v) ? v.length > 0 : !!v));
}

/** Epoch seconds of the scheduled time; "past" when it is not a future time. */
export function scheduleAt(later: string, now: boolean, nowMs = Date.now()): number | "past" | undefined {
  if (!later || now) return undefined;
  const at = Math.floor(new Date(later).getTime() / 1000);
  return Number.isFinite(at) && at * 1000 > nowMs ? at : "past";
}

/** A refused spec comes back as its message (or `{ code, message }`), already translated. */
export function submitErrorText(error: unknown, offline: string): string {
  if (error === "offline") return offline;
  if (typeof error === "object" && error && "message" in error) return String((error as { message: unknown }).message);
  return String(error);
}

/** Typed links wait for a pause before the analysis; pastes, drops and clears go at once. */
export const TYPING_PAUSE_MS = 350;
export function commitDelay(prev: string, next: string, inputType: string | undefined): number {
  if (!next.trim() || !prev.trim()) return 0;
  if (inputType === "insertFromPaste" || inputType === "insertFromDrop") return 0;
  if (Math.abs(next.length - prev.length) > 1) return 0;
  return TYPING_PAUSE_MS;
}

export type Rect = { x: number; y: number; width: number; height: number };
export function sameRect(a: Rect | null, b: Rect): boolean {
  return !!a && a.x === b.x && a.y === b.y && a.width === b.width && a.height === b.height;
}

/** Extras that change the result, shown on the closed "Extras" button. */
export function extrasCount(spec: DownloadSpec): number {
  return [
    spec.mode === "video" && spec.subtitle_mode !== "off",
    spec.sponsorblock_action !== "off",
    spec.section_start_s !== null || spec.section_end_s !== null,
    spec.mode === "video" && spec.split_chapters,
    spec.concat_playlist,
  ].filter(Boolean).length;
}

/** Oficina steps that are on, as `WorkshopSpec::has_any_step` sees them (spec/mod.rs). */
export function workshopCount(spec: DownloadSpec): number {
  const ws = spec.workshop;
  return [
    ws.loudnorm_lufs !== null,
    spec.mode === "audio" && ws.trim_silence,
    (ws.fade_in_s ?? 0) > 0 || (ws.fade_out_s ?? 0) > 0,
    ws.speed_factor !== null && Math.abs(ws.speed_factor - 1) > 0.01,
    ws.pitch_semitones !== null && Math.abs(ws.pitch_semitones) > 0.01,
    ws.channels !== null && ws.channels !== undefined,
    !!ws.mute,
    ws.video_reencode !== null,
    ws.target_size_mb !== null || (ws.target_bytes ?? null) !== null,
    ws.scale_height !== null || ws.target_fps !== null,
    ws.make_gif !== null,
    ws.extract_frame_at_s !== null,
    ws.burn_subtitles,
    ws.whisper !== null,
  ].filter(Boolean).length;
}

/** A preset is the current choice when every option matches; the folder is decided elsewhere. */
export function matchesPreset(spec: DownloadSpec, preset: DownloadSpec): boolean {
  return same({ ...spec, output_root: "" }, { ...preset, output_root: "" });
}

/** The one preset to mark: the first that matches (two presets can share the same choices). */
export function activePreset(spec: DownloadSpec, presets: { id: string; spec: DownloadSpec }[]): string | null {
  return presets.find((p) => matchesPreset(spec, p.spec))?.id ?? null;
}

/** Deep equality of JSON-like values; field order does not matter. */
function same(a: unknown, b: unknown): boolean {
  if (a === b) return true;
  if (typeof a !== "object" || typeof b !== "object" || a === null || b === null) return false;
  if (Array.isArray(a) !== Array.isArray(b)) return false;
  const ka = Object.keys(a).filter((k) => (a as Record<string, unknown>)[k] != null);
  const kb = Object.keys(b).filter((k) => (b as Record<string, unknown>)[k] != null);
  return ka.length === kb.length && ka.every((k) => same((a as Record<string, unknown>)[k], (b as Record<string, unknown>)[k]));
}

export function selectedCount(selected: Set<number>, visible: PlaylistEntryPreview[]): number {
  let n = 0;
  for (const e of visible) if (selected.has(e.index)) n++;
  return n;
}

/** The platform's upload day ("2024-11-08" or "20241108") as local midnight, for formatDate. */
export function uploadDay(value: string | null | undefined): number | null {
  const m = /^(\d{4})-?(\d{2})-?(\d{2})$/.exec(value ?? "");
  if (!m) return null;
  const ms = new Date(Number(m[1]), Number(m[2]) - 1, Number(m[3])).getTime();
  return Number.isFinite(ms) ? ms : null;
}

const languageNames = new Map<string, Intl.DisplayNames>();
/** "en" → "Inglês" in Portuguese; a code that is not a language tag stays as it is. */
export function languageName(code: string, locale: string): string {
  try {
    let names = languageNames.get(locale);
    if (!names) languageNames.set(locale, (names = new Intl.DisplayNames([locale], { type: "language" })));
    const name = names.of(code);
    return name ? name.charAt(0).toLocaleUpperCase(locale) + name.slice(1) : code;
  } catch {
    return code;
  }
}

/**
 * A typed edge of the single clip (Início or Fim, in seconds). The same rule the link editor
 * uses (`rangeUs`): a non-empty clip inside the media; a change below a hundredth is ignored.
 * The ends of the media stay null, as the slider leaves them.
 */
export function clipEdge(
  start: number | null,
  end: number | null,
  duration: number,
  edge: "start" | "end",
  value: number | null,
): { section_start_s: number | null; section_end_s: number | null } | null {
  if (value === null) return null;
  const s = edge === "start" ? value : (start ?? 0);
  const e = edge === "end" ? value : (end ?? duration);
  if (!timeEdited(edge === "start" ? (start ?? 0) : (end ?? duration), value) || !rangeUs(s, e, duration)) return null;
  return { section_start_s: s > 0 ? s : null, section_end_s: e < duration ? e : null };
}

/**
 * The download summary answers at once; while the first GPU test runs, a video output says
 * "checking" (F6). Once `bins:status` reports the test done, that summary is asked for again.
 */
export function recheckPreview(gpuChecked: boolean, reason: string | null | undefined): boolean {
  return gpuChecked && reason === "checking";
}
