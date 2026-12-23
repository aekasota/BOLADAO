// The window's velocity for the snow globe. Two sources report where the window
// is: screenX/screenY (CSS px, read every frame) and Tauri's onMoved (physical px / devicePixelRatio,
// whenever it fires; WebView2 may keep screenX frozen during a native drag), and they need not
// agree on the origin (a monitor at another scale, an invisible border) nor on when they update.
// So only one source is used: onMoved, the system's report, once it has reported at all, and
// screenX before that or outside Tauri; it is only ever compared with its own last value. The
// speed is the move over the time since that source last changed, held between sparse reports, so
// it neither ripples nor adds up, and the first move after a stop errs low; a move faster than
// MAX_WINDOW_SPEED is a jump (maximize, a snap, another monitor), not a drag. Pure, no allocation.

/** Velocity smoothing (s). */
export const SPEED_TAU = 0.08;
/** Fastest believable drag (px/s): 150 px in one frame at 30 fps. */
export const MAX_WINDOW_SPEED = 4500;
/** Without a change for this long (s, or 2.5 frames if longer) the window has stopped, and its next
 *  move starts afresh. */
export const STALE_S = 0.15;

export type WindowTrack = {
  /** Last screenX/screenY and last onMoved position (NaN: not known). */
  sx: number;
  sy: number;
  mx: number;
  my: number;
  /** Seconds since the source in use last changed, and the speed of that change (px/s). */
  since: number;
  rx: number;
  ry: number;
  /** Smoothed velocity (px/s). */
  vx: number;
  vy: number;
};

export function windowTrack(): WindowTrack {
  return { sx: Number.NaN, sy: Number.NaN, mx: Number.NaN, my: Number.NaN, since: 0, rx: 0, ry: 0, vx: 0, vy: 0 };
}

/** After a jump the window did not make by moving (a resize, maximize, snap): start afresh. */
export function forgetPosition(tr: WindowTrack): void {
  tr.sx = tr.sy = tr.mx = tr.my = Number.NaN;
  tr.rx = tr.ry = 0;
  tr.since = 0;
}

/**
 * One frame of `dt` seconds with the window at (screenX, screenY) and onMoved's last report
 * (movedX, movedY), NaN when there is none.
 */
export function followWindow(tr: WindowTrack, screenX: number, screenY: number, movedX: number, movedY: number, dt: number): void {
  const moved = Number.isFinite(movedX) && Number.isFinite(movedY);
  const dx = moved ? movedX - tr.mx : screenX - tr.sx;
  const dy = moved ? movedY - tr.my : screenY - tr.sy;
  tr.sx = screenX;
  tr.sy = screenY;
  tr.mx = movedX;
  tr.my = movedY;
  if (!(dt > 0)) return;
  tr.since += dt;
  const stale = Math.max(STALE_S, 2.5 * dt);
  if (!Number.isFinite(dx) || !Number.isFinite(dy)) {
    // Nothing to compare with yet (the first report, after forgetPosition): measure from here.
    tr.since = 0;
  } else if (dx !== 0 || dy !== 0) {
    // While moving: over the time since the last change. The first move after a stop may cover
    // several frames of a sparse source, never more than `stale` (sparser reports count as stops):
    // over `stale` it errs low, never high. A jump is judged on one frame, strictly.
    const stopped = tr.since > stale;
    const span = stopped ? stale : tr.since;
    if (Math.hypot(dx, dy) > MAX_WINDOW_SPEED * (stopped ? dt : span)) {
      tr.rx = tr.ry = 0;
    } else {
      tr.rx = dx / span;
      tr.ry = dy / span;
    }
    tr.since = 0;
  } else if (tr.since > stale) {
    tr.rx = tr.ry = 0;
  }
  const k = 1 - Math.exp(-dt / SPEED_TAU);
  tr.vx += (tr.rx - tr.vx) * k;
  tr.vy += (tr.ry - tr.vy) * k;
}
