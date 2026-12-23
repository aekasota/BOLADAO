// Falling snow inside a snow globe: three layers with sway and a soft
// wind, flakes that shy away from the pointer, puffs from clicks and finished downloads, and the
// globe's liquid. Moving the window pushes the liquid against the window's acceleration: it
// sloshes in one big cell, swirls in a few slow eddies and calms down, and the flakes in the air
// follow it with viscous drag. A strong shake lifts snow off the mound (it leaves the floor and
// comes back to it as it lands, so none is lost) and lets it sink back slowly. At rest nothing
// rises: the snow falls calmly from the top. Pure state and functions: Natal.tsx only draws. After
// the first frame a step allocates nothing.

import { COL, deposit, heightAt, lift, liftedAt, restore, type Ground } from "./drift";

export type Flake = {
  /** Resting column; the sway moves the flake around it and the wind carries it. */
  x0: number;
  y: number;
  /** Radius in CSS px. */
  r: number;
  /** Fall speed in px/s, always above zero. */
  speed: number;
  /** Layer index in LAYERS (0 far, 1 middle, 2 near). */
  layer: number;
  alpha: number;
  /** Sway amplitude (px), period (s) and phase (rad). */
  amp: number;
  period: number;
  phase: number;
  /** Velocity from puffs and throws (px/s), fading with τ = 0,7 s. */
  vx: number;
  vy: number;
  /** Velocity the liquid gives it (px/s), easing to the liquid's own with τ = LIQUID_DRAG. */
  lx: number;
  ly: number;
  /** Snow lifted off the floor (a shake or a puff near it): it lands once, gives `mass` back and is
   *  gone. */
  extra: boolean;
  /** Floor snow it carries (px²); extras only. */
  mass: number;
  alive: boolean;
};

type Range = readonly [number, number];
export type Layer = { share: number; r: Range; speed: Range; alpha: Range; wind: number };

/** Far 55%, middle 33%, near 12%. */
export const LAYERS: readonly Layer[] = [
  { share: 0.55, r: [0.8, 1.2], speed: [12, 18], alpha: [0.4, 0.55], wind: 0.5 },
  { share: 0.33, r: [1.3, 1.9], speed: [18, 26], alpha: [0.55, 0.75], wind: 0.75 },
  { share: 0.12, r: [2.0, 2.8], speed: [26, 36], alpha: [0.75, 0.9], wind: 1 },
];

export const SWAY_AMP: Range = [4, 14];
export const SWAY_PERIOD: Range = [5, 11];
/** Height where a flake is born, behind the header. */
export const BIRTH_Y = -6;
export const FPS = 30;
export const FPS_UNFOCUSED = 15;
/** Time without focus before the frame rate drops, like the shader. */
export const UNFOCUSED_AFTER_MS = 30_000;
/** Time constant (s) of a puff's push and of a throw: the liquid slows them down. */
export const PUFF_TAU = 0.7;
/** Pointer: flakes within this radius step aside at up to POINTER_PUSH px/s. */
export const POINTER_RADIUS = 64;
export const POINTER_PUSH = 36;

/** The liquid: px/s of slosh per px/s of change in the window's velocity, how fast the slosh dies
 *  down (s), and its ceiling (px/s, a jump to another monitor stays a slosh). */
export const LIQUID_GAIN = 0.08;
export const LIQUID_TAU = 0.6;
export const LIQUID_MAX = 240;
/** Flakes follow the liquid with this lag (s): viscous drag, no jumps. */
export const LIQUID_DRAG = 0.3;
/** Eddies: every change of the slosh stirs them by this share of it, so a shake (one reversal
 *  after another) builds them up where a plain drag barely does; they fade slowly (s) and never
 *  pass SWIRL_MAX (px/s). Their strength is the shake's energy. */
