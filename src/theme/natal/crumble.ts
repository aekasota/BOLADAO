// What a growing window does to the snow on its floor. The floor drops from
// under it: the snow above the dust breaks into clumps (cohesive, rounded, a little shaded) at the
// old floor line, placed at the same relative position across the new width. They let go one
// after another, starting where the snow was tallest, fall with gravity and a little spin, and on
// the new floor burst into a few motes of powder that rise a little and settle slowly; the snow
// they bring piles up loose and slides to its angle of repose (drift.ts: relax). Every bit of snow
// is kept. A shrinking window only carries its snow along (drift.ts: follow). Fixed pools: after
// the first frame nothing here allocates.

import { anchoredX, COL, follow, heightAt, heightFactor, packNow, pileAt, pileSpan, rebin, relaxNow, type Ground } from "./drift";

export { anchoredX } from "./drift";

export type Clump = {
  x: number;
  /** Centre (px). */
  y: number;
  vx: number;
  vy: number;
  /** Radius (px), snow carried (px²), angle and spin (rad, rad/s), sprite index. */
  r: number;
  mass: number;
  angle: number;
  spin: number;
  shape: number;
  /** Seconds left before it lets go of the old floor. */
  delay: number;
  /** Where it lands, around x (px): the stretch of floor it came from, on the new floor. */
  from: number;
  to: number;
  alive: boolean;
};

export type Mote = {
  x: number;
  y: number;
  vx: number;
  vy: number;
  r: number;
  alpha: number;
  /** Sinking speed it eases to (px/s), and the snow it carries (px²). */
  sink: number;
  mass: number;
  alive: boolean;
};

export type Crumble = {
  clumps: Clump[];
  motes: Mote[];
  /** Something is held, falling or in the air. */
  active: boolean;
  /** Clumps landed and motes born so far (for the tests and the probe). */
  landed: number;
  motesBorn: number;
};

export const MAX_CLUMPS = 64;
export const MAX_MOTES = 384;
/** Clump sprites to pick from (Natal.tsx draws them, sprites.ts makes them). */
export const CLUMP_SHAPES = 6;
/** A size change counts as a grow from this much more area, with at least this much change (px). */
export const GROW_AREA = 1.15;
export const GROW_PX = 200;
/** The floor must drop at least this much (px) for the snow to fall; less, it just lands. */
export const DROP_MIN = 40;
/** Gravity (px/s²) and air drag (1/s): terminal speed 900 px/s, ~0.7 s for a 300 px drop. */
export const GRAVITY = 1800;
export const AIR_DRAG = 2;
/** The break spreads from the tallest snow over this long (s). */
export const STAGGER_S = 0.38;
/** A clump covers at least this many columns of the old floor, and less snow than this (px²) is
 *  no clump. */
export const MIN_SEG = 6;
export const MIN_CLUMP_MASS = 12;
/** Share of a clump that bursts into powder on landing, and the powder's drag (s). */
export const PUFF_SHARE = 0.08;
export const MOTE_TAU = 0.32;

export function crumbleState(): Crumble {
  return {
    clumps: Array.from({ length: MAX_CLUMPS }, () => ({ x: 0, y: 0, vx: 0, vy: 0, r: 4, mass: 0, angle: 0, spin: 0, shape: 0, delay: 0, from: 0, to: 0, alive: false })),
    motes: Array.from({ length: MAX_MOTES }, () => ({ x: 0, y: 0, vx: 0, vy: 0, r: 1, alpha: 0.7, sink: 10, mass: 0, alive: false })),
    active: false,
    landed: 0,
    motesBorn: 0,
  };
}

/** Only a clearly bigger window breaks the snow (maximize, full screen). */
export function grows(w0: number, h0: number, w1: number, h1: number): boolean {
  return w1 * h1 >= w0 * h0 * GROW_AREA && Math.abs(w1 - w0) + Math.abs(h1 - h0) >= GROW_PX;
}

/** Snow held, falling or in the air (px²). */
export function crumbleMass(c: Crumble): number {
  let m = 0;
  for (const k of c.clumps) if (k.alive) m += k.mass;
  for (const p of c.motes) if (p.alive) m += p.mass;
  return m;
}

/** Everything held or in the air lands at once, where it is (a pause, a new size change). */
export function landCrumble(c: Crumble, g: Ground): void {
  if (!c.active) return;
  for (const k of c.clumps) {
    if (!k.alive) continue;
    pileSpan(g, k.x + k.from, k.x + k.to, k.mass);
    k.alive = false;
  }
  for (const p of c.motes) {
    if (!p.alive) continue;
    pileAt(g, Math.min(Math.max(p.x, 0), g.width), p.mass, 2);
    p.alive = false;
  }
  c.active = false;
}

