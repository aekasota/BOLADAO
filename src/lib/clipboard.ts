import { PLATFORM } from "./platform";

/**
 * Copies a text the backend still has to answer. The WebKit of macOS 13 and older lets a page write
 * only during the click itself, so there the clipboard gets the promise and waits for it.
 */
export async function copyFrom(text: Promise<string>): Promise<void> {
  if (PLATFORM === "macos") await navigator.clipboard.write([new ClipboardItem({ "text/plain": text })]);
  else await navigator.clipboard.writeText(await text);
}
