import { useEffect, useState, useSyncExternalStore } from "react";
import { christmasAvailable } from "../theme/natal/availability";
import { useSettingsStore } from "../stores/settingsStore";
import { useLimiterStore } from "../stores/limiterStore";

const END = new Date(2027, 0, 3, 0, 0, 0).getTime();
const DAY = 86_400_000;

/**
 * Whether the Christmas theme may exist right now: checked at start, when the window
 * gets focus and by a timer aimed at the boundary (at most 24 h, then rescheduled). Crossing
 * midnight of 3 January removes it without a restart.
 */
export function useChristmasAvailable(): boolean {
  const [available, set] = useState(() => christmasAvailable(new Date()));
  useEffect(() => {
    let timer: ReturnType<typeof setTimeout>;
    const check = () => {
      const now = Date.now();
      set(christmasAvailable(new Date(now)));
      clearTimeout(timer);
      if (now < END) timer = setTimeout(check, Math.min(DAY, END - now + 50));
    };
    check();
    window.addEventListener("focus", check);
    return () => {
      clearTimeout(timer);
      window.removeEventListener("focus", check);
    };
  }, []);
  return available;
}

const onVisibility = (change: () => void) => {
  document.addEventListener("visibilitychange", change);
  return () => document.removeEventListener("visibilitychange", change);
};

/** The theme is on (setting and date) and whether its falling snow must stop. */
export function useChristmas() {
  const available = useChristmasAvailable();
  const setting = useSettingsStore((s) => s.settings.christmas_theme);
  const game = useLimiterStore((s) => s.gameMode.active);
  // Hidden or minimized window; the shader stops in the same cases.
  const hidden = useSyncExternalStore(onVisibility, () => document.hidden, () => false);
  return { available, on: available && setting !== false, paused: game || hidden };
}
