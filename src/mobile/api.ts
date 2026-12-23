import type { MobileText } from "../i18n/mobile";
import { cpuReasonText, type CpuReason } from "../features/studio/model";
import { words } from "./words";
export const base = "/api/v1";
export interface Preview {
  presets?: import("./order").Preset[];
  audioOnly?: boolean;
  languages?: string[];
  subtitles?: string[];
  chapters?: number;
  live?: boolean;
  upcoming?: boolean;
  collection?: boolean;
  cursor?: string;
  count?: number;
  entries?: { index: number; title: string; duration?: number; short: boolean; live: boolean }[];
  caps?: {
    pitch: boolean;
    silence: boolean;
    loudness: boolean;
    burn: boolean;
    gif?: boolean;
    speech?: boolean;
    gpu?: boolean;
  };
  id: string;
  title: string;
  author: string;
  platform: string;
  duration?: number;
  cover: boolean;
  audio?: number;
  resolutions: { height: number; estimated_total_bytes?: number }[];
}
export interface Status {
  viewId?:string;
  /** Conversion formats for files sent from the phone, when the server lists them. */
  formats?: string[];
  limits?: { file: number; batch: number; session: number; reserve: number };
  exchange?: import("./Exchange").ExchangeData;
  theme: string;
  lang: string;
  reduce: boolean;
  active: { id: string; total: number; sent: number; speed: number }[];
  files: { id: string; name: string; size: number }[];
  /**
   * `expired`: nobody decided on the computer within 10 minutes; never also `declined`.
   * `skipped`: items left out because they were already downloaded or queued; `jobs` is
   * empty when every item was.
   */
  receipts?: Receipt[];
  jobs: {
    waiting?: string[] | null;
    localOnly?: boolean;
    at?: number;
    id: string;
    title: string;
    state: string;
    progress: number;
    remote: boolean;
    retry?: boolean;
    format: string;
    speed: number;
    eta?: number;
    error?: string;
  }[];
}
// Every 4xx/5xx from /api/v1 carries { "code": ... }. The page reads only
// the code; the HTTP status is kept for logs and never drives the interface.
// Each code has its text and the label of its action.
const TEXT = {
  pairing_invalid: ["pairingInvalid", "retry"],
  pairing_wait: ["pairingWait", "retry"],
  // Too many wrong codes: the invite stays locked until the computer creates a new one.
  pairing_locked: ["pairingLocked", "retry"],
  session_expired: ["sessionExpired", "connectAgain"],
  // The computer reached its limit of connected phones; checked before the code, so the code stays valid.
  device_taken: ["taken", "retry"],
  analysis_expired: ["analysisExpired", "analyzeAgain"],
  artwork_expired: ["artworkExpired", "chooseImage"],
  artwork_limit: ["artworkLimit", "chooseOtherImage"],
  receipt_conflict: ["receiptConflict", "refreshView"],
  already_received: ["alreadyReceived", "retry"],
  upload_lost: ["uploadLost", "retry"],
  upload_mismatch: ["uploadMismatch", "chooseFile"],
  storage_full: ["storageFull", "retry"],
  // From the desktop error list: the receiving folder refused the write (/complete).
  folder_denied: ["folderDenied", "retry"],
  quota: ["quota", "retry"],
  unsupported_link: ["unsupported", "pasteOther"],
  drm: ["drm", "pasteOther"],
  provider_login: ["providerLogin", "sendReview"],
  provider_busy: ["providerBusy", "retry"],
  probe_failed: ["failedProbe", "retry"],
  busy: ["busy", "retry"],
  game_mode: ["gameMode", "cancelUpload"],
  invalid: ["badRequest", "reload"],
} as const satisfies Record<string, readonly [MobileText, MobileText]>;
export type ApiCode = keyof typeof TEXT;
export const API_CODES = Object.keys(TEXT) as ApiCode[];
export class ApiError extends Error {
  constructor(
    readonly status: number,
    readonly code?: ApiCode,
  ) {
    super(code ?? "http_" + status);
    this.name = "ApiError";
  }
}
/** Builds the error for a failed response. Use it with direct fetch calls too. */
export async function failure(res: Response): Promise<ApiError> {
  let code: unknown;
  try {
    code = ((await res.json()) as { code?: unknown } | null)?.code;
  } catch {
    // An empty or non-JSON body still fails, just without a code.
  }
  return new ApiError(res.status, known(code) ? code : undefined);
}
function known(code: unknown): code is ApiCode {
  return API_CODES.includes(code as ApiCode);
}
export function codeOf(error: unknown): ApiCode | undefined {
  return error instanceof ApiError && known(error.code) ? error.code : undefined;
}
// Answers that can take minutes: an analysis, a sample, a ZIP, the final check of a large upload.
const SLOW = /^\/(probe|collection|sample|zip)$|\/complete$/;
/**
 * `fetch` for those. Safari drops any request that stays 60 s without a byte, and only
 * XMLHttpRequest may ask for longer. The computer cuts them at 10 min.
 */
