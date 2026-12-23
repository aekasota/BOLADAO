/** The sound of a player for the visualizer: the tap, what is read from it, and which picture comes next. */

const REST_MS = 4000;
const taps = new WeakMap<HTMLMediaElement, AnalyserNode>();
const sounding = new Set<HTMLMediaElement>();
let context: AudioContext | undefined;
let rest: ReturnType<typeof setTimeout> | undefined;

function wake() {
  clearTimeout(rest);
  if (context && context.state !== "running") context.resume().catch(() => {});
}

function settle() {
  clearTimeout(rest);
  rest = setTimeout(() => {
    if (!sounding.size) context?.suspend().catch(() => {});
  }, REST_MS);
}

function open() {
  const made = new AudioContext({ latencyHint: "playback" });
  // A lost output device suspends the context, and the song would go on in silence.
  made.addEventListener("statechange", () => {
    if (sounding.size && made.state !== "running") setTimeout(wake, 400);
  });
  return made;
}

/**
 * The analyser of a player, tapped the first time. Call it from its `play` event. From then on the
 * element sounds only through the context, so the context follows the element, not the visualizer:
 * it wakes on `play` and rests a little after the last pause. Null while the page had no click yet,
 * because the context would not start and the song would be silent.
 */
export function listen(media: HTMLMediaElement): AnalyserNode | null {
  let analyser = taps.get(media);
  if (analyser) return analyser;
  if (navigator.userActivation && !navigator.userActivation.hasBeenActive) return null;
  try {
    context ??= open();
    const source = context.createMediaElementSource(media);
    analyser = context.createAnalyser();
    tune(analyser);
    source.connect(context.destination);
    source.connect(analyser);
  } catch {
    return null;
  }
  taps.set(media, analyser);
  const on = () => {
    sounding.add(media);
    wake();
  };
  const off = () => {
    sounding.delete(media);
    settle();
  };
  media.addEventListener("play", on);
  for (const name of ["pause", "ended", "emptied", "error"]) media.addEventListener(name, off);
  if (media.paused) settle();
  else on();
  return analyser;
}

export function tune(analyser: AnalyserNode) {
  // 12 Hz a bin: with half of that the lowest columns would all read the same one.
  analyser.fftSize = 4096;
  analyser.smoothingTimeConstant = 0.45;
  analyser.minDecibels = -86;
  analyser.maxDecibels = -16;
}

/** Values across the picture: levels, wave and peaks, one row each. */
export const POINTS = 256;
/** Samples behind each point of the wave. */
const GROUP = 4;

export interface Sound {
  /** Levels 0 to 1, wave -1 to 1, peaks 0 to 1. */
  data: Float32Array;
  bass: number;
  mid: number;
  high: number;
  /** 1 on a kick, gone in a third of a second. */
  beat: number;
  /** 1 while it plays, sliding to 0 after a pause. */
  life: number;
}

/** Where each value sits in the spectrum, in fractional bins: even steps in pitch, 42 Hz to 13 kHz. */
export function pitchBins(points: number, bins: number, rate: number) {
  const out = new Float32Array(points);
  const perBin = rate / 2 / bins;
  for (let i = 0; i < points; i++) out[i] = Math.min(bins - 1, (42 * (13000 / 42) ** (i / (points - 1))) / perBin);
  return out;
}

/** The strongest bin between two positions, or the value between two bins when they are closer than that. */
export function levelAt(spectrum: ArrayLike<number>, from: number, to: number): number {
  const low = Math.floor(from),
    high = Math.floor(to);
  if (high - low < 2) {
    const part = from - low;
    return (spectrum[low] * (1 - part) + (spectrum[low + 1] ?? spectrum[low]) * part) / 255;
  }
  let most = 0;
  for (let i = low; i < high; i++) most = Math.max(most, spectrum[i]);
  return most / 255;
}

/** First rising zero of the wave, so the drawing starts at the same phase and does not slide around. */
export function risingZero(wave: ArrayLike<number>, limit: number): number {
  for (let i = 1; i < limit; i++) if (wave[i - 1] < 0 && wave[i] >= 0) return i;
  return 0;
}