/**
 * The window changed from the old ground (floor at `oldFloor`, `oldHeight` tall) to `next` (fresh
 * from makeGround, empty; floor at `nextFloor`). A shrink or a small change follows the window; a
 * grow keeps all the snow, rebinned at the same relative position: the dust goes straight to the
 * new floor and the rest falls as clumps (or, with `still`, lands and settles at once). Returns
 * whether anything falls.
 */
export function reground(
  c: Crumble,
  old: Ground,
  oldFloor: number,
  oldHeight: number,
  next: Ground,
  nextFloor: number,
  nextHeight: number,
  rand: () => number,
  still: boolean,
): boolean {
  // Whatever is still falling lands where it is, and the old floor settles first: the next window
  // gets settled snow, never a half-made pile.
  const wasFalling = c.active;
  landCrumble(c, old);
  if (wasFalling || old.unsettled) relaxNow(old);
  if (!grows(old.width, oldHeight, next.width, nextHeight)) {
    follow(old, next);
    return false;
  }
  const n0 = old.phi.length;
  const baseOld = 3 * heightFactor(oldHeight);
  const falls = !still && nextFloor - oldFloor >= DROP_MIN;
  const mapX = anchoredX(old.width, next.width);
  // What stays: the dust of each old column, or all of it when nothing falls, rebinned to the new
  // floor mass for mass through the same map a shrinking window inverts (drift.ts: follow).
  const H = (k: number) => old.front[k] * old.phi[k] + old.loose[k];
  rebin(old, next, mapX, (k) => (falls ? Math.min(H(k), baseOld) : H(k)));
  next.unsettled = true;
  if (!falls) {
    if (still) {
      relaxNow(next);
      packNow(next);
    }
    return false;
  }
  // What falls: the snow above the dust, cut out of the old mound as it stood (thick parts in two
  // layers, thin edges as crumbs). Corner mounds keep their distance from their wall, as the
  // profile places them, and land at their own size; the floor between them stretches.
  const scaleX = next.width / Math.max(1, old.width);
  let top = 0;
  let busy = 0;
  for (let k = 0; k < n0; k++) {
    const e = H(k) - baseOld;
    if (e > top) top = e;
    if (e > 0.3) busy++;
  }
  const seg = Math.max(MIN_SEG, Math.ceil((busy * 1.4) / MAX_CLUMPS));
  let k = 0;
  while (k < n0) {
    const e0 = H(k) - baseOld;
    if (!(e0 > 0.3)) {
      if (e0 > 0) pileAt(next, mapX(k * COL), e0 * COL, 3);
      k++;
      continue;
    }
    const want = Math.max(2, Math.round(seg * (0.6 + 0.9 * rand())));
    let mass = 0;
    let mx = 0;
    let tallest = 0;
    const from = k;
    while (k < n0 && k - from < want && H(k) - baseOld > 0.3) {
      const e = H(k) - baseOld;
      mass += e * COL;
      mx += e * COL * k * COL;
      if (e > tallest) tallest = e;
      k++;
    }
    const x = mapX(mx / mass);
    // The stretch of floor this snow came from, on the new floor: it lands back over it.
    const spanFrom = mapX(from * COL) - x;
    const spanTo = mapX(k * COL) - x;
    // A thick part breaks in two layers, the lower one first.
    const layers = tallest > 15 && mass > 4 * MIN_CLUMP_MASS ? 2 : 1;
    // From the tallest snow outward, a little uneven, the whole cascade within half a second.
    const lead = Math.min(0.42, STAGGER_S * (1 - tallest / top) * (0.6 + 0.8 * rand()) + 0.05 * rand());
    for (let layer = 0; layer < layers; layer++) {
      const share = layers === 1 ? 1 : layer === 0 ? 0.55 : 0.45;
      const m = mass * share;
      let slot = 0;
      while (slot < MAX_CLUMPS && c.clumps[slot].alive) slot++;
      if (m < MIN_CLUMP_MASS || slot >= MAX_CLUMPS) {
        pileAt(next, x, m, 3);
        continue;
      }
      const q = c.clumps[slot];
      const r = Math.min(15, Math.max(2.5, Math.sqrt(m / Math.PI) * 1.05));
      q.alive = true;
      q.mass = m;
      q.r = r;
      q.x = Math.min(Math.max(x, 0), next.width);
      q.from = spanFrom;
      q.to = spanTo;
      // Where that piece of snow was: from the old dust up to the top of the mound.
      const bottom = oldFloor - baseOld - (layers === 2 && layer === 1 ? tallest * 0.5 : 0);
      q.y = bottom - Math.max(r * 0.8, (tallest / layers) * 0.5);
      q.vx = (rand() - 0.5) * 16;
      q.vy = 20 + 60 * rand();
      q.angle = rand() * Math.PI * 2;
      q.spin = (rand() < 0.5 ? -1 : 1) * (0.35 + 0.75 * rand());
      q.shape = Math.floor(rand() * CLUMP_SHAPES) % CLUMP_SHAPES;
      q.delay = lead + layer * (0.03 + 0.03 * rand());
      c.active = true;
    }
  }
  return c.active;
}