function patientFetch(url: string, init: { method: string; headers: Record<string, string>; body?: string; signal?: AbortSignal }) {
  return new Promise<Response>((resolve, reject) => {
    const x = new XMLHttpRequest();
    x.open(init.method, url);
    x.timeout = 610000;
    for (const [key, value] of Object.entries(init.headers)) x.setRequestHeader(key, value);
    x.onload = () => resolve(new Response(x.status === 204 ? null : x.responseText, { status: x.status }));
    x.onerror = x.ontimeout = () => reject(new TypeError("Load failed"));
    x.onabort = () => reject(new DOMException("aborted", "AbortError"));
    init.signal?.addEventListener("abort", () => x.abort());
    x.send(init.body);
    if (init.signal?.aborted) x.abort();
  });
}
export async function request<T>(
  path: string,
  data?: unknown,
  method = data ? "POST" : "GET",
  signal?: AbortSignal,
): Promise<T> {
  const ask = SLOW.test(path) && typeof XMLHttpRequest === "function" ? patientFetch : fetch;
  const res = await ask(base + path, {
    method,
    headers: { "X-Boladao": "1", "Content-Type": "application/json" },
    body: data !== undefined ? JSON.stringify(data) : undefined,
    signal,
  });
  if (!res.ok) throw await failure(res);
  return res.status === 204 ? (undefined as T) : res.json();
}
export function message(error: unknown): MobileText {
  const code = codeOf(error);
  if (code) return TEXT[code][0];
  // fetch rejects with a TypeError when the computer cannot be reached; `limited` aborts it.
  return error instanceof TypeError || (error as Error | undefined)?.name === "AbortError" ? "noResponse" : "error";
}
/**
 * Runs a request with a time limit. With the Wi-Fi up and the computer gone (asleep, out of
 * the network) nothing fails: fetch alone waits for a minute or more.
 */
export async function limited<T>(ms: number, run: (signal: AbortSignal) => Promise<T>, outer?: AbortSignal): Promise<T> {
  const ctl = new AbortController();
  const stop = () => ctl.abort();
  const timer = setTimeout(stop, ms);
  outer?.addEventListener("abort", stop);
  if (outer?.aborted) stop();
  try {
    return await run(ctl.signal);
  } finally {
    clearTimeout(timer);
    outer?.removeEventListener("abort", stop);
  }
}
/** Asks for a part of the page until it comes: a failed import would take the whole page down. */
export function insist<T>(load: () => Promise<T>, pause = 2000): Promise<T> {
  return load().catch(async () => {
    await new Promise((resolve) => setTimeout(resolve, pause));
    return insist(load, pause);
  });
}
/**
 * Copies a text and says whether it did. navigator.clipboard only exists over HTTPS, and this
 * page is plain HTTP on the local network: there the old command copies, within the tap.
 */
