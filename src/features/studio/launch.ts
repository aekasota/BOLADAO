import { open } from "@tauri-apps/plugin-dialog";
import { currentLang } from "../../i18n";

/**
 * Opening the Workshop from any screen, without loading it. Light on purpose: the editor itself
 * is a separate chunk that loads the first time it opens.
 */

/** Opens the Workshop with these files (or the file picker, without files). */
export const STUDIO_OPEN = "boladao-studio";
/** Adds files to the Workshop that is already open. */
export const STUDIO_ADD = "boladao-studio-add";
/** `detail` of both events: the file paths. */
export type StudioEvent = CustomEvent<string[] | undefined>;

export function launchStudio(paths?: string[]) {
  window.dispatchEvent(new CustomEvent(STUDIO_OPEN, { detail: paths }));
}
export function addToStudio(paths: string[]) {
  window.dispatchEvent(new CustomEvent(STUDIO_ADD, { detail: paths }));
}

const extensions =
  "mp4 mov mkv webm avi m4v mpg mpeg ts m2ts flv ogg oga ogv mka m4a mp3 flac opus wav aif aiff aac alac wma weba".split(
    " ",
  );
/** Whether the Workshop opens this file (by its extension). */
export const editable = (path: string) => extensions.includes((path.split(".").pop() ?? "").toLowerCase());
/** The system file picker, filtered to audio and video. */
export const pick = async () => {
  const picked = await open({
    multiple: true,
    filters: [
      {
        name: { pt: "Áudio e vídeo", en: "Audio and video", es: "Audio y video" }[currentLang()],
        extensions,
      },
    ],
  });
  return Array.isArray(picked) ? picked : typeof picked === "string" ? [picked] : null;
};
