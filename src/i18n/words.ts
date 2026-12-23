import { Lang, useLang } from "./index";

/** One text in the three app languages, picked by the current one: `w("Salvar", "Save", "Guardar")`. */
export type Words = (pt: string, en: string, es: string) => string;

export const words =
  (lang: Lang): Words =>
  (pt, en, es) =>
    lang === "en" ? en : lang === "es" ? es : pt;

/** The `w(pt, en, es)` picker for the app language, for screens and components. */
export function useWords(): Words {
  return words(useLang());
}