export async function copyText(text: string): Promise<boolean> {
  try {
    await navigator.clipboard.writeText(text);
    return true;
  } catch {
    const back = document.activeElement as HTMLElement | null;
    const area = document.createElement("textarea");
    area.value = text;
    // Read-only: no keyboard. 16 px: Safari does not zoom in.
    area.readOnly = true;
    area.style.cssText = "position:fixed;top:0;left:0;opacity:0;font-size:16px";
    document.body.append(area);
    area.focus({ preventScroll: true });
    area.setSelectionRange(0, text.length);
    let done = false;
    try {
      done = document.execCommand("copy");
    } catch {
      // The text stays selectable in the bubble.
    }
    area.remove();
    back?.focus({ preventScroll: true });
    return done;
  }
}
/** Safari on iPhone and iPad (an iPad says it is a Mac): a saved file goes to the Files app. */
export function savesToFiles(agent: string, touchPoints: number) {
  return /iPhone|iPad|iPod/.test(agent) || (/Macintosh/.test(agent) && touchPoints > 1);
}
/** Label of the button that fixes the error. */
export function action(error: unknown): MobileText {
  const code = codeOf(error);
  return code ? TEXT[code][1] : "retry";
}
/** What the page shows for a failure: the text, its action and the code behind them. */
export type Problem = { text: MobileText; action: MobileText; code?: ApiCode };
export function problem(error: unknown): Problem {
  return { text: message(error), action: action(error), code: codeOf(error) };
}
/** `busy` is retried on its own after 2, 4 and 8 s before the page shows the action. */
export const BUSY_RETRIES = [2000, 4000, 8000];
export async function patient<T>(run: () => Promise<T>, waiting?: () => void, signal?: AbortSignal): Promise<T> {
  for (let i = 0; ; i++) {
    try {
      return await run();
    } catch (error) {
      if (codeOf(error) !== "busy" || i >= BUSY_RETRIES.length || signal?.aborted) throw error;
      waiting?.();
      await new Promise((resolve) => setTimeout(resolve, BUSY_RETRIES[i]));
      if (signal?.aborted) throw error;
    }
  }
}
/** The invite is locked: the code field stays off until the person tries again after a new code. */
export function locked(error: unknown) {
  return codeOf(error) === "pairing_locked";
}
/**
 * A text for the computer. The server paces texts (1 per second, bursts of 10): `busy` is
 * retried on its own. Its ceiling (1,000 per connection) answers `quota`, which never repeats.
 */
export function sendText(text: string, waiting?: () => void) {
  return patient(() => request("/text", text, "POST"), waiting);
}
/**
 * The next items of a playlist or channel. The analysis queue is shared by the phones, so
 * `busy` is retried on its own, like `/probe`.
 */
export function collectionPage(probe: string, cursor: string, waiting?: () => void) {
  return patient(
    () => request<Pick<Preview, "cursor" | "entries">>("/collection", { probe, cursor }),
    waiting,
  );
}
/**
 * Keeps only the answer to the last request. Each call returns a check that stays true
 * until the next call, so a slow answer (busy retries take up to 14 s) can't replace a newer one.
 */
export function latest() {
  let last = 0;
  return () => {
    const mine = ++last;
    return () => mine === last;
  };
}
/** A short sample of the link from `start`, in seconds. `busy` is retried on its own. */
export type Sample = { id: string; start: number; audio: boolean };
export function sampleClip(probe: string, start: number, waiting?: () => void) {
  return patient(() => request<Sample>("/sample", { probe, start }), waiting);
}
export type Receipt = {
  id: string;
  pending: boolean;
  declined: boolean;
  expired?: boolean;
  follow?: boolean;
  jobs?: string[] | null;
  skipped?: number;
  sent?: number;
};
/** The answer to a download request (POST /downloads), or what its receipt says later. */
export type Queued = {
  review?: boolean;
  ids?: string[] | null;
  follow?: boolean;
  skipped?: number;
  sent?: number;
};
export const queuedFrom = (r: Receipt): Queued => ({
  review: r.pending,
  ids: r.jobs,
  follow: r.follow,
  skipped: r.skipped,
  sent: r.sent,
});
/**
 * The note after a request. By default a phone's request goes straight into the queue;
 * `review` only when the computer really has to approve it, and then the receipt shows the
 * wait, so there is no note. `sent`: items the computer's Library already had, sent to the
 * phone at once (they are already in the received files). `skipped`: items already on the
 * computer, for the computer, or already on their way to this phone.
 */
