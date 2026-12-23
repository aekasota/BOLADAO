import { useSyncExternalStore } from "react";
import { useSettingsStore } from "../stores/settingsStore";

// Motion is reduced by the app setting OR by the system preference.
const query = () =>
  typeof window !== "undefined" && typeof window.matchMedia === "function"
    ? window.matchMedia("(prefers-reduced-motion: reduce)")
    : null;

export const systemReducesMotion = () => !!query()?.matches;

function subscribe(change: () => void) {
  const q = query();
  q?.addEventListener("change", change);
  return () => q?.removeEventListener("change", change);
}

export function useReduceMotion(): boolean {
  const setting = useSettingsStore((s) => s.settings.reduce_motion);
  const system = useSyncExternalStore(subscribe, systemReducesMotion, () => false);
  return setting || system;
}

/** The same answer outside rendering (event handlers, timers). */
export const reducesMotionNow = () => useSettingsStore.getState().settings.reduce_motion || systemReducesMotion();