/** Turns the analyser into what the pictures draw. `dt` in seconds. */
export function createMeter() {
  const data = new Float32Array(POINTS * 3);
  const speed = new Float32Array(POINTS),
    hold = new Float32Array(POINTS),
    line = new Float32Array(POINTS);
  const sound: Sound = { data, bass: 0, mid: 0, high: 0, beat: 0, life: 0 };
  let spectrum = new Uint8Array(0),
    wave = new Float32Array(0),
    at = new Float32Array(0);
  let loudest = 0.6,
    widest = 0.5,
    usual = 0,
    since = 1;

  const mean = (from: number, to: number) => {
    let sum = 0;
    for (let i = from; i < to; i++) sum += data[i];
    return sum / (to - from);
  };

  function read(analyser: Pick<AnalyserNode, "frequencyBinCount" | "fftSize" | "getByteFrequencyData" | "getFloatTimeDomainData"> | null, dt: number, rate = 48000): Sound {
    if (analyser) {
      if (spectrum.length !== analyser.frequencyBinCount) {
        spectrum = new Uint8Array(analyser.frequencyBinCount);
        wave = new Float32Array(analyser.fftSize);
        at = pitchBins(POINTS + 1, spectrum.length, rate);
      }
      analyser.getByteFrequencyData(spectrum);
      analyser.getFloatTimeDomainData(wave);
      sound.life = Math.min(1, sound.life + dt * 3);
    } else {
      spectrum.fill(0);
      wave.fill(0);
      sound.life = Math.max(0, sound.life - dt / 2.2);
    }

    // Quiet and loud songs fill the same picture: the scale follows the loudest value of the last seconds.
    let most = 0,
      swing = 0;
    for (let i = 0; i < POINTS; i++) {
      const raw = spectrum.length ? levelAt(spectrum, at[i], at[i + 1]) : 0;
      // The treble of any song is weaker than its bass.
      const lifted = raw * (0.8 + (0.42 * i) / POINTS);
      most = Math.max(most, lifted);
      const level = Math.min(1, lifted / loudest) ** 1.7;
      data[i] = Math.max(level, data[i] - dt * 2.4);
    }
    loudest = Math.max(0.42, most, loudest - dt * 0.05);

    for (let i = 0; i < POINTS; i++) {
      const peak = 2 * POINTS + i;
      if (data[i] >= data[peak]) {
        data[peak] = data[i];
        hold[i] = 0.3;
        speed[i] = 0;
      } else if (hold[i] > 0) hold[i] -= dt;
      else {
        speed[i] += dt * 1.6;
        data[peak] = Math.max(data[i], data[peak] - speed[i] * dt);
      }
    }

    // A fiftieth of a second, averaged in small groups: the hiss of the treble would only blur the line.
    const zero = risingZero(wave, wave.length - POINTS * GROUP);
    for (let i = 0; i < POINTS; i++) {
      let sum = 0;
      for (let j = 0; j < GROUP; j++) sum += wave[zero + i * GROUP + j] ?? 0;
      line[i] = sum / GROUP;
      swing = Math.max(swing, Math.abs(line[i]));
    }
    widest = Math.max(0.09, swing, widest - dt * 0.12);
    for (let i = 0; i < POINTS; i++)
      data[POINTS + i] += ((line[i] * 0.9) / widest - data[POINTS + i]) * Math.min(1, dt * (analyser ? 45 : 5));

    const low = mean(2, 40);
    since += dt;
    if (analyser && since > 0.24 && low > usual + 0.1) {
      sound.beat = 1;
      since = 0;
    } else sound.beat *= Math.exp(-dt * 7);
    usual += (low - usual) * Math.min(1, dt * 5);
    const ease = Math.min(1, dt * 14);
    sound.bass += (low - sound.bass) * ease;
    sound.mid += (mean(80, 170) - sound.mid) * ease;
    sound.high += (mean(180, 250) - sound.high) * ease;
    return sound;
  }
  return { sound, read };
}

/** A gentle made-up sound for a still picture: reduced motion, and a player that has not played yet. */
export function calmSound(life: number): Sound {
  const data = new Float32Array(POINTS * 3);
  for (let i = 0; i < POINTS; i++) {
    const x = i / POINTS;
    data[i] = Math.max(0.05, 0.62 * Math.exp(-2 * x) * (0.72 + 0.28 * Math.sin(i * 0.42) * Math.cos(i * 0.13)));
    data[POINTS + i] = Math.sin(x * Math.PI * 6) * 0.42 * Math.sin(x * Math.PI) + 0.1 * Math.sin(x * Math.PI * 22);
    data[2 * POINTS + i] = Math.min(1, data[i] + 0.07);
  }
  return { data, bass: 0.42, mid: 0.36, high: 0.25, beat: 0.2, life };
}

/** Draws every item once in a random order before any repeats, never the same twice in a row. */
export function createDeck<T>(items: readonly T[], random: () => number = Math.random) {
  let left: T[] = [];
  return (last?: T): T => {
    if (!left.length) left = [...items];
    let options = left.filter((item) => item !== last);
    if (!options.length) {
      left = [...items];
      options = left.filter((item) => item !== last);
    }
    const next = options[Math.floor(random() * options.length)] ?? items[0];
    left = left.filter((item) => item !== next);
    return next;
  };
}

/** In "random", a picture leaves on the first kick after its time, or soon after without one. */
export const isTurn = (seconds: number, beat: number) => seconds > 27 || (seconds > 22 && beat > 0.95);

/** The clock of the screen: "00:05", with hours only from one hour. */
export function clockText(seconds: number): string {
  const s = Math.max(0, Math.floor(Number.isFinite(seconds) ? seconds : 0));
  const two = (n: number) => String(n).padStart(2, "0");
  return (s >= 3600 ? Math.floor(s / 3600) + ":" : "") + two(Math.floor(s / 60) % 60) + ":" + two(s % 60);
}
