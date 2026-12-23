// Times on the clock: "4:07", "1:05:32", and in the editor "1:05,25", with the
// decimal separator of the app language. Shared by the ruler (MediaTimeline) and TimeField.

/**
 * A time as a clock: hours only from one hour; with `places` 1 or 2 the seconds keep tenths or
 * hundredths after the language's separator.
 */
export function clockTime(seconds: number, places: 0 | 1 | 2, separator: string): string {
  const unit = 10 ** places;
  const n = Math.round(Math.max(0, Number.isFinite(seconds) ? seconds : 0) * unit);
  const h = Math.floor(n / (3600 * unit)),
    m = Math.floor(n / (60 * unit)) % 60,
    s = n % (60 * unit);
  const sec =
    String(Math.floor(s / unit)).padStart(2, "0") + (places ? separator + String(s % unit).padStart(places, "0") : "");
  return h ? h + ":" + String(m).padStart(2, "0") + ":" + sec : m + ":" + sec;
}

/** Text that may still become a time while it is typed (digits, ":", "," or "."). */
export function isClockDraft(text: string): boolean {
  return /^\s*\d*(:\d{0,2}){0,2}([.,]\d{0,3})?\s*s?\s*$/.test(text);
}

/**
 * Seconds from a typed or pasted time: "1:05,25", "1:05:32", "65,25", "65.25 s", "00:01:05.250".
 * `null` = empty; `undefined` = not a time (minutes or seconds of 60 or more after a colon).
 * Kept to the millisecond.
 */
export function parseClock(text: string): number | null | undefined {
  const t = text.trim();
  if (!t) return null;
  const m = /^(\d+)(?::(\d{1,2}))?(?::(\d{1,2}))?(?:[.,](\d{1,3}))?\s*s?$/.exec(t);
  if (!m) return undefined;
  const [a, b, c] = [m[1], m[2], m[3]].map((x) => (x === undefined ? undefined : Number(x)));
  const fraction = m[4] ? Number("0." + m[4]) : 0;
  let seconds: number;
  if (c !== undefined) {
    if (b! >= 60 || c >= 60) return undefined;
    seconds = a! * 3600 + b! * 60 + c;
  } else if (b !== undefined) {
    if (b >= 60) return undefined;
    seconds = a! * 60 + b;
  } else seconds = a!;
  return Math.round((seconds + fraction) * 1000) / 1000;
}

const ms = (n: number) => Math.round(n * 1000) / 1000;

/** Time after a key press: ±0.01 s per arrow, ±1 s with Shift, inside the limits. */
export function stepClock(value: number | null, dir: 1 | -1, big: boolean, min = 0, max = Infinity): number {
  const base = value ?? (dir > 0 ? min : Number.isFinite(max) ? max : min);
  const next = value === null ? base : base + dir * (big ? 1 : 0.01);
  return ms(Math.min(max, Math.max(min, next)));
}