export const SWIRL_GAIN = 0.08;
export const SWIRL_TAU = 2.2;
export const SWIRL_MAX = 120;
/** Turbulence: each flake also wobbles with its own phase, this share of the eddies' strength, so
 *  the snow a shake lifts spreads out like a cloud instead of moving as one clump. */
export const TURBULENCE = 0.55;

/** Lifting: the drive on the floor's snow is the slosh's strength where it flows up (the same in any
 *  window shape) plus STIR_LIFT of the eddies' strength (px/s), so the energy a shake builds up
 *  counts as much as its peak. Above LIFT_FLOW, this share of the snow over SHAKE_LEAST leaves each
 *  second per px/s, times 1 + swirl/LIFT_SWIRL; and the fill a shake never goes under (the corner
 *  mounds stay). A plain drag or a light shake stays under LIFT_FLOW even without any smoothing. */
export const LIFT_FLOW = 180;
export const STIR_LIFT = 1;
export const ERODE = 0.08;
export const LIFT_SWIRL = 25;
export const SHAKE_LEAST = 0.35;
/** Fastest a lifted flake leaves the floor (px/s), before the liquid slows it. */
export const LIFT_V_MAX = 220;
/** One extra per this much lifted snow (px²), and at most this many in the air. */
export const EXTRA_PER_AREA = 14;
export const MAX_EXTRAS = 120;
/** Lifted snow sinks at this share of a middle flake's speed: it settles slowly. */
export const SINK = 0.6;
/** A puff near the floor throws its snow up at −(THROW_BASE + THROW_RANGE·I·rand) px/s. */
export const THROW_BASE = 60;
export const THROW_RANGE = 200;

/** A shake made here (the chimes, a maximize, the development hook): the window swung ±SHAKE_V px/s
 *  at SHAKE_HZ for SHAKE_S s, times its intensity. */
export const SHAKE_V = 2600;
export const SHAKE_HZ = 2.5;
export const SHAKE_S = 0.8;

/** Flakes for a window: one per 22,000 px², between 24 and 64; ×1,3 on Christmas night, up to 80. */
export function flakeCount(width: number, height: number, silentNight = false): number {
  if (!(width > 0) || !(height > 0)) return 0;
  const n = Math.min(64, Math.max(24, Math.round((width * height) / 22_000)));
  return silentNight ? Math.min(80, Math.round(n * 1.3)) : n;
}

/** Layer index of the i-th flake out of n, so the shares hold for any n. */
export function layerOf(i: number, n: number): number {
  const at = n > 0 ? (i + 0.5) / n : 0;
  return at < LAYERS[0].share ? 0 : at < LAYERS[0].share + LAYERS[1].share ? 1 : 2;
}

const pick = ([a, b]: Range, rand: () => number) => a + (b - a) * rand();

/**
 * A new flake of the given layer. `spread` scatters it over the whole height (first frame, new
 * windows, coming back from a pause); otherwise it is born just above the top, at a random column.
 */
export function makeFlake(layer: number, width: number, height: number, rand: () => number, spread: boolean): Flake {
  const l = LAYERS[layer];
  return {
    x0: rand() * width,
    y: spread ? BIRTH_Y + rand() * Math.max(0, height - BIRTH_Y) : BIRTH_Y,
    r: pick(l.r, rand),
    speed: pick(l.speed, rand),
    layer,
    alpha: pick(l.alpha, rand),
    amp: pick(SWAY_AMP, rand),
    period: pick(SWAY_PERIOD, rand),
    phase: rand() * Math.PI * 2,
    vx: 0,
    vy: 0,
    lx: 0,
    ly: 0,
    extra: false,
    mass: 0,
    alive: true,
  };
}

/** Born again just above the top, at a random column, with the same size and speed. */
export function reborn(f: Flake, width: number, rand: () => number): void {
  f.y = BIRTH_Y;
  f.x0 = rand() * width;
  f.vx = 0;
  f.vy = 0;
  f.lx = 0;
  f.ly = 0;
}

