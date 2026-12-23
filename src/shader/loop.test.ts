import { afterEach, describe, expect, it, vi } from "vitest";
import { FramePacer, frameBudget, frameDue, frameStep, type FrameState } from "./OpArtCanvas";
import { AdaptiveQualityController } from "./quality";

afterEach(() => {
  vi.useRealTimers();
});

const base: FrameState = { frozen: false, minimized: false, hidden: false, due: true };

describe("shader frame loop", () => {
  it("stops while the window is minimized (WebView2 keeps document.hidden false)", () => {
    expect(frameStep({ ...base, minimized: true })).toBe("stop");
    expect(frameStep({ ...base, frozen: true, minimized: true })).toBe("freeze");
    expect(frameStep({ ...base, hidden: true })).toBe("wait");
    expect(frameStep({ ...base, due: false })).toBe("wait");
    expect(frameStep(base)).toBe("draw");
    // The first frame after a start or a wake is always due.
    expect(new FramePacer().isDue(1000, 50)).toBe(true);
  });

  it("draws nothing for 10 s minimized and draws again right after the restore", async () => {
    vi.useFakeTimers();
    const state = { minimized: false };
    let draws = 0;
    let running = false;
    const pacer = new FramePacer();
    // The same shape as the component: a 16 ms display clock, the step decides, "stop" ends it.
    const frame = () => {
      const now = Date.now();
      const step = frameStep({ ...base, minimized: state.minimized, due: pacer.isDue(now, 50) });
      if (step === "stop") {
        running = false;
        return;
      }
      if (step === "draw") {
        draws++;
        pacer.drew(now, 50);
      }
      setTimeout(frame, 16);
    };
    const wake = () => {
      if (!running && !state.minimized) {
        running = true;
        pacer.reset();
        frame();
      }
    };
    wake();
    await vi.advanceTimersByTimeAsync(1000);
    expect(draws).toBeGreaterThan(15);
    state.minimized = true;
    await vi.advanceTimersByTimeAsync(100);
    const before = draws;
    await vi.advanceTimersByTimeAsync(10_000);
    expect(draws).toBe(before);
    expect(vi.getTimerCount()).toBe(0);
    state.minimized = false;
    wake();
    expect(draws).toBe(before + 1);
  });
});

describe("frame pacing (owner's request: fluid as before P7)", () => {
  it("draws on every vsync while focused, still scene or downloading alike", () => {
    const q = new AdaptiveQualityController();
    expect(frameBudget(q, null)).toBe(0);
    // 144 Hz and 60 Hz displays: no frame is skipped.
    for (const vsync of [1000 / 144, 1000 / 60]) {
      const pacer = new FramePacer();
      pacer.drew(1000, 0);
      expect(pacer.isDue(1000 + vsync, frameBudget(q, null))).toBe(true);
    }
  });

  it("keeps the old reduction only after 30 s out of focus (15 fps)", () => {
    vi.useFakeTimers();
    const q = new AdaptiveQualityController();
    q.onBlur();
    vi.advanceTimersByTime(29_000);
    expect(frameBudget(q, null)).toBe(0);
    vi.advanceTimersByTime(2_000);
    expect(frameBudget(q, null)).toBeCloseTo(1000 / 15);
    const pacer = new FramePacer();
    pacer.drew(1000, frameBudget(q, null));
    expect(pacer.isDue(1000 + 1000 / 60, frameBudget(q, null))).toBe(false);
    q.onFocus();
    expect(frameBudget(q, null)).toBe(0);
  });
});

