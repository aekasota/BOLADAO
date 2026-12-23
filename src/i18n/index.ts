import { create } from "zustand";
import { api, languageFromTag, LanguageSetting } from "../lib/ipc";
import { useSettingsStore } from "../stores/settingsStore";
import { en } from "./en";
import { es } from "./es";
import { Messages, pt } from "./pt";

export type Lang = "pt" | "en" | "es";
export type { Messages };

const CATALOG: Record<Lang, Messages> = { pt, en, es };

/** The supported languages, in the order the language chip lists them. */
export const LANGS: Lang[] = ["pt", "en", "es"];

/** Each language by its own name, as the language picker shows it. */
export const LANGUAGE_NAMES: Record<Lang, string> = { pt: "Português", en: "English", es: "Español" };

/** Value for `<html lang>`, read by screen readers. */
export const HTML_LANG: Record<Lang, string> = { pt: "pt-BR", en: "en", es: "es" };

const fallbackTag = typeof navigator !== "undefined" ? navigator.language : "pt-BR";

/** Windows interface language and regional format. Starts from the WebView and is confirmed by the backend. */
export const useSystemLanguage = create<{ language: Lang; locale: string }>(() => ({
  language: languageFromTag(fallbackTag),
  locale: fallbackTag,
}));

export async function loadSystemLanguage(): Promise<void> {
  try {
    useSystemLanguage.setState(await api.getSystemLanguage());
  } catch {
    // Keeps the WebView's language.
  }
}

export function resolveLang(setting: LanguageSetting | undefined, system: Lang): Lang {
  return !setting || setting === "auto" ? system : setting;
}

export function useLang(): Lang {
  const setting = useSettingsStore((s) => s.settings.language);
  const system = useSystemLanguage((s) => s.language);
  return resolveLang(setting, system);
}

export function useT(): Messages {
  return CATALOG[useLang()];
}

/** Current language outside of rendering (formatters, stores, event handlers). */
export function currentLang(): Lang {
  return resolveLang(
    useSettingsStore.getState().settings.language,
    useSystemLanguage.getState().language
  );
}

export function getT(): Messages {
  return CATALOG[currentLang()];
}

/**
 * Numbers and dates follow the app language, never the Windows regional format.
 * ES uses es-ES for its decimal comma.
 */
export const LOCALE: Record<Lang, string> = { pt: "pt-BR", en: "en-US", es: "es-ES" };
export const appLocale = () => LOCALE[currentLang()];

const formats = new Map<string, Intl.NumberFormat | Intl.DateTimeFormat>();
function cached<T extends Intl.NumberFormat | Intl.DateTimeFormat>(key: string, make: () => T): T {
  let fmt = formats.get(key) as T | undefined;
  if (!fmt) formats.set(key, (fmt = make()));
  return fmt;
}

/** Number with fixed decimals in the app language ("17,2" in PT and ES, "17.2" in EN). */
export function formatDecimal(value: number, digits: number, lang: Lang = currentLang()): string {
  return cached(
    `d|${lang}|${digits}`,
    () =>
      new Intl.NumberFormat(LOCALE[lang], {
        minimumFractionDigits: digits,
        maximumFractionDigits: digits,
        useGrouping: false,
      }),
  ).format(value);
}

/** Number with up to `maxDigits` decimals in the app language ("0,75" or "0.75"). */
export function formatNumber(value: number, maxDigits: number, lang: Lang = currentLang()): string {
  return cached(
    `n|${lang}|${maxDigits}`,
    () => new Intl.NumberFormat(LOCALE[lang], { maximumFractionDigits: maxDigits, useGrouping: false }),
  ).format(value);
}

/** Whole number with the language's thousands separator ("12.345" or "12,345"). */
export function formatCount(value: number, lang: Lang = currentLang()): string {
  return cached(`c|${lang}`, () => new Intl.NumberFormat(LOCALE[lang], { maximumFractionDigits: 0 })).format(value);
}

/** 24-hour time in every language: "14:05". */
export function formatTime(ms: number, lang: Lang = currentLang()): string {
  return cached(
    `t|${lang}`,
    () => new Intl.DateTimeFormat(LOCALE[lang], { hour: "2-digit", minute: "2-digit", hourCycle: "h23" }),
  ).format(ms);
}

/** Day with the month abbreviated, so day and month never swap: "21 de dez.", "Dec 21", "21 dic"; the year only when it is not the current one. */
export function formatDate(ms: number, lang: Lang = currentLang(), now = Date.now()): string {
  const year = new Date(ms).getFullYear() !== new Date(now).getFullYear();
  return cached(
    `D|${lang}|${year}`,
    () =>
      new Intl.DateTimeFormat(LOCALE[lang], {
        day: "numeric",
        month: "short",
        ...(year ? { year: "numeric" as const } : {}),
      }),
  ).format(ms);
}

/** Date and time joined by the catalog: "21 de dez. às 14:05", "Dec 21 at 14:05", "21 dic a las 14:05". */
export function formatDateTime(ms: number, lang: Lang = currentLang(), now = Date.now()): string {
  const join = { pt: " às ", en: " at ", es: " a las " }[lang];
  return formatDate(ms, lang, now) + join + formatTime(ms, lang);
}
