import { useEffect } from "react";
import { create } from "zustand";
import type { Job, JobState } from "../../lib/ipc";
import { PLATFORM } from "../../lib/platform";
import { useLimiterStore } from "../../stores/limiterStore";
import { useQueueStore } from "../../stores/queueStore";

/**
 * The theme's own little sounds, made on the spot by the browser: no file, and no tune anybody else
 * wrote. Off until the person turns them on, and always silent while a game is running.
 */
const KEY = "boladao.nostalgia.sounds";

export const useSounds = create<{ on: boolean }>(() => ({
  on: typeof localStorage !== "undefined" && localStorage.getItem(KEY) === "on",
}));
export function setSounds(on: boolean) {
  localStorage.setItem(KEY, on ? "on" : "off");
  useSounds.setState({ on });
  // Turning it on answers with one of the sounds.
  if (on) void play("done");
}

export type SoundId = "startup" | "done" | "error" | "click";

/** `at` and `last` in seconds. A soft note swells in; a bell is struck and rings out. */
interface Note {
  at: number;
  pitch: number;
  last: number;
  level: number;
  voice: "bell" | "soft" | "wood";
}
const pad = (pitches: number[], at: number, last: number, level: number): Note[] =>
  pitches.map((pitch) => ({ at, pitch, last, level, voice: "soft" }));

export const SOUNDS: Record<SoundId, Note[]> = {
  // A warm chord opening while three bells climb over it.
  startup: [
    ...pad([110, 164.81, 220, 277.18, 329.63], 0, 3.2, 0.1),
    { at: 0.1, pitch: 554.37, last: 1.6, level: 0.2, voice: "bell" },
    { at: 0.42, pitch: 659.26, last: 1.7, level: 0.19, voice: "bell" },
    { at: 0.74, pitch: 987.77, last: 2.2, level: 0.17, voice: "bell" },
  ],
  done: [
    { at: 0, pitch: 783.99, last: 0.9, level: 0.24, voice: "bell" },
    { at: 0.11, pitch: 1174.66, last: 1.35, level: 0.22, voice: "bell" },
  ],
  error: [
    { at: 0, pitch: 233.08, last: 0.34, level: 0.34, voice: "wood" },
    { at: 0, pitch: 311.13, last: 0.3, level: 0.2, voice: "wood" },
    { at: 0.14, pitch: 174.61, last: 0.6, level: 0.36, voice: "wood" },
  ],
  click: [{ at: 0, pitch: 1650, last: 0.035, level: 0.16, voice: "wood" }],
};
export const lengthOf = (id: SoundId) => Math.max(...SOUNDS[id].map((n) => n.at + n.last));

/** Overtones of each voice: [times the pitch, share of the level, share of the length]. */
const VOICES: Record<Note["voice"], [number, number, number][]> = {
  bell: [
    [1, 0.72, 1],
    [2.01, 0.2, 0.55],
    [3.98, 0.08, 0.22],
  ],
  soft: [
    [0.998, 0.5, 1],
    [1.003, 0.5, 1],
  ],
  wood: [
    [1, 0.85, 1],
    [2.76, 0.15, 0.3],
  ],
};

/** A small room: noise that dies away, the same on both runs so tests and listening agree. */
function room(ctx: BaseAudioContext) {
  const length = Math.round(ctx.sampleRate * 1.3);
  const buffer = ctx.createBuffer(2, length, ctx.sampleRate);
  let seed = 7;
  for (let side = 0; side < 2; side++) {
    const data = buffer.getChannelData(side);
    for (let i = 0; i < length; i++) {
      seed = (seed * 16807) % 2147483647;
      data[i] = (seed / 1073741823.5 - 1) * (1 - i / length) ** 4;
    }
  }
  return buffer;
}