/** Wind at time `t` (s), in px/s: w(t) = 5·sin(2πt/29) + 2,5·sin(2πt/11 + 1,3). */
export function wind(t: number): number {
  return 5 * Math.sin((2 * Math.PI * t) / 29) + 2.5 * Math.sin((2 * Math.PI * t) / 11 + 1.3);
}

/** Horizontal position at time `t` (s): x = x0 + a·sin(2π·t/P + θ). */
export function flakeX(f: Flake, t: number): number {
  return f.x0 + f.amp * Math.sin((2 * Math.PI * t) / f.period + f.phase);
}

/** Minimum time between two drawn frames. */
export function frameInterval(now: number, lastFocused: number): number {
  return 1000 / (now - lastFocused > UNFOCUSED_AFTER_MS ? FPS_UNFOCUSED : FPS);
}

/**
 * What the drawing loop does: `run` animates, `fade` lets the flakes fade out for --dur-med
 * before stopping, `rest` draws one still picture and stops.
 */
export type Phase = "run" | "fade" | "rest";

/**
 * The loop's next phase. Reduced motion never runs. A pause while the window is visible (Game
 * Mode) fades the flakes out first; a hidden or minimized window stops at once.
 */
export function nextPhase(current: Phase, still: boolean, paused: boolean, hidden: boolean): Phase {
  if (still) return "rest";
  if (!paused) return "run";
  if (hidden) return "rest";
  return current === "rest" ? "rest" : "fade";
}

/** After a tab change the new screen animates in: read the layout now and once it has settled. */
export const TAB_READS_MS = [60, 350, 800] as const;

/**
 * When to read the layout again (ms from now) after an event, whatever the loop is doing: running,
 * paused or still with reduced motion (the floor and the free band change with the screen, and a
 * still picture must follow them too). Nothing while minimized: coming back is a "resume".
 */
export function layoutReads(event: "tab" | "resize" | "resume", phase: Phase, still: boolean, away: boolean): number[] {
  void phase;
  void still;
  if (away) return [];
  return event === "tab" ? [...TAB_READS_MS] : [0];
}

/**
 * Flakes for a new size: the ones already falling keep their place, the difference is added or
 * dropped, and a flake whose layer changed with the new count takes that layer's size and speed.
 */
export function resizeFlakes(flakes: Flake[], width: number, height: number, rand: () => number, silent = false): Flake[] {
  const before = flakes.length;
  const n = flakeCount(width, height, silent);
  const next = flakes.slice(0, n);
  next.forEach((f, i) => {
    if (f.x0 > width || f.x0 < 0) f.x0 = rand() * width;
    if (f.y > height) f.y = rand() * height;
    const layer = layerOf(i, n);
    if (layer !== layerOf(i, before)) {
      const l = LAYERS[layer];
      f.layer = layer;
      f.r = pick(l.r, rand);
      f.speed = pick(l.speed, rand);
      f.alpha = pick(l.alpha, rand);
    }
  });
  for (let i = next.length; i < n; i++) next.push(makeFlake(layerOf(i, n), width, height, rand, true));
  return next;
}

/** Everything a step needs and keeps between frames. */
export type Snow = {
  width: number;
  height: number;
  /** The floor's top (CSS px): the bottom of the globe. */
  floor: number;
  flakes: Flake[];
  /** Snow lifted off the floor, a fixed pool. */
  extras: Flake[];
  ground: Ground;
  /** The liquid's slosh (px/s), against the window's acceleration, and its eddies' strength. */
  ux: number;
  uy: number;
  swirl: number;
  /** The window's velocity at the last slosh (px/s). */
  wvx: number;
  wvy: number;
  /** Snow lifted but not yet a flake (px²), and the x where the last one left the floor. */
  carry: number;
  liftX: number;
  /** Pointer position, or NaN when it left the window. */
  px: number;
  py: number;
};

