/** A text in the app language from its three versions: w("Baixar", "Download", "Descargar"). */
export const words = (lang: string) => (pt: string, en: string, es: string) =>
  lang === "en" ? en : lang === "es" ? es : pt;