function puffAt(c: Crumble, g: Ground, x: number, floor: number, mass: number, r: number, rand: () => number): void {
  const count = 6 + Math.min(6, Math.floor(mass / 45));
  const each = mass / count;
  let left = mass;
  let slot = 0;
  for (let n = 0; n < count; n++) {
    while (slot < MAX_MOTES && c.motes[slot].alive) slot++;
    if (slot >= MAX_MOTES) break;
    const p = c.motes[slot];
    p.alive = true;
    p.mass = each;
    p.r = 0.5 + 0.45 * rand();
    p.x = Math.min(Math.max(x + (rand() - 0.5) * r * 1.4, 0), g.width);
    p.y = floor - heightAt(g, p.x) - p.r - 1;
    p.vx = (rand() - 0.5) * 2 * (20 + 45 * rand());
    p.vy = -(30 + 45 * rand());
    p.sink = 8 + 6 * rand();
    p.alpha = 0.3 + 0.3 * rand();
    left -= each;
    c.motesBorn++;
  }
  if (left > 1e-9) pileAt(g, x, left, 2);
}

/**
 * One step of `dt` seconds: held clumps count down, falling ones fall (gravity, linear drag, exact
 * over dt) and turn, landed ones pile up and burst into motes, motes rise a little and sink back.
 * Returns whether anything is in the air or the ground changed; with nothing going on, it touches
 * nothing.
 */
export function stepCrumble(c: Crumble, g: Ground, floor: number, dt: number, rand: () => number): boolean {
  if (!c.active || !(dt > 0)) return false;
  let any = false;
  const e = Math.exp(-AIR_DRAG * dt);
  const vt = GRAVITY / AIR_DRAG;
  for (const k of c.clumps) {
    if (!k.alive) continue;
    any = true;
    // Held until its delay runs out, then it falls for the rest of the frame: the same fall at
    // any frame rate.
    let t = dt;
    if (k.delay > 0) {
      k.delay -= dt;
      if (k.delay > 0) continue;
      t = -k.delay;
      k.delay = 0;
    }
    const ek = t === dt ? e : Math.exp(-AIR_DRAG * t);
    const v0 = k.vy;
    k.vy = vt + (v0 - vt) * ek;
    k.y += vt * t + ((v0 - vt) * (1 - ek)) / AIR_DRAG;
    k.x = Math.min(Math.max(k.x + k.vx * t, 0), g.width);
    k.angle += k.spin * t;
    const surface = floor - heightAt(g, k.x);
    if (k.y + 0.55 * k.r >= surface) {
      k.alive = false;
      c.landed++;
      const puff = PUFF_SHARE * k.mass;
      pileSpan(g, k.x + k.from, k.x + k.to, k.mass - puff);
      puffAt(c, g, k.x, floor, puff, k.r, rand);
    }
  }
  const em = Math.exp(-dt / MOTE_TAU);
  for (const p of c.motes) {
    if (!p.alive) continue;
    any = true;
    const vx0 = p.vx;
    const vy0 = p.vy;
    p.vx = vx0 * em;
    p.vy = p.sink + (vy0 - p.sink) * em;
    p.x = Math.min(Math.max(p.x + vx0 * MOTE_TAU * (1 - em), 0), g.width);
    p.y += p.sink * dt + (vy0 - p.sink) * MOTE_TAU * (1 - em);
    if (p.y + p.r >= floor - heightAt(g, p.x)) {
      p.alive = false;
      pileAt(g, p.x, p.mass, 2);
    }
  }
  c.active = false;
  for (const k of c.clumps) if (k.alive) c.active = true;
  if (!c.active) for (const p of c.motes) if (p.alive) c.active = true;
  return any;
}
