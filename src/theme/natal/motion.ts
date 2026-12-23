import { useEffect, useState } from "react";

const REDUCED = "(prefers-reduced-motion: reduce)";

/** The system's "reduce motion" preference, live. */
export function useSystemReducedMotion(): boolean {
  const [reduced, setReduced] = useState(
    () => typeof matchMedia !== "undefined" && matchMedia(REDUCED).matches,
  );
  useEffect(() => {
    if (typeof matchMedia === "undefined") return;
    const query = matchMedia(REDUCED);
    const sync = () => setReduced(query.matches);
    sync();
    query.addEventListener("change", sync);
    return () => query.removeEventListener("change", sync);
  }, []);
  return reduced;
}

let liveQuery: MediaQueryList | null | undefined;

/**
 * The system's "reduce motion" right now, read live from one query: it holds as soon as the system
 * says so, before its change event (which a busy renderer can deliver late) and before React. The
 * frame loop checks it every frame, so the snow stops within one frame.
 */
export function systemReducedNow(): boolean {
  if (liveQuery === undefined) liveQuery = typeof matchMedia === "function" ? matchMedia(REDUCED) : null;
  return liveQuery !== null && liveQuery.matches;
}

/** Fading out when the theme is turned off (--dur-med), before unmounting. */
export const LEAVE_MS = 320;

/**
 * Keeps a layer mounted for LEAVE_MS after it is switched off, so it can fade out (instantly
 * with reduced motion). Returns whether to render and whether it is leaving.
 */
export function useLeaving(on: boolean, still: boolean): { mounted: boolean; leaving: boolean } {
  const [mounted, setMounted] = useState(on);
  useEffect(() => {
    if (on) {
      setMounted(true);
      return;
    }
    if (still) {
      setMounted(false);
      return;
    }
    const done = setTimeout(() => setMounted(false), LEAVE_MS);
    return () => clearTimeout(done);
  }, [on, still]);
  return { mounted: on || mounted, leaving: !on && mounted };
}