/** A pool of extras, all asleep. */
export function extraPool(): Flake[] {
  return Array.from({ length: MAX_EXTRAS }, () => ({
    x0: 0,
    y: 0,
    r: 1.6,
    speed: 16,
    layer: 1,
    alpha: 0.65,
    amp: 0,
    period: 8,
    phase: 0,
    vx: 0,
    vy: 0,
    lx: 0,
    ly: 0,
    extra: true,
    mass: 0,
    alive: false,
  }));
}

/**
 * The window moved at (vx, vy) px/s (smoothed): the liquid takes the change against itself,
 * Δu = −LIQUID_GAIN·Δv, the inertia of a liquid in a globe that was pushed. A steady drag gives
 * nothing once the slosh has died down; a shake keeps feeding it.
 */
export function slosh(s: Snow, vx: number, vy: number): void {
  if (!Number.isFinite(vx) || !Number.isFinite(vy)) return;
  const dux = -LIQUID_GAIN * (vx - s.wvx);
  const duy = -LIQUID_GAIN * (vy - s.wvy);
  s.ux += dux;
  s.uy += duy;
  s.wvx = vx;
  s.wvy = vy;
  s.swirl = Math.min(SWIRL_MAX, s.swirl + SWIRL_GAIN * Math.hypot(dux, duy));
  const m = Math.hypot(s.ux, s.uy);
  if (m > LIQUID_MAX) {
    s.ux *= LIQUID_MAX / m;
    s.uy *= LIQUID_MAX / m;
  }
}

/** A shake made here, `elapsed` s into it: the window's velocity it stands for (px/s). */
export function shakeVelocity(intensity: number, elapsed: number): number {
  if (!(elapsed >= 0) || elapsed > SHAKE_S) return 0;
  return intensity * SHAKE_V * Math.sin(2 * Math.PI * SHAKE_HZ * elapsed);
}

/**
 * The liquid's velocity at (x, y) at time t, into `out` (px/s). A sideways slosh runs in one cell
 * (along the bottom with it, up the wall it reaches, back along the top); an up-and-down one in two
 * (up or down the middle, back along the walls); three slow cellular eddies swirl on top. Every part
 * comes from a stream function, so the flow is smooth and gathers no flakes anywhere.
 */
export function flow(s: Snow, x: number, y: number, t: number, out: { u: number; v: number }): void {
  let u = 0;
  let v = 0;
  if (s.ux !== 0 || s.uy !== 0) {
    const W = s.width > 0 ? s.width : 1;
    const H = s.floor > 0 ? s.floor : 1;
    const X = (Math.PI * x) / W;
    const Y = (Math.PI * Math.min(Math.max(y, 0), H)) / H;
    const sx = Math.sin(X);
    const cx = Math.cos(X);
    const sy = Math.sin(Y);
    const cy = Math.cos(Y);
    u += -s.ux * sx * cy + s.uy * (W / (2 * H)) * 2 * sx * cx * cy;
    v += s.ux * (H / W) * cx * sy - s.uy * (cx * cx - sx * sx) * sy;
  }
  if (s.swirl > 0) {
    // λ = 420, 240 and 120 px, each drifting its own way.
    const a1 = 0.015 * x + 0.5 * t;
    const b1 = 0.015 * y - 0.37 * t + 1.1;
    const a2 = 0.026 * x - 0.8 * t + 2.3;
    const b2 = 0.026 * y + 0.61 * t + 0.4;
    const a3 = 0.052 * x + 1.1 * t + 0.7;
    const b3 = 0.052 * y - 0.9 * t + 2.9;
    u += s.swirl * (Math.sin(a1) * Math.cos(b1) + 0.6 * Math.sin(a2) * Math.cos(b2) + 0.35 * Math.sin(a3) * Math.cos(b3));
    v -= s.swirl * (Math.cos(a1) * Math.sin(b1) + 0.6 * Math.cos(a2) * Math.sin(b2) + 0.35 * Math.cos(a3) * Math.sin(b3));
  }
  out.u = u;
  out.v = v;
}

