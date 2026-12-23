import { useCallback, useEffect, useLayoutEffect, useState } from "react";
import { reducesMotionNow } from "../../app/motion";
import { useAppStore } from "../../stores/appStore";
import { DEFS } from "./icons/defs";
import { play, useThemeSounds } from "./sounds";
import { Splash } from "./Splash";
import { Wallpaper } from "./Wallpaper";

/** Set by the backend before the page loads, and only when the app opens in this theme. False: no motion. */
const opened = (window as { __BOLADAO_NOSTALGIA__?: boolean }).__BOLADAO_NOSTALGIA__;
/**
 * True while the app is opening. A click would not tell: WebKit counts every script Tauri runs in
 * the page as one, before this file loads.
 */
let opening = !document.hidden && opened !== undefined;

/** What the Nostalgia theme adds to the window, behind everything else. Loaded only while it is on. */
export function Nostalgia() {
  // The backend answers for "reduce motion" too: the settings may not be here yet.
  const [splash, setSplash] = useState(() => opening && !reducesMotionNow() && opened !== false);
  const end = useCallback(() => setSplash(false), []);
  // The start-up screen is here now: the plain black cover (base.css) goes.
  useLayoutEffect(() => document.documentElement.removeAttribute("data-nos-opening"), []);
  useThemeSounds();
  // A link held over the window: the address field lights up (download.css).
  const dropping = useAppStore((s) => s.dragOverActive);
  useEffect(() => {
    if (!dropping) return;
    document.documentElement.setAttribute("data-nos-drop", "");
    return () => document.documentElement.removeAttribute("data-nos-drop");
  }, [dropping]);
  useEffect(() => {
    if (splash || !opening) return;
    opening = false;
    void play("startup");
  }, [splash]);

  return (
    <>
      <svg width="0" height="0" style={{ position: "absolute" }} aria-hidden="true">
        <defs dangerouslySetInnerHTML={{ __html: DEFS }} />
      </svg>
      <Wallpaper />
      {splash && <Splash onEnd={end} />}
    </>
  );
}