/** Writes a sound into any audio context (the live one, or an offline one to measure it). */
export function score(ctx: BaseAudioContext, id: SoundId, start = ctx.currentTime) {
  const out = ctx.createGain();
  out.gain.value = 0.5;
  out.connect(ctx.destination);
  if (id !== "click") {
    const echo = ctx.createConvolver();
    echo.buffer = room(ctx);
    const wet = ctx.createGain();
    wet.gain.value = id === "error" ? 0.12 : 0.3;
    out.connect(echo).connect(wet).connect(ctx.destination);
  }
  for (const note of SOUNDS[id]) {
    const from = start + note.at;
    for (const [times, share, ring] of VOICES[note.voice]) {
      const tone = ctx.createOscillator();
      const gain = ctx.createGain();
      const until = from + note.last * ring;
      tone.frequency.value = note.pitch * times;
      gain.gain.setValueAtTime(0, from);
      if (note.voice === "soft") {
        gain.gain.linearRampToValueAtTime(note.level * share, from + note.last * 0.28);
        gain.gain.linearRampToValueAtTime(0, until);
      } else {
        gain.gain.linearRampToValueAtTime(note.level * share, from + 0.004);
        gain.gain.exponentialRampToValueAtTime(0.0001, until);
      }
      tone.connect(gain).connect(out);
      tone.start(from);
      tone.stop(until + 0.02);
    }
  }
}

let ctx: AudioContext | undefined;
let idle: ReturnType<typeof setTimeout> | undefined;
/**
 * WebKitGTK loses the start of what plays after a silence, and the first moments after a context
 * starts or wakes: a click was never heard. On Linux the context starts with the theme, stays awake
 * while the sounds are on and is never fully silent (a level under the last bit of 16).
 */
const STAYS = PLATFORM === "linux";
const WARM_S = 0.8;
function open() {
  const made = new AudioContext({ latencyHint: "interactive" });
  if (STAYS) {
    const floor = made.createConstantSource();
    floor.offset.value = 1e-5;
    floor.connect(made.destination);
    floor.start();
  }
  return made;
}

export async function play(id: SoundId) {
  if (!useSounds.getState().on || useLimiterStore.getState().gameMode.active || typeof AudioContext === "undefined") return;
  try {
    ctx ??= open();
    clearTimeout(idle);
    // Not allowed before the first click on some systems: then it stays silent, and never comes out late.
    if (ctx.state !== "running") await Promise.race([ctx.resume(), new Promise((done) => setTimeout(done, 250))]);
    if (ctx.state === "running") score(ctx, id, STAYS ? Math.max(ctx.currentTime, WARM_S) : undefined);
    // Lets go of the sound card between one sound and the next.
    clearTimeout(idle);
    if (!STAYS) idle = setTimeout(() => void ctx?.suspend(), (lengthOf(id) + 2) * 1000);
  } catch {
    // No sound card, or it was unplugged: the app goes on without sounds.
    ctx = undefined;
  }
}

/**
 * What the last change of the queue sounds like. `seen` keeps the state each job had and is brought
 * up to date; a job met for the first time makes no sound, so opening the app is silent.
 */
export function heard(seen: Map<string, JobState>, jobs: Pick<Job, "id" | "state">[]): "done" | "error" | null {
  let sound: "done" | "error" | null = null;
  for (const { id, state } of jobs) {
    const before = seen.get(id);
    if (before === state) continue;
    seen.set(id, state);
    if (before === undefined) continue;
    if (state === "failed") sound = "error";
    else if (state === "done") sound ??= "done";
  }
  return sound;
}

/** A finished batch rings once, not once per file. */
const REST_MS = 2500;
const MENUS = '[role^="menuitem"], .nos-start, .notch-tab-btn';

/** Listens to the queue and to menu clicks while the sounds are on. */
export function useThemeSounds() {
  const on = useSounds((s) => s.on);
  useEffect(() => {
    if (!on) return;
    if (STAYS) {
      try {
        ctx ??= open();
      } catch {
        // No sound card: `play` tries again.
      }
    }
    const seen = new Map<string, JobState>();
    let last = -REST_MS;
    heard(seen, useQueueStore.getState().jobs);
    const stop = useQueueStore.subscribe(({ jobs }, before) => {
      if (jobs === before.jobs) return;
      const sound = heard(seen, jobs);
      if (!sound || performance.now() - last < REST_MS) return;
      last = performance.now();
      void play(sound);
    });
    const click = (e: MouseEvent) => {
      if (e.target instanceof Element && e.target.closest(MENUS)) void play("click");
    };
    document.addEventListener("click", click, true);
    return () => {
      stop();
      document.removeEventListener("click", click, true);
      if (!STAYS) return;
      void ctx?.close();
      ctx = undefined;
    };
  }, [on]);
}