/** The liquid lifts snow somewhere: its strongest drive on the floor passes LIFT_FLOW. */
export function lifting(s: Snow): boolean {
  return Math.abs(s.ux) + Math.abs(s.uy) + STIR_LIFT * s.swirl > LIFT_FLOW;
}

/**
 * The slosh's push on the floor's snow at x (px/s): its strength, whatever the window's shape,
 * where the liquid flows up (the wall a sideways slosh reaches, the middle or the walls for an
 * up-and-down one).
 */
function drive(s: Snow, x: number): number {
  const c = Math.cos((Math.PI * x) / (s.width > 0 ? s.width : 1));
  return -s.ux * c + s.uy * (2 * c * c - 1);
}

/** Upward flow of the slosh at x, halfway up the globe (px/s): what a lifted flake leaves with. */
function upflow(s: Snow, x: number): number {
  const W = s.width > 0 ? s.width : 1;
  const H = s.floor > 0 ? s.floor : 1;
  const c = Math.cos((Math.PI * x) / W);
  return -s.ux * (H / W) * c + s.uy * (2 * c * c - 1);
}

/**
 * Wakes an extra on the floor's snow at x, carrying `mass` px² of it, thrown at (vx, vy) px/s (the
 * liquid slows that down with τ = 0,7 s). Returns false when the pool is full.
 */
export function launchExtra(s: Snow, x: number, vx: number, vy: number, mass: number, rand: () => number, t = 0): boolean {
  for (let i = 0; i < s.extras.length; i++) {
    const e = s.extras[i];
    if (e.alive) continue;
    const l = LAYERS[1];
    e.alive = true;
    e.mass = mass;
    e.r = pick(l.r, rand);
    e.speed = pick(l.speed, rand) * SINK;
    e.alpha = pick(l.alpha, rand);
    e.amp = pick(SWAY_AMP, rand);
    e.period = pick(SWAY_PERIOD, rand);
    e.phase = rand() * Math.PI * 2;
    // At x right now, whatever its sway.
    e.x0 = x - e.amp * Math.sin((2 * Math.PI * t) / e.period + e.phase);
    e.y = s.floor - heightAt(s.ground, x) - e.r - 0.5;
    e.vx = vx;
    e.vy = vy;
    e.lx = 0;
    e.ly = 0;
    return true;
  }
  return false;
}

/** Snow in the air (px²): the extras and what is lifted but not yet a flake. */
export function airMass(s: Snow): number {
  let m = s.carry;
  for (let i = 0; i < s.extras.length; i++) if (s.extras[i].alive) m += s.extras[i].mass;
  return m;
}

/** What is lifted but too little for a flake goes back where it came from. */
function flush(s: Snow): void {
  if (s.carry > 0) restore(s.ground, s.liftX, s.carry);
  s.carry = 0;
}

/**
 * Everything in the air lands at once and the liquid stops (the loop stops: a pause, reduced
 * motion). The floor gets all its snow back.
 */
export function landAll(s: Snow, t = 0): void {
  for (let i = 0; i < s.extras.length; i++) {
    const e = s.extras[i];
    if (!e.alive) continue;
    restore(s.ground, Math.min(Math.max(flakeX(e, t), 0), s.width), e.mass);
    e.alive = false;
    e.mass = 0;
  }
  flush(s);
  s.ux = s.uy = s.swirl = 0;
  s.wvx = s.wvy = 0;
}

/**
 * A puff near the floor at x: φ ×= keep within `radius`, and the snow it takes flies up at
 * −(THROW_BASE + THROW_RANGE·I·rand) px/s, slowed by the liquid. What no flake can carry goes
 * straight back.
 */