export function queuedNote(result: Queued, lang: string): string {
  if (result.review) return "";
  const w = words(lang);
  if (result.follow)
    return w("Acompanhamento criado no computador.", "Now followed on the computer.", "Seguimiento creado en el equipo.");
  const skipped = Math.max(0, result.skipped ?? 0);
  const sent = Math.max(0, result.sent ?? 0);
  // A computer from before `ids` answered with the job only: it was queued.
  const added = !result.ids || result.ids.length > 0;
  const parts: string[] = [];
  if (added) parts.push(w("Adicionado à fila.", "Added to the queue.", "Añadido a la cola."));
  // Alone, a single item needs no count.
  const alone = parts.length === 0 && (sent === 0 || skipped === 0);
  if (sent > 0)
    parts.push(
      sent === 1
        ? alone
          ? w("Enviado da Biblioteca do computador.", "Sent from the computer's Library.", "Enviado desde la Biblioteca del equipo.")
          : w("1 enviado da Biblioteca do computador.", "1 sent from the computer's Library.", "1 enviado desde la Biblioteca del equipo.")
        : w(
            `${sent} enviados da Biblioteca do computador.`,
            `${sent} sent from the computer's Library.`,
            `${sent} enviados desde la Biblioteca del equipo.`,
          ),
    );
  if (skipped > 0)
    parts.push(
      alone
        ? skipped === 1
          ? w("Já estava baixado ou na fila.", "Already downloaded or queued.", "Ya estaba descargado o en la cola.")
          : w("Tudo já estava baixado ou na fila.", "Everything was already downloaded or queued.", "Todo ya estaba descargado o en la cola.")
        : skipped === 1
          ? w("1 já estava baixado ou na fila.", "1 was already downloaded or queued.", "1 ya estaba descargado o en la cola.")
          : w(
              `${skipped} já estavam baixados ou na fila.`,
              `${skipped} were already downloaded or queued.`,
              `${skipped} ya estaban descargados o en la cola.`,
            ),
    );
  return parts.length ? parts.join(" ") : w("Adicionado à fila.", "Added to the queue.", "Añadido a la cola.");
}
/** Requests waiting for the computer's approval: only these show "Waiting for approval". */
export const awaitingApproval = (receipts: Receipt[] | undefined) =>
  receipts?.filter((r) => r.pending).length ?? 0;
