/// <reference types="vite/client" />
import { useEffect, useRef } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { isTauriRuntime } from "../../lib/ipc";
import { useAppStore } from "../../stores/appStore";
import { christmasAvailable, nextChime, silentNight } from "./availability";
import { useWindowMinimized } from "./away";
import { emitMoment } from "./bus";
import { crumbleMass, crumbleState, CLUMP_SHAPES, landCrumble, reground, stepCrumble } from "./crumble";
import { COL, fillGround, groundMass, heightOf, makeGround, relax, relaxNow, reshapeNow, retarget, settle, START_FILL } from "./drift";
import {
  ANCHOR_Y,
  breath,
  garland,
  GLASS_RX,
  GLASS_RY,
  GLOW_R,
  HOLE_GLOW_R,
  HOLE_LIGHTS_AT,
  HOLE_RX,
  HOLE_RY,
  lightsUpAt,
  lit,
  SOCKET_DROP,
  SOCKET_H,
  SOCKET_W,
  STILL_GLOW,
  waveBoost,
  type Garland,
} from "./garland";
import { LEAVE_MS, systemReducedNow, useLeaving, useSystemReducedMotion } from "./motion";
import {
  airMass,
  extraPool,
  flakeX,
  frameInterval,
  landAll,
  layoutReads,
  lifting,
  makeFlake,
  nextPhase,
  puff,
  resizeFlakes,
  SHAKE_S,
  shakeVelocity,
  slosh,
  step,
  throwSnow,
  type Phase,
  type Snow,
} from "./snow";
import { CLUMP_R, clumpBox, clumpSprite, FLAKE_RADII, flakeBox, flakeSprite, glassSprite, haloSprite } from "./sprites";
import { followWindow, forgetPosition, windowTrack } from "./track";
import "./natal.css";

type Props = {
  /** The setting is on (the date is checked here too). */
  enabled: boolean;
  /** The app's "Reduce motion" setting. The system preference is read here as well. */
  reduceMotion: boolean;
  /** Game Mode, hidden or minimized window, paused shader. */
  paused: boolean;
};

/** Flakes fade in when they start or come back (ms), and out before a pause (--dur-med). */
const FADE_IN_MS = 600;
const FADE_OUT_MS = 320;
/** Opening: when the flakes start (s). */
const FLAKES_AT = 0.3;
/** Glass opacity of an unlit bulb during the opening. */
const UNLIT = 0.35;
/** Layout is read at most this often while the snow runs (ms). */
const LAYOUT_EVERY_MS = 1000;
/** A ground element counts when it spans this share of the window; content counts when its
 *  bottom is this close to the floor. */
const GROUND_SHARE = 0.6;
const CLEAR_REACH = 32;
/** Floor easing (s) when the strip above the status bar comes and goes. */
const FLOOR_TAU = 0.2;
/** A maximize or restore (px of size change between two layouts) shakes the globe a little, and the
 *  chimes shake it harder (intensities of the made-up shake, snow.ts: shakeVelocity). */
const JUMP = 200;
const JUMP_SHAKE = 0.5;
const CHIME_SHAKE = 0.7;
/** The floor's snow strip: its height, how far it reaches under the floor line, and how often
 *  (s) and by how much (px) its curves are redrawn. */
const GROUND_BOX = 36;
const GROUND_BELOW = 2;
const GROUND_EVERY_S = 0.1;
const GROUND_STEP = 0.3;
/** Header parts the string of lights hangs behind. */
const OCCLUDERS = [".brand-corner-pill", ".window-controls-pill", ".notch-dock"];
/** Light waves alive at once. */
const WAVES = 6;
const DAY = 86_400_000;

/**
 * Christmas world: one canvas right after the shader and behind the whole
 * interface. Snow falls in three layers with sway and wind and piles up on the floor in
 * the free corners; a string of warm lights hangs along the top with a bulb in the logo's hole.
 * Moving the window moves the globe's liquid: a drag sways the flakes, a strong shake lifts snow
 * off the mound and lets it settle back slowly; a finished download sends light along the string. With
 * reduced motion it is one still picture; paused, nothing runs. Nothing after 3 January 2027.
 */
export function Natal({ enabled, reduceMotion, paused }: Props) {
  const systemReduced = useSystemReducedMotion();
  const minimized = useWindowMinimized();
  const still = reduceMotion || systemReduced;
  const on = enabled && christmasAvailable(new Date());
  const { mounted, leaving } = useLeaving(on, still);
  if (!mounted) return null;
  return <World still={still} paused={paused || minimized || leaving} away={minimized} leaving={leaving} />;
}

type Mode = {
  /** Reduced motion: a still picture, nothing falls. */
  still: boolean;
  /** Game Mode, hidden or minimized window: the loop stops. */
  paused: boolean;
  /** Minimized: stop at once, nobody sees a fade. */
  away: boolean;
};

type Colors = {
  flake: string;
  snow: string;
  shade: string;
  edge: string;
  wire: string;
  bulb: string;
  bulbEdge: string;
  glow: string;
};

type Hooks = {
  seed(n: number): void;
  fill(phi: number): void;
  freeze(t: number | null): void;
  shake(intensity: number): void;
  complete(x: number, y: number): void;
  click(x: number, y: number): void;
  opening(): void;
  clock(isoLocal: string | null): void;
  probe(): {
    ground: number;
    air: number;
    extras: number;
    ux: number;
    uy: number;
    swirl: number;
    floor: number;
    flakes: Array<[number, number]>;
    clumps: number;
    motes: number;
    falling: number;
  };
};

