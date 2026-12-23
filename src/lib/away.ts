import { useEffect, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { isTauriRuntime } from "./ipc";

// Shared by everything that must stop while the window is minimized (the Op-Art shader, the
// Christmas layer): WebView2 keeps rendering a minimized window as if it were visible.

/** Second look after an event: on Windows the focus leaves before the window turns iconic. */
export const RECHECK_MS = 300;
/** While the window is out of focus (and not known minimized), ask again this often. */
export const UNFOCUSED_POLL_MS = 2000;

type Unlisten = () => void;
/** The part of Tauri's window this needs (and a test can fake). */
export type WindowLike = {
  isMinimized(): Promise<boolean>;
  onResized(handler: () => void): Promise<Unlisten>;
  onMoved(handler: () => void): Promise<Unlisten>;
  onFocusChanged(handler: (event: { payload: boolean }) => void): Promise<Unlisten>;
};

/**
 * Reports whether the window is minimized, asked of Tauri itself: WebView2 keeps
 * `document.hidden` false for a minimized window. Asked at start and on every resize,
 * move (Windows parks a minimized window far away), focus change and visibility change, with a
 * second look RECHECK_MS later; while out of focus it also asks every UNFOCUSED_POLL_MS, in case
 * a minimize sent no event. Nothing runs while minimized: a restore always resizes, moves or
 * focuses the window. Calls `report` with the first answer and then on every change.
 */
export function watchMinimized(win: WindowLike, report: (minimized: boolean) => void): () => void {
  let alive = true;
  let known: boolean | null = null;
  let focused = typeof document === "undefined" || document.hasFocus();
  let recheck: ReturnType<typeof setTimeout> | undefined;
  let poll: ReturnType<typeof setTimeout> | undefined;
  const offs: Unlisten[] = [];

  const ask = () => {
    win.isMinimized().then(
      (minimized) => {
        if (!alive) return;
        if (minimized !== known) {
          known = minimized;
          report(minimized);
        }
        clearTimeout(poll);
        poll = !minimized && !focused ? setTimeout(ask, UNFOCUSED_POLL_MS) : undefined;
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
  win
    .onFocusChanged(({ payload }) => {
      focused = payload;
      event();
    })
    .then(keep, () => undefined);
  if (typeof document !== "undefined") document.addEventListener("visibilitychange", event);

  return () => {
    alive = false;
    clearTimeout(recheck);
    clearTimeout(poll);
    offs.forEach((off) => off());
    if (typeof document !== "undefined") document.removeEventListener("visibilitychange", event);
  };
}

/** Whether the app window is minimized (always false outside Tauri). */
export function useWindowMinimized(): boolean {
  const [minimized, setMinimized] = useState(false);
  useEffect(() => {
    if (!isTauriRuntime()) return;
    return watchMinimized(getCurrentWindow(), setMinimized);
  }, []);
  return minimized;
}
