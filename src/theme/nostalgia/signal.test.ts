import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { calmSound, clockText, createDeck, createMeter, isTurn, levelAt, listen, pitchBins, POINTS, risingZero } from "./signal";
import { VISUALS } from "./visuals";

const RATE = 48000,
  FFT = 4096;
const DT = 1 / 60;

/** An analyser that hears one tone: its bin at `level`, and a sine of `height`. */
function tone(hz: number, level: number, height = 0.5) {
  return {
    frequencyBinCount: FFT / 2,
    fftSize: FFT,
    getByteFrequencyData: (out: Uint8Array) => {
      out.fill(0);
      const bin = Math.round(hz / (RATE / FFT));
      out[bin] = level;
      out[bin - 1] = out[bin + 1] = level * 0.6;
    },
    getFloatTimeDomainData: (out: Float32Array) => out.forEach((_, i) => (out[i] = height * Math.sin((2 * Math.PI * hz * i) / RATE + 1))),
  };
}
const row = (data: Float32Array, n: number) => [...data.slice(n * POINTS, (n + 1) * POINTS)];
const top = (values: number[]) => values.indexOf(Math.max(...values));

describe("levels", () => {
  it("walks up the pitches in even steps, inside the spectrum", () => {
    const at = pitchBins(POINTS + 1, FFT / 2, RATE);
    expect(at[0]).toBeCloseTo(42 / (RATE / FFT), 3);
    for (let i = 1; i < at.length; i++) expect(at[i]).toBeGreaterThan(at[i - 1]);
    expect(at[POINTS]).toBeLessThanOrEqual(FFT / 2 - 1);
    expect(at[100] / at[90]).toBeCloseTo(at[200] / at[190], 3);
  });

  it("stays inside the spectrum of a low sample rate", () => {
    expect(Math.max(...pitchBins(POINTS + 1, 1024, 16000))).toBe(1023);
  });

  it("reads between close bins and takes the strongest of far ones", () => {
    const spectrum = [0, 255, 0, 51, 204, 0];
    expect(levelAt(spectrum, 0.5, 0.9)).toBeCloseTo(0.5);
    expect(levelAt(spectrum, 5, 5.5)).toBe(0);
    expect(levelAt(spectrum, 2, 5)).toBeCloseTo(0.8);
  });

  it("starts the wave where it rises through zero", () => {
    expect(risingZero([0.4, -0.2, -0.1, 0.3, 0.5], 5)).toBe(3);
    expect(risingZero([0, 0, 0], 3)).toBe(0);
  });
});

describe("meter", () => {
  it("puts a tone in its own place", () => {
    const low = createMeter(),
      high = createMeter();
    for (let i = 0; i < 30; i++) {
      low.read(tone(110, 220), DT, RATE);
      high.read(tone(3520, 220), DT, RATE);
    }
    const place = (hz: number) => (Math.log(hz / 42) / Math.log(13000 / 42)) * POINTS;
    expect(Math.abs(top(row(low.sound.data, 0)) - place(110))).toBeLessThan(12);
    expect(Math.abs(top(row(high.sound.data, 0)) - place(3520))).toBeLessThan(4);
    expect(low.sound.bass).toBeGreaterThan(high.sound.bass);
  });

  it("fills the picture with a quiet song too", () => {
    const run = (level: number, height: number) => {
      const meter = createMeter();
      for (let i = 0; i < 900; i++) meter.read(tone(440, level, height), DT, RATE);
      return [Math.max(...row(meter.sound.data, 0)), Math.max(...row(meter.sound.data, 1))];
    };
    const loud = run(250, 0.9),
      quiet = run(130, 0.12);
    expect(quiet[0]).toBeGreaterThan(loud[0] * 0.8);
    expect(quiet[1]).toBeGreaterThan(loud[1] * 0.8);
    for (const value of [...loud, ...quiet]) expect(value).toBeLessThanOrEqual(1);
  });

  it("holds a peak, then lets it fall to the level", () => {
    const meter = createMeter();
    for (let i = 0; i < 20; i++) meter.read(tone(440, 240), DT, RATE);
    const at = top(row(meter.sound.data, 0)),
      peak = () => meter.sound.data[2 * POINTS + at],
      full = peak();
    for (let i = 0; i < 12; i++) meter.read(tone(4000, 1), DT, RATE);
    expect(peak()).toBe(full);
    for (let i = 0; i < 30; i++) meter.read(tone(4000, 1), DT, RATE);
    expect(peak()).toBeLessThan(full);
    for (let i = 0; i < 200; i++) meter.read(tone(4000, 1), DT, RATE);
    expect(peak()).toBeCloseTo(meter.sound.data[at], 2);
  });

  it("marks a kick once, and forgets it", () => {
    const meter = createMeter();
    for (let i = 0; i < 40; i++) meter.read(tone(4000, 200), DT, RATE);
    expect(meter.sound.beat).toBeLessThan(0.1);
    let kicks = 0;
    const kick = { ...tone(60, 250), getByteFrequencyData: (out: Uint8Array) => out.fill(0).fill(250, 3, 12) };
    for (let i = 0; i < 10; i++) kicks += meter.read(kick, DT, RATE).beat === 1 ? 1 : 0;
    expect(kicks).toBe(1);
    for (let i = 0; i < 60; i++) meter.read(tone(4000, 200), DT, RATE);
    expect(meter.sound.beat).toBeLessThan(0.02);
  });

  it("goes quiet after a pause and says when the drawing can stop", () => {
    const meter = createMeter();
    for (let i = 0; i < 60; i++) meter.read(tone(220, 230), DT, RATE);
    expect(meter.sound.life).toBe(1);
    let frames = 0;
    while (meter.read(null, DT).life > 0 && frames < 1000) frames++;
    expect(frames * DT).toBeGreaterThan(1.5);
    expect(frames * DT).toBeLessThan(3);
    expect(Math.max(...row(meter.sound.data, 0))).toBe(0);
    expect(Math.max(...row(meter.sound.data, 1).map(Math.abs))).toBeLessThan(0.01);
  });

  it("has a calm sound for still pictures, inside the scale", () => {
    const { data, life } = calmSound(0);
    expect(life).toBe(0);
    for (const value of data) expect(Math.abs(value)).toBeLessThanOrEqual(1);
  });
});