export function throwSnow(s: Snow, x: number, keep: number, radius: number, intensity: number, rand: () => number, t = 0): void {
  const mass = lift(s.ground, keep, x, radius);
  let left = mass;
  while (left >= EXTRA_PER_AREA) {
    const vy = -(THROW_BASE + THROW_RANGE * intensity * rand());
    if (!launchExtra(s, liftedAt(s.ground, mass, rand()), rand() * 60 - 30, vy, EXTRA_PER_AREA, rand, t)) break;
    left -= EXTRA_PER_AREA;
  }
  if (left > 0) restore(s.ground, x, left);
}

/**
 * The slosh takes snow off the mound where its upward flow passes LIFT_FLOW, in proportion to the
 * excess, to the energy built up (the swirl) and to the snow above SHAKE_LEAST, never more than
 * the free extras can carry. Every EXTRA_PER_AREA px² becomes an extra, thrown up with the flow
 * and the eddies there.
 */
function erode(s: Snow, dt: number, t: number, rand: () => number): void {
  if (!lifting(s)) {
    flush(s);
    return;
  }
  let free = 0;
  for (let i = 0; i < s.extras.length; i++) if (!s.extras[i].alive) free++;
  const room = free * EXTRA_PER_AREA - s.carry;
  if (room <= 0) return;
  const g = s.ground;
  const { phi, front, lifted, loose } = g;
  const energy = ERODE * (1 + s.swirl / LIFT_SWIRL) * dt;
  const stir = STIR_LIFT * s.swirl - LIFT_FLOW;
  let total = 0;
  for (let i = 0; i < phi.length; i++) {
    const over = drive(s, i * COL) + stir;
    // Loose snow (fresh from a growing window) goes as easily as the packed snow above the least.
    const avail = loose[i] + Math.max(0, phi[i] - SHAKE_LEAST) * front[i];
    if (over <= 0 || !(avail > 0) || !(front[i] > 0)) {
      lifted[i] = 0;
      continue;
    }
    const mass = avail * (1 - Math.exp(-energy * over)) * COL;
    lifted[i] = mass;
    total += mass;
  }
  if (!(total > 0)) {
    flush(s);
    return;
  }
  const k = Math.min(1, room / total);
  for (let i = 0; i < phi.length; i++) {
    if (lifted[i] <= 0) continue;
    lifted[i] *= k;
    // Loose snow first, then the packed snow.
    const take = lifted[i] / COL;
    const fromLoose = Math.min(loose[i], take);
    loose[i] -= fromLoose;
    phi[i] = Math.max(SHAKE_LEAST, phi[i] - (take - fromLoose) / front[i]);
  }
  total *= k;
  s.carry += total;
  while (s.carry >= EXTRA_PER_AREA) {
    const x = Math.min(Math.max(liftedAt(g, total, rand()) + (rand() - 0.5) * 4 * COL, 0), s.width);
    const X = (Math.PI * x) / (s.width > 0 ? s.width : 1);
    const up = Math.min(LIFT_V_MAX, Math.max(0, upflow(s, x)) + 0.8 * s.swirl);
    // Along the bottom with the slosh, scattered; up with the flow there, some more than others.
    const vx = s.ux * Math.sin(X) + (rand() - 0.5) * 140;
    if (!launchExtra(s, x, vx, -up * (0.25 + 0.5 * rand()), EXTRA_PER_AREA, rand, t)) break;
    s.carry -= EXTRA_PER_AREA;
    s.liftX = x;
  }
}

/** A puff at (x, y): flakes within `radius` get `push`·(1 − d/radius) px/s outwards. */
export function puff(s: Snow, x: number, y: number, radius: number, push: number, t: number): void {
  const blow = (f: Flake) => {
    if (!f.alive) return;
    const fx = flakeX(f, t);
    const dx = fx - x;
    const dy = f.y - y;
    const d = Math.hypot(dx, dy);
    if (d >= radius || d === 0) return;
    const v = push * (1 - d / radius);
    f.vx += (dx / d) * v;
    f.vy += (dy / d) * v;
  };
  s.flakes.forEach(blow);
  s.extras.forEach(blow);
}