/** A failed upload always stays a failure with "Try again". `restart` sends the item from byte 0. */
export function uploadFailure(error: unknown): { text: MobileText; restart: boolean } {
  return { text: message(error), restart: codeOf(error) === "upload_lost" };
}
// A random 128-bit key per browser. The computer stores only its hash.
type KeyStore = Pick<Storage, "getItem" | "setItem">;
let fallbackKey = "";
function browserStore(): KeyStore | undefined {
  try {
    return globalThis.localStorage;
  } catch {
    return undefined;
  }
}
export function deviceKey(store: KeyStore | undefined = browserStore()): string {
  try {
    const saved = store?.getItem("boladao.device");
    if (saved && /^[0-9a-f]{32}$/.test(saved)) return saved;
  } catch {
    // Private mode can block storage; then one key lives for this page load.
  }
  // getRandomValues, unlike randomUUID, works on the plain-HTTP LAN page.
  const key =
    fallbackKey ||
    Array.from(crypto.getRandomValues(new Uint8Array(16)), (b) => b.toString(16).padStart(2, "0")).join("");
  try {
    store?.setItem("boladao.device", key);
    if (store?.getItem("boladao.device") === key) return key;
  } catch {
    // Same as above.
  }
  return (fallbackKey = key);
}
export function pair(code: string, store?: KeyStore) {
  const data = { code, device_key: deviceKey(store ?? browserStore()) };
  return limited(12000, (signal) => request("/pair", data, "POST", signal));
}
// Numbers and dates follow the app language with the same map as the desktop:
// es-ES for its decimal comma, a 24-hour clock everywhere.
export function locale(lang: string) {
  return lang === "en" ? "en-US" : lang === "es" ? "es-ES" : "pt-BR";
}
const NBSP = "\u00a0";
const formats = new Map<string, Intl.NumberFormat | Intl.DateTimeFormat>();
function cached<T extends Intl.NumberFormat | Intl.DateTimeFormat>(key: string, make: () => T): T {
  let format = formats.get(key) as T | undefined;
  if (!format) formats.set(key, (format = make()));
  return format;
}
function fixed(n: number, digits: number, lang: string) {
  return cached(
    "f" + locale(lang) + digits,
    () =>
      new Intl.NumberFormat(locale(lang), {
        minimumFractionDigits: digits,
        maximumFractionDigits: digits,
        useGrouping: false,
      }),
  ).format(n);
}
/** Up to `digits` decimals, no trailing zeros: "1,25", "2". */
export function number(n: number, lang: string, digits = 2) {
  return cached(
    "n" + locale(lang) + digits,
    () => new Intl.NumberFormat(locale(lang), { maximumFractionDigits: digits, useGrouping: false }),
  ).format(n);
}
/** File sizes in base 1000, like the desktop: "700 KB", "4,8 MB", "1,25 GB". */
export function bytes(n: number, lang: string) {
  if (!Number.isFinite(n) || n < 0) return "—";
  if (n >= 1e9) return fixed(n / 1e9, 2, lang) + NBSP + "GB";
  if (n >= 1e6) {
    const mb = n / 1e6;
    return fixed(mb, mb >= 100 ? 0 : 1, lang) + NBSP + "MB";
  }
  return (n > 0 ? Math.max(1, Math.round(n / 1e3)) : 0) + NBSP + "KB";
}
/** Limits kept in base 1024 by the settings keep their binary unit: "8 GiB", "256 MiB". */
export function binary(n: number, lang: string) {
  if (!Number.isFinite(n) || n < 0) return "—";
  const gib = n / 1024 ** 3;
  return gib >= 1 ? number(gib, lang) + NBSP + "GiB" : number(n / 1024 ** 2, lang, 0) + NBSP + "MiB";
}
/** Transfer speed in base 1000 with one decimal: "3,1 MB/s". */
export function speed(n: number, lang: string) {
  if (!Number.isFinite(n) || n < 1e6) return Math.max(0, Math.round((n || 0) / 1e3)) + NBSP + "KB/s";
  return fixed(n / 1e6, 1, lang) + NBSP + "MB/s";
}
/** 24-hour time: "14:05". */
export function hour(ms: number, lang: string) {
  return cached(
    "t" + locale(lang),
    () => new Intl.DateTimeFormat(locale(lang), { hour: "2-digit", minute: "2-digit", hourCycle: "h23" }),
  ).format(ms);
}
/** Date and time in the app language, never the system one: "21 de dez. às 14:05". */
export function when(seconds: number, lang: string, now = Date.now()) {
  const at = seconds * 1000;
  const year = new Date(at).getFullYear() !== new Date(now).getFullYear();
  const date = cached(
    "d" + locale(lang) + year,
    () =>
      new Intl.DateTimeFormat(locale(lang), {
        day: "numeric",
        month: "short",
        ...(year ? { year: "numeric" as const } : {}),
      }),
  ).format(at);
  const time = cached(
    "t" + locale(lang),
    () => new Intl.DateTimeFormat(locale(lang), { hour: "2-digit", minute: "2-digit", hourCycle: "h23" }),
  ).format(at);
  return date + (lang === "en" ? " at " : lang === "es" ? " a las " : " às ") + time;
}
export function jobFailure(code?: string): MobileText {
  if (code === "auth_required" || code === "bot_check") return "providerLogin";
  if (code === "http_429") return "providerBusy";
  if (code === "disk_full_preflight" || code === "disk_full") return "disk";
  // Decided on the computer: the phone only says what happened.
  if (code === "gpu_encoder_failed") return "gpuFailed";
  if (code === "proxy_unavailable") return "proxyUnavailable";
  if (code === "drm") return "drm";
  return "failed";
}
const CPU_REASONS: readonly string[] = ["gpu_off", "no_hardware", "size_limit", "checking"];
/**
 * The discreet line of the plan when an output's video goes to the computer's CPU: the same
 * text as the desktop, once per reason. A reason not known here still says where it runs.
 */