describe("random", () => {
  it("shows every picture before repeating one, and never the same twice in a row", () => {
    let seed = 7;
    const random = () => (seed = (seed * 16807) % 2147483647) / 2147483647;
    const next = createDeck(VISUALS, random);
    let last = next();
    const seen = [last];
    for (let i = 1; i < VISUALS.length * 40; i++) {
      const id = next(last);
      expect(id).not.toBe(last);
      seen.push((last = id));
    }
    expect(new Set(seen.slice(0, VISUALS.length)).size).toBe(VISUALS.length);
    for (const id of VISUALS) expect(seen.filter((other) => other === id).length).toBeGreaterThan(30);
  });

  it("changes on a kick after its time, or soon after without one", () => {
    expect(isTurn(10, 1)).toBe(false);
    expect(isTurn(23, 0.2)).toBe(false);
    expect(isTurn(23, 1)).toBe(true);
    expect(isTurn(28, 0)).toBe(true);
  });
});

it("writes the clock like a player of the time", () => {
  expect([0, 5.9, 65, 3725, NaN, -2].map(clockText)).toEqual(["00:00", "00:05", "01:05", "1:02:05", "00:00", "00:00"]);
});

describe("listen", () => {
  class Context extends EventTarget {
    state = "suspended";
    destination = {};
    made = 0;
    suspend = vi.fn(async () => void (this.state = "suspended"));
    resume = vi.fn(async () => void (this.state = "running"));
    createMediaElementSource() {
      this.made++;
      return { connect: vi.fn() };
    }
    createAnalyser() {
      return {};
    }
  }
  const contexts: Context[] = [];
  const player = (paused = false) => Object.assign(new EventTarget(), { paused }) as unknown as HTMLMediaElement & { paused: boolean };
  const activation = { hasBeenActive: true };
  let tap: typeof listen;

  beforeEach(async () => {
    vi.useFakeTimers();
    contexts.length = 0;
    activation.hasBeenActive = true;
    vi.stubGlobal("navigator", { userActivation: activation });
    vi.stubGlobal(
      "AudioContext",
      class extends Context {
        constructor() {
          super();
          contexts.push(this);
        }
      },
    );
    vi.resetModules();
    tap = (await import("./signal")).listen;
  });
  afterEach(() => {
    vi.useRealTimers();
    vi.unstubAllGlobals();
  });

  it("leaves the song alone until the page had a click", () => {
    activation.hasBeenActive = false;
    expect(tap(player())).toBeNull();
    expect(contexts).toHaveLength(0);
  });

  it("taps each player once and shares the context", () => {
    const a = player(),
      b = player();
    expect(tap(a)).toBe(tap(a));
    expect(tap(b)).not.toBe(tap(a));
    expect(contexts).toHaveLength(1);
    expect(contexts[0].made).toBe(2);
    expect(contexts[0].state).toBe("running");
  });

  it("rests a little after the last pause and wakes on play", () => {
    const a = player(),
      b = player();
    tap(a);
    tap(b);
    a.dispatchEvent(new Event("pause"));
    vi.advanceTimersByTime(10000);
    expect(contexts[0].suspend).not.toHaveBeenCalled();
    b.dispatchEvent(new Event("pause"));
    vi.advanceTimersByTime(1000);
    expect(contexts[0].suspend).not.toHaveBeenCalled();
    vi.advanceTimersByTime(5000);
    expect(contexts[0].state).toBe("suspended");
    a.dispatchEvent(new Event("play"));
    expect(contexts[0].state).toBe("running");
    a.dispatchEvent(new Event("pause"));
    vi.advanceTimersByTime(1000);
    a.dispatchEvent(new Event("play"));
    vi.advanceTimersByTime(10000);
    expect(contexts[0].state).toBe("running");
  });

  it("wakes the context again when the output device goes away during a song", () => {
    tap(player());
    contexts[0].state = "suspended";
    contexts[0].dispatchEvent(new Event("statechange"));
    vi.advanceTimersByTime(500);
    expect(contexts[0].state).toBe("running");
  });
});