/** The liquid's velocity at a flake, reused every time. */
const here = { u: 0, v: 0 };

function moveFlake(s: Snow, f: Flake, dt: number, t: number, air: number, fade: number, follow: number, stirred: boolean, rand: () => number): void {
  const { width } = s;
  // The liquid carries it, with viscous drag; at rest what it gave fades away.
  if (stirred) {
    flow(s, flakeX(f, t), f.y, t, here);
    if (s.swirl > 0) {
      // Its own turbulent wobble, from its own period and phase.
      const w = (4.6 * Math.PI * t) / f.period + 1.7 * f.phase;
      const k = TURBULENCE * s.swirl;
      here.u += k * Math.cos(w);
      here.v += k * Math.sin(0.83 * w + f.phase);
    }
    f.lx += (here.u - f.lx) * follow;
    f.ly += (here.v - f.ly) * follow;
  } else if (f.lx !== 0 || f.ly !== 0) {
    f.lx -= f.lx * follow;
    f.ly -= f.ly * follow;
  }
  f.vx *= fade;
  f.vy *= fade;
  f.y += (f.speed + f.vy + f.ly) * dt;
  f.x0 += (air * LAYERS[f.layer].wind + f.vx + f.lx) * dt;
  // The pointer: flakes step aside from it, gently and only sideways, so none is ever lifted.
  if (s.px === s.px) {
    const dx = flakeX(f, t) - s.px;
    const dy = f.y - s.py;
    const d2 = dx * dx + dy * dy;
    if (d2 < POINTER_RADIUS * POINTER_RADIUS) {
      const k = 1 - Math.sqrt(d2) / POINTER_RADIUS;
      f.x0 += (dx < 0 ? -1 : 1) * POINTER_PUSH * k * k * dt;
    }
  }
  if (f.x0 >= width) f.x0 -= width;
  else if (f.x0 < 0) f.x0 += width;
  // Landing on the floor's snow: a flake adds to it, an extra gives back what it took.
  const x = flakeX(f, t);
  if (f.y + f.r >= s.floor - heightAt(s.ground, x)) {
    if (f.extra) {
      restore(s.ground, Math.min(Math.max(x, 0), width), f.mass);
      f.mass = 0;
      f.alive = false;
    } else {
      deposit(s.ground, x, f.r);
      reborn(f, width, rand);
    }
  }
}

/**
 * One step of `dt` seconds at time `t`: the slosh dies down and its eddies fade more slowly, a
 * strong slosh lifts snow off the mound, and every flake falls with the wind and the liquid, steps
 * aside from the pointer and lands on the floor's snow; flakes are born again at the top, extras
 * give their snow back.
 */
export function step(s: Snow, dt: number, t: number, rand: () => number): void {
  if (!(dt > 0)) return;
  const calm = Math.exp(-dt / LIQUID_TAU);
  s.ux *= calm;
  s.uy *= calm;
  if (Math.abs(s.ux) < 0.01) s.ux = 0;
  if (Math.abs(s.uy) < 0.01) s.uy = 0;
  s.swirl *= Math.exp(-dt / SWIRL_TAU);
  if (s.swirl < 0.05) s.swirl = 0;
  erode(s, dt, t, rand);
  const air = wind(t);
  const fade = Math.exp(-dt / PUFF_TAU);
  const follow = 1 - Math.exp(-dt / LIQUID_DRAG);
  const stirred = s.ux !== 0 || s.uy !== 0 || s.swirl > 0;
  for (let i = 0; i < s.flakes.length; i++) moveFlake(s, s.flakes[i], dt, t, air, fade, follow, stirred, rand);
  for (let i = 0; i < s.extras.length; i++) if (s.extras[i].alive) moveFlake(s, s.extras[i], dt, t, air, fade, follow, stirred, rand);
}
