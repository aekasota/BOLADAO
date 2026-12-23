import { describe, expect, it } from "vitest";
import { MAX_WINDOW_SPEED, followWindow, forgetPosition, windowTrack } from "./track";

const DT = 1 / 30;

/** Runs `frames` frames with the two sources at screen(t) and moved(t) (NaN: never reported). */
function run(frames: number, screen: (t: number) => [number, number], moved: (t: number) => [number, number], each?: (vx: number, vy: number) => void) {
  const tr = windowTrack();
  for (let i = 0; i < frames; i++) {
    const t = i * DT;
    const [sx, sy] = screen(t);
    const [mx, my] = moved(t);
    followWindow(tr, sx, sy, mx, my, DT);
    each?.(tr.vx, tr.vy);
  }
  return tr;
}

const none = (): [number, number] => [Number.NaN, Number.NaN];

describe("the window's velocity", () => {
  it("is zero for a window at rest, whatever the two sources say about where it is", () => {
    // onMoved/dpr against screenX: equal, rounded, an invisible border, another monitor's scale.
    for (const off of [0, 0.8, 8, -640]) {
      let worst = 0;
      run(300, () => [1986.7, 300], () => [1986.7 + off, 300 + off / 2], (vx, vy) => (worst = Math.max(worst, Math.abs(vx), Math.abs(vy))));
      expect(worst).toBe(0);
    }
    // And with only one of them.
    let worst = 0;
    run(300, () => [100, 100], none, (vx, vy) => (worst = Math.max(worst, Math.abs(vx), Math.abs(vy))));
    expect(worst).toBe(0);
  });

  it("follows a native drag from onMoved when screenX stays frozen, even off by a monitor's scale", () => {
    const tr = run(
      30,
      () => [100, 100],
      (t) => [100 - 640 + 600 * t, 100 - 640],
    );
    expect(tr.vx).toBeCloseTo(600, 0);
    expect(Math.abs(tr.vy)).toBeLessThan(1);
  });

  it("counts a move once when both sources report it, and follows screenX alone outside Tauri", () => {
    const both = run(
      30,
      (t) => [100 + 600 * t, 100 - 300 * t],
      (t) => [100 + 600 * t + 5, 100 - 300 * t],
    );
    expect(both.vx).toBeCloseTo(600, 0);
    expect(both.vy).toBeCloseTo(-300, 0);
    const alone = run(30, (t) => [100 + 600 * t, 100 - 300 * t], none);
    expect(alone.vx).toBeCloseTo(600, 0);
    expect(alone.vy).toBeCloseTo(-300, 0);
  });

  it("keeps the velocity steady when screenX lags behind onMoved, instead of swinging or counting twice", () => {
    // screenX updates on even frames only; onMoved (another origin) on every frame.
    let lo = Infinity;
    const tr = run(
      60,
      (t) => {
        const i = Math.round(t / DT);
        return [100 + 600 * (i - (i % 2)) * DT, 0];
      },
      (t) => [-540 + 600 * t, 0],
      (vx) => (lo = Math.min(lo, vx)),
    );
    expect(lo).toBeGreaterThanOrEqual(0);
    expect(tr.vx).toBeCloseTo(600, 0);
  });

  it("measures the right speed when onMoved reports less often than the frames, with no ripple", () => {
    // screenX follows the drag every frame; onMoved reports every 1, 2 or 3 frames. Speeds up to a
    // fast drag, whose reports every 2 or 3 frames are well past 150 px each.
    for (const speed of [600, 2600]) {
      for (const every of [1, 2, 3]) {
        const tr = windowTrack();
        let x = 400;
        let reported = x;
        let sum = 0;
        let n = 0;
        let lo = Infinity;
        let hi = -Infinity;
        for (let i = 0; i < 60; i++) {
          x += speed * DT;
          if (i % every === 0) reported = x;
          followWindow(tr, x, 100, reported, 100, DT);
          // Steady part: after the smoothing has caught up.
          if (i >= 15) {
            sum += tr.vx;
            n++;
            lo = Math.min(lo, tr.vx);
            hi = Math.max(hi, tr.vx);
          }
        }
        const mean = sum / n;
        expect(Math.abs(mean - speed) / speed).toBeLessThan(0.1);
        // No ripple: a ripple would stir the globe's eddies like a shake.
        expect((hi - lo) / speed).toBeLessThan(0.1);
        expect(Math.abs(tr.vy)).toBeLessThan(1);
      }
    }
  });

  it("never measures more than the drag when it starts abruptly after a stop, with sparse reports", () => {
    // From rest straight to full speed, and a hand that moves, stops and moves back, with onMoved
    // every 1, 2 or 3 frames at every phase: the first report after a stop covers several frames.
    for (const speed of [600, 1300, 1600, 2000]) {
      for (const every of [1, 2, 3]) {
        for (let phase = 0; phase < every; phase++) {
          for (const stopAndGo of [false, true]) {
            const tr = windowTrack();
            let x = 400;
            let reported = x;
            let peak = 0;
            for (let i = 0; i < 150; i++) {
              const moving = stopAndGo ? Math.floor(i / 15) % 2 === 1 : i >= 10 && i < 40;
              const dir = stopAndGo && Math.floor(i / 30) % 2 === 1 ? -1 : 1;
              x += (moving ? dir * speed : 0) * DT;
              if ((i + phase) % every === 0) reported = x;
              followWindow(tr, x, 100, reported, 100, DT);
              peak = Math.max(peak, Math.abs(tr.vx));
            }
            expect(peak / speed).toBeLessThanOrEqual(1.1);
            // And it still sees the drag.
            expect(peak / speed).toBeGreaterThan(0.6);
          }
        }
      }
    }
  });

  it("stops measuring a speed soon after the reports stop", () => {
    const tr = windowTrack();
    let x = 400;
    for (let i = 0; i < 30; i++) {
      x += 20;
      followWindow(tr, x, 100, i % 3 === 0 ? x : x - (i % 3) * 20, 100, DT);
    }
    expect(tr.vx).toBeGreaterThan(500);
    for (let i = 0; i < 15; i++) followWindow(tr, x, 100, x, 100, DT);
    expect(Math.abs(tr.vx)).toBeLessThan(10);
  });

  it("ignores a jump (maximize, a snap, another monitor): it is not a drag", () => {
    let worst = 0;
    run(
      60,
      (t) => (t < 10 * DT ? [400, 200] : [0, 0]),
      none,
      (vx, vy) => (worst = Math.max(worst, Math.hypot(vx, vy))),
    );
    expect(worst).toBe(0);
    // MAX_WINDOW_SPEED is the line: 150 px in one frame at 30 fps.
    expect(MAX_WINDOW_SPEED * DT).toBeCloseTo(150, 0);
  });

  it("forgets where the window was, so the next frame after a resize jump starts afresh", () => {
    const tr = windowTrack();
    followWindow(tr, 400, 200, Number.NaN, Number.NaN, DT);
    followWindow(tr, 410, 200, Number.NaN, Number.NaN, DT);
    const v = tr.vx;
    forgetPosition(tr);
    // 100 px away: below the jump line, but it was a resize, not a drag.
    followWindow(tr, 510, 200, Number.NaN, Number.NaN, DT);
    expect(tr.vx).toBeLessThan(v);
    expect(Number.isNaN(tr.sx)).toBe(false);
  });

  it("moves nothing in a frame of zero seconds", () => {
    const tr = windowTrack();
    followWindow(tr, 0, 0, Number.NaN, Number.NaN, DT);
    followWindow(tr, 50, 0, Number.NaN, Number.NaN, 0);
    expect(tr.vx).toBe(0);
  });
});