describe("background frame rate setting (display, 60 or 30)", () => {
  /**
   * A display at `hz` for `ms`, in the component's loop shape: each refresh brings its vsync
   * timestamp (moved by up to ±`jitter` ms; every `drop`-th one never arrives, a dropped frame),
   * the pacer and the step decide, a drawn frame is recorded. Returns the draw times from the start.
   */
  function run(
    hz: number,
    ms: number,
    fps: () => number | null,
    opts: { q?: AdaptiveQualityController; jitter?: number; drop?: number } = {},
  ) {
    const quality = opts.q ?? new AdaptiveQualityController();
    const vsync = 1000 / hz;
    const t0 = Date.now();
    const pacer = new FramePacer();
    const draws: number[] = [];
    let seed = 7;
    const noise = () => {
      seed = (seed * 1103515245 + 12345) % 2147483648;
      return ((seed / 2147483648) * 2 - 1) * (opts.jitter ?? 0);
    };
    let n = 0;
    const frame = () => {
      const now = t0 + n * vsync + noise();
      const budgetMs = frameBudget(quality, fps());
      if (opts.drop && n % opts.drop === opts.drop - 1) {
        // Dropped by the system: no callback for this refresh.
      } else if (frameStep({ ...base, due: pacer.isDue(now, budgetMs) }) === "draw") {
        draws.push(now - t0);
        pacer.drew(now, budgetMs);
      }
      n++;
      if (n * vsync < ms) setTimeout(frame, Math.max(0, Math.round(t0 + n * vsync) - Date.now()));
    };
    frame();
    vi.advanceTimersByTime(ms + 20);
    return draws;
  }
  /** Time between drawn frames, in refreshes of the display. */
  const gaps = (draws: number[], hz: number) => draws.slice(1).map((t, i) => Math.round((t - draws[i]) / (1000 / hz)));

  it("draws 144, 60 or 30 frames a second on a 144 Hz display, as set", () => {
    vi.useFakeTimers();
    expect(run(144, 1000, () => null).length).toBe(144);
    expect(run(144, 1000, () => 60).length).toBe(60);
    expect(run(144, 1000, () => 30).length).toBe(30);
    // Over 10 s the rate holds: no drift from vsyncs that are not a multiple of the cap.
    expect(run(144, 10_000, () => 60).length).toBe(600);
    expect(run(144, 10_000, () => 30).length).toBe(300);
  });

  it("holds 60 and 30 on other displays too (165, 240, 75 and 100 Hz)", () => {
    vi.useFakeTimers();
    for (const hz of [165, 240, 75, 100])
      for (const cap of [60, 30]) expect(run(hz, 10_000, () => cap).length, `${hz} Hz, ${cap}`).toBe(cap * 10);
  });

  it("spaces the capped frames evenly (2 or 3 vsyncs at 60, never a burst)", () => {
    vi.useFakeTimers();
    expect(new Set(gaps(run(144, 2000, () => 60), 144))).toEqual(new Set([2, 3]));
    // After a stall (a 300 ms hitch) it counts from that frame: no run of catch-up frames.
    expect(frameDue(1000, 1300, 1000 / 60)).toBe(1300);
    expect(frameDue(1000, 1015, 1000 / 60)).toBeCloseTo(1000 + 1000 / 60);
  });

  it("never catches up on a display just under a multiple of the cap (59.94 Hz at 30, 119.88 Hz at 60)", () => {
    vi.useFakeTimers();
    // A cap only limits: 29.97 fps at 59.94 Hz is right, an extra frame one refresh later is a stutter.
    for (const [hz, cap] of [
      [59.94, 30],
      [119.88, 60],
    ])
      for (const jitter of [0, 0.5]) {
        const draws = run(hz, 60_000, () => cap, { jitter });
        expect(new Set(gaps(draws, hz)), `${hz} Hz, ${cap}, ±${jitter} ms`).toEqual(new Set([2]));
        expect(draws.length).toBeGreaterThanOrEqual(Math.floor((hz / 2) * 60));
      }
  });

  it("draws every other refresh on displays a little under a multiple (57.9 or 58.5 Hz at 30, 116 Hz at 60)", () => {
    vi.useFakeTimers();
    // Averaging the cap there alternates 1 and 2 refreshes: a hitch every few frames. Every
    // second refresh is even, a few percent under the cap.
    for (const [hz, cap] of [
      [57.9, 30],
      [58.5, 30],
      [116, 60],
    ])
      for (const jitter of [0, 0.5])
        expect(new Set(gaps(run(hz, 20_000, () => cap, { jitter }), hz)), `${hz} Hz, ${cap}, ±${jitter} ms`).toEqual(new Set([2]));
  });

  it("estimates the refresh without sorting on every display frame", () => {
    const sorts = [vi.spyOn(Array.prototype, "sort"), vi.spyOn(Float64Array.prototype, "sort")];
    const pacer = new FramePacer();
    for (let n = 0; n < 800; n++) {
      const now = 1000 + n * (1000 / 144);
      if (pacer.isDue(now, 1000 / 60)) pacer.drew(now, 1000 / 60);
    }
    const calls = sorts.reduce((sum, spy) => sum + spy.mock.calls.length, 0);
    sorts.forEach((spy) => spy.mockRestore());
    expect(pacer.refreshMs()).toBeCloseTo(1000 / 144, 3);
    expect(calls).toBeLessThanOrEqual(800 / 8 + 1);
  });

  it("does not make up a dropped frame with an early one", () => {
    vi.useFakeTimers();
    // One refresh lost every ~7 s: the next frames keep at least the usual spacing.
    for (const [hz, cap] of [
      [144, 60],
      [144, 30],
      [165, 60],
      [100, 30],
    ]) {
      const floor = Math.floor(hz / cap);
      const shortest = Math.min(...gaps(run(hz, 60_000, () => cap, { drop: 1000 }), hz));
      expect(shortest, `${hz} Hz, ${cap}`).toBe(floor);
    }
  });

  it("follows the display for anything but 60 or 30", () => {
    const q = new AdaptiveQualityController();
    expect(frameBudget(q, 60)).toBeCloseTo(1000 / 60);
    expect(frameBudget(q, 30)).toBeCloseTo(1000 / 30);
    for (const odd of [null, undefined, 0, 144, 15, -1, Number.NaN, "60"] as unknown as number[])
      expect(frameBudget(q, odd)).toBe(0);
  });

  it("changes at the next refresh, without waiting for the old budget", () => {
    vi.useFakeTimers();
    let fps: number | null = 30;
    // Just after a drawn frame: at 30 the next one would come 4 refreshes later.
    const switchAt = 470;
    setTimeout(() => (fps = null), switchAt);
    const draws = run(144, 1000, () => fps);
    const before = draws.filter((t) => t < switchAt);
    const after = draws.filter((t) => t >= switchAt);
    expect(before.length).toBe(15);
    // From the first refresh after the switch, every refresh is drawn.
    expect(after[0] - switchAt).toBeLessThan(1000 / 144);
    expect(after.length).toBe(76);
  });

  it("keeps 15 fps after 30 s out of focus as one more cap: the lower rate wins", () => {
    vi.useFakeTimers();
    for (const fps of [null, 60, 30]) {
      const q = new AdaptiveQualityController();
      q.onBlur();
      vi.advanceTimersByTime(31_000);
      expect(run(144, 2000, () => fps, { q }).length).toBe(30);
    }
  });
});