declare global {
  interface Window {
    __natal?: Hooks;
  }
}

/** Deterministic random numbers for the development hooks. */
function seeded(seed: number) {
  let s = Math.floor(seed) % 2147483647 || 1;
  return () => {
    s = (s * 48271) % 2147483647;
    return s / 2147483647;
  };
}

function World({ still, paused, away, leaving }: Mode & { leaving: boolean }) {
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const control = useRef<((mode: Mode) => void) | null>(null);

  useEffect(() => {
    const canvas = canvasRef.current;
    const ctx = canvas?.getContext("2d");
    if (!canvas || !ctx) return;
    let rand = Math.random;
    let clockOffset = 0;
    const now = () => new Date(Date.now() + clockOffset);

    const snow: Snow = {
      width: 0,
      height: 0,
      floor: 0,
      flakes: [],
      extras: extraPool(),
      ground: makeGround(0, 0, null, null),
      ux: 0,
      uy: 0,
      swirl: 0,
      wvx: 0,
      wvy: 0,
      carry: 0,
      liftX: 0,
      px: Number.NaN,
      py: Number.NaN,
    };
    let lights: Garland = garland(0);
    // Bulbs fully behind the header's pills or dock: not drawn (read with the layout).
    let bulbHidden = new Uint8Array(0);
    let hole: { cx: number; cy: number } | null = null;
    // How much lower the string hangs: 0, or under the tab strip of Nostalgia (see readLayout).
    let drop = 0;
    let phase: Phase = "rest";
    // The last mode from React (still, paused, away).
    let mode: Mode = { still: false, paused: false, away: false };
    let isStill = false;
    let scale = 0,
      sized = false,
      raf = 0,
      lastDraw = 0,
      lastFocused = performance.now(),
      time = 0,
      frozen = false,
      flakeAlpha = 0,
      // Opening clock (s); Infinity once it is over.
      opening = 0,
      floorTarget = 0,
      clearL: number | null = null,
      clearR: number | null = null,
      layoutTimer: ReturnType<typeof setInterval> | undefined,
      silent = silentNight(now()),
      // Window movement.
      // Tauri's last onMoved report (CSS px), NaN until there is one.
      movedX = Number.NaN,
      movedY = Number.NaN,
      lastW = 0,
      lastH = 0,
      // A shake made here (chimes, maximize, development hook): time left and intensity.
      shakeHold = 0,
      shakeHoldI = 0;
    const waves = new Float64Array(WAVES).fill(Number.NEGATIVE_INFINITY);
    // The window's velocity, from screenX/screenY and onMoved (track.ts).
    let track = windowTrack();
    // The clumps and motes a growing window drops (crumble.ts).
    const crumble = crumbleState();
    // The opening shows on <html> while it runs (the hat's pompom swings with it).
    const root = document.documentElement;
    const markOpening = (on: boolean) => (on ? root.setAttribute("data-natal-opening", "") : root.removeAttribute("data-natal-opening"));
    // Reduced motion shows on <html> too: the hat then appears at once, without its fade.
    const markStill = (on: boolean) => (on ? root.setAttribute("data-natal-still", "") : root.removeAttribute("data-natal-still"));
    let waveK = 0;

    // Colors and sprites, made once per theme or scale change.
    let colors: Colors = { flake: "#fff", snow: "#fff", shade: "#ccc", edge: "", wire: "#666", bulb: "#F4D4A4", bulbEdge: "", glow: "" };
    let flakes: Array<HTMLCanvasElement | null> = [null, null, null];
    let clumpSprites: Array<HTMLCanvasElement | null> = [];
    let halo: HTMLCanvasElement | null = null;
    let glass: HTMLCanvasElement | null = null;
    let holeGlass: HTMLCanvasElement | null = null;
    let wires: HTMLCanvasElement | null = null;
    let wiresHeight = 0;
    let spriteScale = 0;
    let spritesDirty = true;
    let wiresDirty = true;

    const readColors = () => {
      const css = getComputedStyle(document.documentElement);
      const get = (name: string) => css.getPropertyValue(name).trim();
      const visible = (v: string) => (v && v !== "transparent" && !/rgba\([^)]*,\s*0\)$/.test(v) ? v : "");
      colors = {
        flake: get("--snow-flake") || get("--snow") || "#fff",
        snow: get("--snow") || "#fff",
        shade: get("--snow-shade") || get("--snow") || "#ccc",
        edge: visible(get("--snow-edge")),
        wire: get("--natal-wire") || "#666",
        bulb: get("--natal-bulb") || "#F4D4A4",
        bulbEdge: visible(get("--natal-bulb-edge")),
        glow: visible(get("--natal-glow")),
      };
      spritesDirty = true;
      wiresDirty = true;
      groundDirty = true;
      wake();
    };

    const makeSprites = () => {
      spritesDirty = false;
      spriteScale = scale;
      flakes = FLAKE_RADII.map((r) => flakeSprite(r, colors.flake, scale));
      clumpSprites = Array.from({ length: CLUMP_SHAPES }, (_, i) => clumpSprite(i, colors.snow, colors.shade, colors.edge, scale));
      halo = colors.glow ? haloSprite(colors.glow, scale) : null;
      glass = glassSprite(GLASS_RX, GLASS_RY, colors.bulb, colors.bulbEdge, scale);
      holeGlass = glassSprite(HOLE_RX, HOLE_RY, colors.bulb, colors.bulbEdge, scale);
    };

    /** A bulb of the string hanging behind the hole would show in it next to the hole's own. */
    const behindHole = (b: { gx: number; gy: number }) =>
      hole !== null && Math.abs(b.gx - hole.cx) < 16 && b.gy + GLASS_RY > hole.cy - 12;

    /** Wires and sockets, drawn once per size or theme into their own canvas. */
    const makeWires = () => {
      wiresDirty = false;
      const top = hole ? Math.max(hole.cy, 0) : 0;
      wiresHeight = Math.ceil(Math.max(32 + drop, top + 8));
      const c = wires ?? document.createElement("canvas");
      c.width = Math.max(1, Math.ceil(snow.width * scale));
      c.height = Math.max(1, Math.ceil(wiresHeight * scale));
      const w = c.getContext("2d");
      if (!w) return;
      wires = c;
      w.setTransform(scale, 0, 0, scale, 0, 0);
      w.clearRect(0, 0, snow.width, wiresHeight);
      w.strokeStyle = colors.wire;
      w.fillStyle = colors.wire;
      w.lineWidth = 1;
      w.lineCap = "round";
      w.beginPath();
      for (const s of lights.spans) {
        w.moveTo(s.x0, lights.y);
        w.quadraticCurveTo((s.x0 + s.x1) / 2, s.cy, s.x1, lights.y);
      }
      if (hole) {
        w.moveTo(hole.cx, lights.y);
        w.lineTo(hole.cx, hole.cy - 4.8);
      }
      w.stroke();
      for (const b of lights.bulbs) if (!behindHole(b)) w.fillRect(b.x - SOCKET_W / 2, b.wireY + SOCKET_DROP, SOCKET_W, SOCKET_H);
      if (hole) w.fillRect(hole.cx - SOCKET_W / 2, hole.cy - 4.8, SOCKET_W, SOCKET_H);
    };

    // Layout: the floor, the content that reaches it and the logo's hole. Read on resize,
    // on resume and at most once a second while the snow runs; never inside a frame.
    const readLayout = () => {
      const W = snow.width;
      let floor = snow.height;
      for (const el of Array.from(document.querySelectorAll<HTMLElement>("[data-natal-ground]"))) {
        const r = el.getBoundingClientRect();
        if (r.width >= W * GROUND_SHARE && r.height > 0 && r.top < floor) floor = r.top;
      }
      let left: number | null = null;
      let right: number | null = null;
      for (const el of Array.from(document.querySelectorAll<HTMLElement>("[data-natal-clear]"))) {
        const r = el.getBoundingClientRect();
        if (r.width <= 0 || r.height <= 0 || r.bottom < floor - CLEAR_REACH || r.top > floor) continue;
        left = left === null ? r.left : Math.min(left, r.left);
        right = right === null ? r.right : Math.max(right, r.right);
      }
      // Nostalgia's title bar and tab strip are opaque: the string is tied under them, half a pixel
      // below the edge, and the logo has no hole for a bulb.
      const bar = document.documentElement.dataset.theme === "nostalgia" ? document.querySelector(".notch-header-shell") : null;
      const nextDrop = bar ? bar.getBoundingClientRect().bottom + 0.5 - ANCHOR_Y : 0;
      if (Math.abs(nextDrop - drop) > 0.5 || (drop && !nextDrop)) {
        drop = nextDrop;
        lights = garland(W, drop);
        wiresDirty = true;
      }
      const covers: DOMRect[] = [];
      for (const sel of OCCLUDERS) {
        const r = document.querySelector(sel)?.getBoundingClientRect();
        if (r && r.width > 0) covers.push(r);
      }
      if (bulbHidden.length !== lights.bulbs.length) bulbHidden = new Uint8Array(lights.bulbs.length);
      lights.bulbs.forEach((b, i) => {
        const top = Math.max(0, b.gy - GLOW_R);
        bulbHidden[i] = covers.some(
          (r) => b.gx - GLOW_R >= r.left + 16 && b.gx + GLOW_R <= r.right - 16 && top >= r.top && b.gy + GLOW_R <= r.bottom - 2,
        )
          ? 1
          : 0;
      });
      const badge = bar ? null : document.querySelector(".brand-hole-badge");
      const b = badge?.getBoundingClientRect();
      const nextHole = b && b.width > 0 ? { cx: b.left + b.width / 2, cy: b.top + b.height / 2 } : null;
      if (!hole !== !nextHole || (hole && nextHole && (Math.abs(hole.cx - nextHole.cx) > 0.5 || Math.abs(hole.cy - nextHole.cy) > 0.5))) {
        hole = nextHole;
        wiresDirty = true;
      }
      const near = (a: number | null, b: number | null) => (a === null ? b === null : b !== null && Math.abs(a - b) < 0.5);
      const moving = phase === "run" && !isStill;
      if (!near(left, clearL) || !near(right, clearR)) {
        clearL = left;
        clearR = right;
        retarget(snow.ground, snow.height, clearL, clearR);
        // A still picture (paused or reduced motion) takes the new shape at once: no frame would
        // ease it there.
        if (isStill) fillGround(snow.ground);
        else if (!moving) reshapeNow(snow.ground);
        groundDirty = true;
      }
      floorTarget = floor;
      if (!moving || snow.floor === 0) snow.floor = floor;
      wake();
    };

    /**
     * The canvas follows its size and scale. `now`: draw at once, so no frame ever shows the canvas
     * cleared by a resize (false when called from inside a frame, which draws anyway).
     */
    const fit = (now = true) => {
      scale = Math.min(window.devicePixelRatio || 1, 2);
      const width = canvas.clientWidth;
      const height = canvas.clientHeight;
      // Setting the size clears the canvas, even to the same value: only when it changed.
      const pw = Math.max(1, Math.round(width * scale));
      const ph = Math.max(1, Math.round(height * scale));
      if (canvas.width !== pw) canvas.width = pw;
      if (canvas.height !== ph) canvas.height = ph;
      const jump = sized && Math.abs(width - lastW) + Math.abs(height - lastH) >= JUMP;
      const wasSized = sized;
      const before = snow.ground;
      const beforeFloor = snow.floor;
      const beforeHeight = lastH;
      lastW = width;
      lastH = height;
      snow.ground = makeGround(width, height, clearL, clearR, wasSized ? 0 : isStill ? 1 : START_FILL);
      snow.width = width;
      snow.height = height;
      snow.flakes = resizeFlakes(snow.flakes, width, height, rand, silent);
      lights = garland(width, drop);
      wiresDirty = true;
      groundDirty = true;
      sized = width > 0;
      readLayout();
      // The floor belongs to the window's bottom: it moves with it at once, never sliding.
      snow.floor = floorTarget;
      if (wasSized) {
        // A bigger window drops its snow (crumble.ts); a smaller one carries it along. Nothing
        // animates while paused or with reduced motion: the final shape at once.
        reshapeNow(snow.ground);
        reground(crumble, before, beforeFloor, beforeHeight, snow.ground, snow.floor, height, rand, isStill || phase !== "run");
      }
      if (isStill) fillGround(snow.ground);
      // A maximize or restore moved the window without dragging it: that jump is no velocity, and
      // the globe only gets the little made-up shake.
      if (jump) forgetPosition(track);
      if (jump && phase === "run") {
        shakeHold = SHAKE_S;
        shakeHoldI = JUMP_SHAKE;
      }
      if (now && sized) {
        prepare();
        draw();
      }
    };

    const prepare = () => {
      // A new display scale (moving to another monitor) without a resize.
      if (sized && scale !== Math.min(window.devicePixelRatio || 1, 2)) fit(false);
      if (spritesDirty || spriteScale !== scale) makeSprites();
      if (wiresDirty) makeWires();
    };

    // Drawing ------------------------------------------------------------------------------------

    const drawLights = () => {
      if (wires) ctx.drawImage(wires, 0, 0, snow.width, wiresHeight);
      const glassBase = colors.glow ? 0.78 : 1;
      const glassBreath = colors.glow ? 0.22 : 0;
      const boost = silent ? 1.1 : 1;
      const W = snow.width;
      const bulbs = lights.bulbs;
      let waving = false;
      for (let w = 0; w < WAVES; w++) if (time - waves[w] < 2 && time - waves[w] > -3) waving = true;
      for (let i = -1; i < bulbs.length; i++) {
        let x: number, y: number, rx: number, ry: number, glowR: number, index: number, lightAt: number;
        if (i < 0) {
          if (!hole) continue;
          x = hole.cx;
          y = hole.cy + 0.4;
          rx = HOLE_RX;
          ry = HOLE_RY;
          glowR = HOLE_GLOW_R;
          index = 0;
          lightAt = HOLE_LIGHTS_AT;
        } else {
          const b = bulbs[i];
          if (bulbHidden[i] || behindHole(b)) continue;
          x = b.gx;
          y = b.gy;
          rx = GLASS_RX;
          ry = GLASS_RY;
          glowR = GLOW_R;
          index = b.index;
          lightAt = lightsUpAt(b.x, W);
        }
        const running = phase !== "rest" && !isStill;
        let k = running ? breath(index, time) : STILL_GLOW;
        if (running && waving) for (let w = 0; w < WAVES; w++) k += waveBoost(time, waves[w], x, W);
        const on = running && opening !== Infinity ? lit(opening, lightAt) : 1;
        if (halo && on > 0) {
          ctx.globalAlpha = Math.min(1.25, k * boost) * on * 0.8;
          ctx.drawImage(halo, x - glowR, y - glowR, glowR * 2, glowR * 2);
        }
        const sprite = i < 0 ? holeGlass : glass;
        if (!sprite) continue;
        const opacity = glassBase + glassBreath * Math.min(1, k);
        ctx.globalAlpha = UNLIT + (opacity - UNLIT) * on;
        ctx.drawImage(sprite, x - rx - 1, y - ry - 1, (rx + 1) * 2, (ry + 1) * 2);
      }
      ctx.globalAlpha = 1;
    };

    /** The clumps a growing window drops, turning as they fall, and their powder. */
    const drawCrumble = () => {
      if (!crumble.active) return;
      for (const k of crumble.clumps) {
        if (!k.alive) continue;
        const sprite = clumpSprites[k.shape];
        if (!sprite) continue;
        const size = clumpBox() * (k.r / CLUMP_R);
        const cos = Math.cos(k.angle) * scale;
        const sin = Math.sin(k.angle) * scale;
        ctx.setTransform(cos, sin, -sin, cos, k.x * scale, k.y * scale);
        ctx.drawImage(sprite, -size / 2, -size / 2, size, size);
      }
      ctx.setTransform(scale, 0, 0, scale, 0, 0);
      const mote = flakes[0];
      if (!mote) return;
      const base = FLAKE_RADII[0];
      for (const m of crumble.motes) {
        if (!m.alive) continue;
        const size = flakeBox(base) * (m.r / base);
        ctx.globalAlpha = m.alpha;
        ctx.drawImage(mote, m.x - size / 2, m.y - size / 2, size, size);
      }
      ctx.globalAlpha = 1;
    };

    const drawFlakes = () => {
      if (flakeAlpha <= 0) return;
      const t = time;
      const list = snow.flakes;
      for (let pass = 0; pass < 2; pass++) {
        const arr = pass === 0 ? list : snow.extras;
        for (let i = 0; i < arr.length; i++) {
          const f = arr[i];
          if (!f.alive) continue;
          const sprite = flakes[f.layer];
          if (!sprite) continue;
          const base = FLAKE_RADII[f.layer];
          const size = flakeBox(base) * (f.r / base);
          ctx.globalAlpha = f.alpha * flakeAlpha;
          ctx.drawImage(sprite, flakeX(f, t) - size / 2, f.y - size / 2, size, size);
        }
      }
      ctx.globalAlpha = 1;
    };

    // Smoothed crest heights, reused every frame.
    let frontH = new Float32Array(0);
    let backH = new Float32Array(0);
    let rawH = new Float32Array(0);

    /** Heights smoothed with [¼, ½, ¼] into `out`. */
    const smoothInto = (src: Float32Array, out: Float32Array) => {
      const n = src.length;
      for (let i = 0; i < n; i++) {
        const a = src[i > 0 ? i - 1 : 0];
        const c = src[i < n - 1 ? i + 1 : n - 1];
        out[i] = 0.25 * a + 0.5 * src[i] + 0.25 * c;
      }
    };

    /**
     * One crest as the current path of `c`, traced every 4 px through the midpoints, between
     * columns `from` and `to` (the whole width by default).
     */
    const crest = (c: CanvasRenderingContext2D, h: Float32Array, closed: boolean, floor: number, from = 0, to = h.length - 1) => {
      const a = Math.max(0, from - (from & 1));
      const b = Math.min(h.length - 1, to);
      c.beginPath();
      let px = a * COL;
      let py = floor - h[a];
      if (closed) {
        c.moveTo(px, floor + 1);
        c.lineTo(px, py);
      } else c.moveTo(px, py);
      for (let i = a + 2; i <= b; i += 2) {
        const x = i * COL;
        const y = floor - h[i];
        c.quadraticCurveTo(px, py, (px + x) / 2, (py + y) / 2);
        px = x;
        py = y;
      }
      c.lineTo(px, py);
      if (closed) {
        const end = b >= h.length - 1 ? snow.width : px;
        c.lineTo(end, py);
        c.lineTo(end, floor + 1);
        c.closePath();
      }
    };

    // The floor's snow is drawn into its own strip and stamped every frame: its curves are redrawn
    // only when it has changed by a visible amount, at most 10 times a second (every frame while
    // a shake lifts snow off it).
    let groundStrip: HTMLCanvasElement | null = null;
    let groundCtx: CanvasRenderingContext2D | null = null;
    let drawnH = new Float32Array(0);
    let groundDirty = true;
    let groundAt = -1;
    let groundBusy = false;

    /** Redraws the strip between columns i0 and i1 (all of it by default). */
    const renderGround = (i0 = 0, i1 = frontH.length - 1) => {
      const W = snow.width;
      if (!groundStrip || groundStrip.width !== Math.ceil(W * scale) || groundStrip.height !== Math.ceil(GROUND_BOX * scale)) {
        groundStrip = groundStrip ?? document.createElement("canvas");
        groundStrip.width = Math.max(1, Math.ceil(W * scale));
        groundStrip.height = Math.max(1, Math.ceil(GROUND_BOX * scale));
        groundCtx = groundStrip.getContext("2d");
        i0 = 0;
        i1 = frontH.length - 1;
      }
      const c = groundCtx;
      if (!c) return;
      const floor = GROUND_BOX - GROUND_BELOW;
      const full = i0 <= 0 && i1 >= frontH.length - 1;
      const x0 = full ? 0 : Math.max(0, i0 * COL);
      const x1 = full ? W : Math.min(W, i1 * COL);
      c.setTransform(scale, 0, 0, scale, 0, 0);
      c.save();
      if (!full) {
        c.beginPath();
        c.rect(x0, 0, x1 - x0, GROUND_BOX);
        c.clip();
      }
      c.clearRect(x0, 0, x1 - x0, GROUND_BOX);
      // A little wider than the clip, so the curve through the midpoints matches the rest.
      const from = full ? 0 : i0 - 4;
      const to = full ? frontH.length - 1 : i1 + 4;
      c.fillStyle = colors.shade;
      crest(c, backH, true, floor, from, to);
      c.fill();
      c.fillStyle = colors.snow;
      crest(c, frontH, true, floor, from, to);
      c.fill();
      if (colors.edge) {
        c.strokeStyle = colors.edge;
        c.lineWidth = 1;
        crest(c, frontH, false, floor, from, to);
        c.stroke();
      }
      c.restore();
      for (let i = Math.max(0, i0); i <= Math.min(frontH.length - 1, i1); i++) drawnH[i] = frontH[i];
      if (full) {
        groundAt = time;
        groundDirty = false;
      }
    };

    const drawGround = () => {
      const g = snow.ground;
      const n = g.phi.length;
      if (rawH.length !== n) {
        rawH = new Float32Array(n);
        frontH = new Float32Array(n);
        backH = new Float32Array(n);
        drawnH = new Float32Array(n);
        groundDirty = true;
      }
      for (let i = 0; i < n; i++) rawH[i] = g.back[i] * g.phi[i] + 0.85 * g.loose[i];
      smoothInto(rawH, backH);
      for (let i = 0; i < n; i++) rawH[i] = heightOf(g, i);
      smoothInto(rawH, frontH);
      if (groundDirty || groundBusy || phase === "rest") renderGround();
      else {
        // Only where it changed by a visible amount: a landing mark redraws a few dozen px.
        let lo = -1;
        let hi = -1;
        for (let i = 0; i < n; i++) {
          if (Math.abs(frontH[i] - drawnH[i]) > GROUND_STEP) {
            if (lo < 0) lo = i;
            hi = i;
          }
        }
        if (lo >= 0) {
          if ((hi - lo) * COL > snow.width * 0.6) {
            if (time - groundAt >= GROUND_EVERY_S) renderGround();
          } else renderGround(lo - 6, hi + 6);
        }
      }
      if (groundStrip) ctx.drawImage(groundStrip, 0, snow.floor - (GROUND_BOX - GROUND_BELOW), snow.width, GROUND_BOX);
    };

    const draw = () => {
      ctx.setTransform(scale, 0, 0, scale, 0, 0);
      ctx.clearRect(0, 0, snow.width, snow.height);
      drawLights();
      drawFlakes();
      drawCrumble();
      drawGround();
    };

    // The globe's liquid --------------------------------------------------------------------------

    // The window's velocity, smoothed, moves the liquid (snow.ts: slosh); a shake made here adds a
    // short swing to it, so the chimes and a maximize go through the same physics as a real drag.
    const trackWindow = (dt: number) => {
      // WebView2 may keep screenX still during a native drag: Tauri's onMoved fills in. Each
      // source is only compared with itself, and a jump is not a drag (track.ts).
      followWindow(track, window.screenX, window.screenY, movedX, movedY, dt);
      let vx = track.vx;
      if (shakeHold > 0) {
        vx += shakeVelocity(shakeHoldI, SHAKE_S - shakeHold);
        shakeHold -= dt;
      }
      slosh(snow, vx, track.vy);
      groundBusy = lifting(snow);
    };

    const flash = (x: number, y: number, strength: number) => {
      if (phase !== "run" || isStill) return;
      if (strength >= 1) {
        waves[waveK] = time;
        waveK = (waveK + 1) % WAVES;
        puff(snow, x, y, 160, 60 * strength, time);
        if (Math.abs(y - snow.floor) <= 80) {
          groundDirty = true;
          throwSnow(snow, x, 0.8, 80, 0.5, rand, time);
        }
      } else puff(snow, x, y, 120, 40, time);
    };

    // Loop ----------------------------------------------------------------------------------------

    const frame = (nowMs: number) => {
      raf = 0;
      // The system asked for reduced motion: still in this very frame, without waiting for its
      // change event (a busy renderer can deliver it late) or for React to pass it down.
      if (!isStill && phase !== "rest" && systemReducedNow()) {
        control.current?.({ ...mode, still: true });
        if (raf) {
          cancelAnimationFrame(raf);
          raf = 0;
        }
      }
      if (phase === "rest") {
        // One still picture: the floor's snow as it is and the lights at rest, nothing falling.
        prepare();
        flakeAlpha = 0;
        // Whatever a shake lifted or a growing window dropped lands at once, settled: the floor
        // keeps all its snow.
        landAll(snow, time);
        landCrumble(crumble, snow.ground);
        if (snow.ground.unsettled) relaxNow(snow.ground);
        shakeHold = 0;
        draw();
        return;
      }
      raf = requestAnimationFrame(frame);
      if (document.hasFocus()) lastFocused = nowMs;
      // 30 fps at most, 15 after 30 s without focus (with 2 ms of slack for the display clock); at
      // the display's own rate while a growing window's snow falls, for a smooth fall.
      if (!crumble.active && lastDraw && nowMs - lastDraw < frameInterval(nowMs, lastFocused) - 2) return;
      const dt = frozen ? 0 : lastDraw ? Math.min((nowMs - lastDraw) / 1000, 0.1) : 0;
      lastDraw = nowMs;
      prepare();
      time += dt;
      if (opening !== Infinity) {
        if (opening === 0) markOpening(true);
        opening += dt;
        if (opening > 2.5) {
          opening = Infinity;
          markOpening(false);
        }
      }
      if (phase === "fade") {
        flakeAlpha -= (dt * 1000) / FADE_OUT_MS;
        if (flakeAlpha <= 0) phase = "rest";
      } else if (opening === Infinity || opening >= FLAKES_AT) {
        flakeAlpha = Math.min(1, flakeAlpha + (dt * 1000) / FADE_IN_MS);
      }
      // The floor follows the strip above the status bar as it comes and goes.
      snow.floor += (floorTarget - snow.floor) * (1 - Math.exp(-dt / FLOOR_TAU));
      if (dt > 0 && (opening === Infinity || opening >= FLAKES_AT)) step(snow, dt, time, rand);
      if (phase === "run" && dt > 0) trackWindow(dt);
      const falling = stepCrumble(crumble, snow.ground, snow.floor, dt, rand);
      const sliding = relax(snow.ground, dt);
      if (falling || sliding) groundBusy = true;
      settle(snow.ground, dt, phase === "run" && flakeAlpha > 0);
      draw();
    };

    function wake() {
      if (!raf) raf = requestAnimationFrame(frame);
    }

    const startLayoutPolling = () => {
      if (layoutTimer === undefined) layoutTimer = setInterval(readLayout, LAYOUT_EVERY_MS);
    };
    const stopLayoutPolling = () => {
      clearInterval(layoutTimer);
      layoutTimer = undefined;
    };

    // Layout reads on events (tab change, resize, coming back), in every state but minimized.
    let away = false;
    const readTimers: Array<ReturnType<typeof setTimeout>> = [];
    const relayout = (event: "tab" | "resize" | "resume") => {
      if (!sized) return;
      while (readTimers.length) clearTimeout(readTimers.pop());
      for (const ms of layoutReads(event, phase, isStill, away || document.hidden)) {
        if (ms === 0) readLayout();
        else readTimers.push(setTimeout(readLayout, ms));
      }
    };

    control.current = (next) => {
      mode = next;
      const before = phase;
      const wasAway = away;
      const stillChanged = mode.still !== isStill;
      away = mode.away;
      phase = nextPhase(phase, mode.still, mode.paused, mode.away || document.hidden);
      if (mode.still !== isStill) {
        isStill = mode.still;
        markStill(isStill);
        if (isStill) {
          fillGround(snow.ground);
          snow.floor = floorTarget;
          opening = Infinity;
          markOpening(false);
        }
      }
      if (phase === "run" && before !== "run") {
        // Starting or back from a pause: new flakes in new places fade in, never flakes frozen
        // in mid-air. The floor's snow stays as it was.
        for (let i = 0; i < snow.flakes.length; i++) {
          snow.flakes[i] = makeFlake(snow.flakes[i].layer, snow.width, snow.height, rand, true);
        }
        if (before === "rest") flakeAlpha = 0;
        lastDraw = 0;
        track = windowTrack();
        snow.wvx = snow.wvy = 0;
      }
      // Back on screen (from a pause or a minimized window) or a new motion setting: the screen
      // may have changed meanwhile.
      if ((phase === "run" && before !== "run") || (wasAway && !away) || stillChanged) relayout("resume");
      if (phase === "run") startLayoutPolling();
      else stopLayoutPolling();
      wake();
    };

    // Events --------------------------------------------------------------------------------------

    readColors();
    const themes = new MutationObserver(() => {
      readColors();
      // The header changes with the theme, and the string hangs from it.
      relayout("resume");
    });
    themes.observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme"] });
    // Resizes are handled where layout is already done, not inside a frame.
    const sizes = new ResizeObserver(() => {
      fit();
      wake();
    });
    sizes.observe(canvas);
    // A new display scale (another monitor) without a resize: refit and redraw at once, the still
    // picture of reduced motion too, which runs no loop that would notice it.
    let scaleQuery: MediaQueryList | null = null;
    const onScale = () => {
      if (sized) fit();
      wake();
      watchScale();
    };
    function watchScale() {
      scaleQuery?.removeEventListener("change", onScale);
      scaleQuery = typeof window.matchMedia === "function" ? window.matchMedia(`(resolution: ${window.devicePixelRatio || 1}dppx)`) : null;
      scaleQuery?.addEventListener("change", onScale);
    }
    watchScale();
    const focus = () => {
      lastFocused = performance.now();
    };
    window.addEventListener("focus", focus);
    const pointer = (e: PointerEvent) => {
      snow.px = e.clientX;
      snow.py = e.clientY;
    };
    const pointerGone = (e: PointerEvent) => {
      if (!e.relatedTarget) snow.px = snow.py = Number.NaN;
    };
    window.addEventListener("pointermove", pointer, { passive: true });
    document.addEventListener("pointerout", pointerGone, { passive: true });

    // Clicks on the background and finished downloads, as the shader gets them.
    const ripples = useAppStore.subscribe((state, prev) => {
      const r = state.rippleEvent;
      if (r && r !== prev.rippleEvent) flash(r.x, r.y, r.strength);
      if (state.activeTab !== prev.activeTab) relayout("tab");
    });

    // Tauri reports window moves even when WebView2 keeps screenX still during a native drag.
    let unMoved: (() => void) | undefined;
    let alive = true;
    if (isTauriRuntime()) {
      getCurrentWindow()
        .onMoved(({ payload }) => {
          const k = window.devicePixelRatio || 1;
          movedX = payload.x / k;
          movedY = payload.y / k;
        })
        .then(
          (off) => (alive ? (unMoved = off) : off()),
          () => undefined,
        );
    }

    // Christmas night and the chimes, aimed at their moments (never checked per frame).
    let chimeTimer: ReturnType<typeof setTimeout> | undefined;
    let nightTimer: ReturnType<typeof setTimeout> | undefined;
    const scheduleNight = () => {
      clearTimeout(nightTimer);
      const at = now();
      const was = silent;
      silent = silentNight(at);
      // Christmas night snows 1.3× more: the flake count follows when the night starts or ends.
      if (silent !== was && sized) snow.flakes = resizeFlakes(snow.flakes, snow.width, snow.height, rand, silent);
      const y = at.getFullYear();
      const edges = [new Date(y, 11, 24, 18), new Date(y, 11, 26), new Date(y + 1, 11, 24, 18)];
      const next = edges.find((d) => d.getTime() > at.getTime());
      if (next) nightTimer = setTimeout(scheduleNight, Math.min(DAY, next.getTime() - at.getTime() + 50));
    };
    const chime = (rewrite: boolean) => {
      if (phase !== "run" || isStill || document.hidden) return;
      for (let w = 0; w < 3; w++) {
        waves[waveK] = time + w * 0.7;
        waveK = (waveK + 1) % WAVES;
      }
      shakeHold = SHAKE_S;
      shakeHoldI = CHIME_SHAKE;
      emitMoment({ kind: "chime", rewrite });
    };
    const scheduleChime = () => {
      clearTimeout(chimeTimer);
      const at = now();
      const next = nextChime(at);
      if (!next) return;
      const wait = next.at.getTime() - at.getTime();
      chimeTimer = setTimeout(() => {
        if (wait <= DAY) chime(next.rewrite);
        scheduleChime();
      }, Math.min(DAY, wait));
    };
    scheduleNight();
    scheduleChime();

    // Development hooks: never in the production build.
    if (import.meta.env.DEV) {
      window.__natal = {
        seed(n) {
          rand = seeded(n);
          snow.flakes = snow.flakes.map((f) => makeFlake(f.layer, snow.width, snow.height, rand, true));
          wake();
        },
        fill(phi) {
          fillGround(snow.ground, phi);
          groundDirty = true;
          wake();
        },
        freeze(t) {
          frozen = t !== null;
          if (t !== null) time = t;
          if (frozen) {
            // Same picture every time: the floor and the mound's profile at their final values.
            opening = Infinity;
            snow.floor = floorTarget;
            snow.ground.front.set(snow.ground.target.front);
            snow.ground.back.set(snow.ground.target.back);
            groundDirty = true;
          }
          flakeAlpha = phase === "run" ? 1 : flakeAlpha;
          wake();
        },
        shake(intensity) {
          shakeHold = SHAKE_S;
          shakeHoldI = Math.min(1, Math.max(0, intensity));
        },
        complete: (x, y) => flash(x, y, 1),
        click: (x, y) => flash(x, y, 0.75),
        opening() {
          opening = isStill ? Infinity : 0;
          flakeAlpha = 0;
          fillGround(snow.ground, START_FILL);
          emitMoment({ kind: "opening" });
          wake();
        },
        clock(iso) {
          clockOffset = iso ? new Date(iso).getTime() - Date.now() : 0;
          if (!Number.isFinite(clockOffset)) clockOffset = 0;
          scheduleNight();
          scheduleChime();
          snow.flakes = resizeFlakes(snow.flakes, snow.width, snow.height, rand, silent);
          wake();
        },
        probe: () => {
          let extras = 0;
          for (const e of snow.extras) if (e.alive) extras++;
          return {
            ground: groundMass(snow.ground),
            air: airMass(snow),
            extras,
            ux: snow.ux,
            uy: snow.uy,
            swirl: snow.swirl,
            floor: snow.floor,
            flakes: snow.flakes.map((f): [number, number] => [flakeX(f, time), f.y]),
            clumps: crumble.clumps.filter((k) => k.alive).length,
            motes: crumble.motes.filter((m) => m.alive).length,
            falling: crumbleMass(crumble),
          };
        },
      };
    }

    return () => {
      alive = false;
      control.current = null;
      if (raf) cancelAnimationFrame(raf);
      stopLayoutPolling();
      readTimers.forEach(clearTimeout);
      clearTimeout(chimeTimer);
      clearTimeout(nightTimer);
      themes.disconnect();
      sizes.disconnect();
      scaleQuery?.removeEventListener("change", onScale);
      ripples();
      unMoved?.();
      window.removeEventListener("focus", focus);
      window.removeEventListener("pointermove", pointer);
      document.removeEventListener("pointerout", pointerGone);
      if (import.meta.env.DEV) delete window.__natal;
      markOpening(false);
      markStill(false);
      ctx.setTransform(1, 0, 0, 1, 0, 0);
      ctx.clearRect(0, 0, canvas.width, canvas.height);
    };
  }, []);

  useEffect(() => {
    control.current?.({ still, paused, away });
  }, [still, paused, away]);

  return (
    <canvas
      ref={canvasRef}
      className="natal-world"
      aria-hidden="true"
      data-leaving={leaving || undefined}
      style={leaving ? { transitionDuration: `${LEAVE_MS}ms` } : undefined}
    />
  );
}
