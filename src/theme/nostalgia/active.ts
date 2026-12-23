import { useSyncExternalStore } from "react";

/** One icon of the theme. Colour drawings use a 32 grid; glyphs use a 16 grid and `currentColor`. */
export interface Drawing {
  svg: string;
  /** A simpler version for 20 px or less. */
  small?: string;
  glyph?: boolean;
}

let on = false;
let drawings: Record<string, Drawing> | null = null;
const listeners = new Set<() => void>();
const tell = () => listeners.forEach((listener) => listener());
const subscribe = (listener: () => void) => {
  listeners.add(listener);
  return () => void listeners.delete(listener);
};

/** Called where the theme is applied to the page. The drawings load the first time it turns on. */
export function setNostalgia(next: boolean) {
  if (next === on) return;
  on = next;
  tell();
  if (next && !drawings)
    void import("./icons").then((m) => {
      drawings = m.DRAWINGS;
      tell();
    });
}

export const useNostalgia = () => useSyncExternalStore(subscribe, () => on, () => false);
export const useDrawings = () => useSyncExternalStore(subscribe, () => (on ? drawings : null), () => null);
