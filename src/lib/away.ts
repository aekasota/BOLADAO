import { useEffect, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { isTauriRuntime } from "./ipc";

// Shared by everything that must stop while the window is minimized or in the tray (the Op-Art
// shader, the Christmas layer, the visualizer): WebView2 keeps rendering such a window as if it
// were on screen.

/** Second look after an event: on Windows the focus leaves before the window turns iconic. */
export const RECHECK_MS = 300;
/** While the window is not minimized, ask again this often. */
export const POLL_MS = 2000;

type Unlisten = () => void;
/** The part of Tauri's window this needs (and a test can fake). */
export type WindowLike = {
  isMinimized(): Promise<boolean>;
  isVisible(): Promise<boolean>;
  onResized(handler: () => void): Promise<Unlisten>;
  onMoved(handler: () => void): Promise<Unlisten>;
  onFocusChanged(handler: () => void): Promise<Unlisten>;
};

/**
 * Reports whether the window is minimized or hidden in the tray, asked of Tauri itself: WebView2
 * keeps `document.hidden` false for both. Asked at start and on every resize,
 * move (Windows parks a minimized window far away), focus change and visibility change, with a
 * second look RECHECK_MS later. It also asks every POLL_MS, focused or not: a window can go to the
 * tray, or minimize, and send no event. Nothing runs while minimized: a restore always resizes,
 * moves or focuses the window; one that comes back from the tray may do none of it, so there it
 * goes on asking. Calls `report` with the first answer and then on every change.
 */
export function watchMinimized(win: WindowLike, report: (away: boolean) => void): () => void {
  let alive = true;
  let known: boolean | null = null;
  let recheck: ReturnType<typeof setTimeout> | undefined;
  let poll: ReturnType<typeof setTimeout> | undefined;
  const offs: Unlisten[] = [];

  const ask = () => {
    Promise.all([win.isMinimized(), win.isVisible()]).then(
      ([minimized, visible]) => {
        if (!alive) return;
        const away = minimized || !visible;
        if (away !== known) {
          known = away;
          report(away);
        }
        clearTimeout(poll);
        poll = minimized ? undefined : setTimeout(ask, POLL_MS);
      },
      () => undefined,
    );
  };
  const event = () => {
    if (!alive) return;
    ask();
    clearTimeout(recheck);
    recheck = setTimeout(ask, RECHECK_MS);
  };
  const keep = (off: Unlisten) => (alive ? offs.push(off) : off());

  ask();
  win.onResized(event).then(keep, () => undefined);
  win.onMoved(event).then(keep, () => undefined);
  win.onFocusChanged(event).then(keep, () => undefined);
  if (typeof document !== "undefined") document.addEventListener("visibilitychange", event);

  return () => {
    alive = false;
    clearTimeout(recheck);
    clearTimeout(poll);
    offs.forEach((off) => off());
    if (typeof document !== "undefined") document.removeEventListener("visibilitychange", event);
  };
}

/** Whether the app window is minimized or in the tray (always false outside Tauri). */
export function useWindowMinimized(): boolean {
  const [minimized, setMinimized] = useState(false);
  useEffect(() => {
    if (!isTauriRuntime()) return;
    return watchMinimized(getCurrentWindow(), setMinimized);
  }, []);
  return minimized;
}
