export type DateKind = "time" | "date" | "datetime";
const pad = (n: number) => String(n).padStart(2, "0");
export const dateText = (d: Date) => [d.getFullYear(), pad(d.getMonth() + 1), pad(d.getDate())].join("-");
export const clockText = (d: Date) => pad(d.getHours()) + ":" + pad(d.getMinutes());
export const isClock = (s: string) => /^([01]\d|2[0-3]):[0-5]\d$/.test(s);
export function parseDay(value: string) {
  if (!/^\d{4}-\d\d-\d\d$/.test(value)) return;
  const date = new Date(value + "T12:00:00");
  return dateText(date) === value ? date : undefined;
}
// JS picks the earlier instant during a fall-back. Round-trip to detect a gap.
export function localSlot(day: string, time: string) {
  if (!parseDay(day) || !isClock(time)) return;
  const value = new Date(day + "T" + time);
  const matches = (d: Date) => dateText(d) === day && clockText(d) === time;
  if (!matches(value)) return;
  const later = new Date(+value + 86400000);
  const shift = later.getTimezoneOffset() - value.getTimezoneOffset();
  return { value, repeat: shift > 0 && matches(new Date(+value + shift * 60000)) };
}
export function moveMonth(d: Date, n: number) {
  const end = new Date(d.getFullYear(), d.getMonth() + n + 1, 0, 12);
  end.setDate(Math.min(d.getDate(), end.getDate()));
  return end;
}

export type DateLang = "pt" | "en" | "es";
/** Placeholder of a typed date, as the app language writes it. */
export const dayPlaceholder = (lang: DateLang) => (lang === "en" ? "mm/dd/yyyy" : "dd/mm/aaaa");
/** An ISO day as the language types it: 21/12/2026 in PT and ES, 12/21/2026 in EN. */
export function typedDay(iso: string, lang: DateLang): string {
  if (!parseDay(iso)) return "";
  const [y, m, d] = iso.split("-");
  return lang === "en" ? m + "/" + d + "/" + y : d + "/" + m + "/" + y;
}
/** ISO day from a typed date in the language's order ("/", "." or "-" between parts); a pasted ISO date works too. */
export function readTypedDay(text: string, lang: DateLang): string | undefined {
  const t = text.trim();
  if (parseDay(t)) return t;
  const m = /^(\d{1,2})[/.-](\d{1,2})[/.-](\d{4})$/.exec(t);
  if (!m) return;
  const [a, b] = [Number(m[1]), Number(m[2])];
  const [day, month] = lang === "en" ? [b, a] : [a, b];
  const iso = m[3] + "-" + pad(month) + "-" + pad(day);
  return parseDay(iso) ? iso : undefined;
}
/** Date shown on the field: "21 de dez." this year, "21 de dez. de 2025" otherwise. */
export function dayCaption(d: Date, locale: string, now = new Date()): string {
  return d.toLocaleDateString(locale, {
    day: "numeric",
    month: "short",
    year: d.getFullYear() === now.getFullYear() ? undefined : "numeric",
  });
}