export function cpuNotes(outputs: { encoder?: string | null; cpu_reason?: string | null }[] | undefined, lang: string) {
  const code = lang === "en" ? "en" : lang === "es" ? "es" : "pt";
  const reasons = [...new Set((outputs ?? []).map((o) => o.cpu_reason).filter((r): r is string => !!r))];
  return reasons.map((r) =>
    CPU_REASONS.includes(r)
      ? cpuReasonText(r as CpuReason, code)
      : code === "en"
        ? "On the CPU."
        : code === "es"
          ? "En la CPU."
          : "Na CPU.",
  );
}
/** Media duration: "4:07", with hours only from one hour on ("1:05:32"). */
export function clock(seconds: number) {
  const s = Math.max(0, Math.floor(Number.isFinite(seconds) ? seconds : 0));
  const pad = (n: number) => String(n).padStart(2, "0");
  return s >= 3600
    ? Math.floor(s / 3600) + ":" + pad(Math.floor(s / 60) % 60) + ":" + pad(s % 60)
    : Math.floor(s / 60) + ":" + pad(s % 60);
}
/** Whole percent, rounded down: 100% only once it is really complete. */
export function progress(p: number) {
  // 0/0 from an empty file must not print "NaN%".
  return Number.isFinite(p) ? Math.floor(Math.min(1, Math.max(0, p)) * 100) : 0;
}
/**
 * Structural sharing for the status the computer pushes on every change: each branch equal to
 * the one on screen keeps its identity, so a memoized section skips the render (only what moved
 * re-renders while a transfer ticks).
 */
export function keep<T>(previous: unknown, next: T): T {
  if (Object.is(previous, next) || typeof next !== "object" || next === null) return next;
  if (typeof previous !== "object" || previous === null || Array.isArray(previous) !== Array.isArray(next))
    return next;
  const before = previous as Record<string, unknown>;
  const after = next as Record<string, unknown>;
  const keys = Object.keys(after);
  let same = keys.length === Object.keys(before).length;
  const out: Record<string, unknown> = Array.isArray(next) ? ([] as unknown as Record<string, unknown>) : {};
  for (const key of keys) {
    const value = key in before ? keep(before[key], after[key]) : after[key];
    out[key] = value;
    if (value !== before[key] || !(key in before)) same = false;
  }
  return (same ? previous : out) as T;
}
export const THEMES = ["sangue", "papel", "acido", "cobalto", "breu", "nostalgia"];
/** Before the computer answers: the last theme seen in this browser, else the system light or dark. */
export function startTheme(saved: string | null, light: boolean) {
  return saved && THEMES.includes(saved) ? saved : light ? "papel" : "sangue";
}
/** Heights to offer: the source's own and the usual ones; MP4 reaches every height too. */
export function resolutions(p: Preview | undefined) {
  return [...new Set([...(p?.resolutions ?? []).map((v) => v.height), 1080, 720, 480, 360])].sort((a, b) => b - a);
}
