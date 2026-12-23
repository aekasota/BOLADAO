// The snow on the window's floor. A target profile per 2 px column,
// how much of it has filled (φ), the little marks flakes leave when they land (b), and loose snow
// on top (L: what a growing window drops on the new floor), which slides to its angle of repose,
// never passes the ceiling and slowly packs into the profile. Drawn height:
// h(x) = cap(x)·φ(x) + b(x) + L(x). Pure functions over typed arrays: after a resize nothing here
// allocates.

/** CSS px per column. */
export const COL = 2;
/** Fill when the theme starts. */
export const START_FILL = 0.3;
/** Seconds: φ grows with dφ/dt = (1 − φ)/GROW_S while it snows. */
export const GROW_S = 100;
/** Seconds: landing marks settle with this time constant. */
export const SETTLE_S = 2.5;
/** Seconds: the current profile eases to a new target (resize, tab change, free band). */
export const RESHAPE_S = 0.35;
/** Mounds stay this far from the edges of the free band and taper over this width. */
export const BAND_MARGIN = 12;
export const BAND_EASE = 40;
/** Mound limits. */
export const MAX_GUTTER = 220;
export const MAX_MOUND = 24;
export const MAX_HALF_WIDTH = 170;
export const MIN_GUTTER = 30;
/** Dunes on a wide free floor between the corner mounds: from this free width (px) on, fully past
 *  DUNE_FROM + DUNE_RAMP, one every DUNE_SPACING px, DUNE_SHARE of a corner mound tall. */
export const DUNE_FROM = 700;
export const DUNE_RAMP = 420;
export const DUNE_SPACING = 330;
export const DUNE_SHARE = 0.5;
/** Loose snow's ceiling: the tallest mound plus this (px), dust over a free band. */
export const CEIL_EXTRA = 1.5;
/** Loose snow never stands steeper than this (height per px, ~14°) between two columns: soft,
 *  rounded piles at this small scale. */
export const REPOSE = 0.25;
/** Sliding passes per second (each moves 80% of the excess), and at most per frame. */
export const RELAX_HZ = 300;
export const RELAX_MAX_PASSES = 12;
/** Seconds: loose snow packs into the profile with this time constant, where there is room. */
export const PACK_S = 6;

/** Columns for a width. */
export const columns = (width: number) => Math.max(1, Math.floor(Math.max(0, width) / COL) + 1);

/** Ripple on the dust: r(x) = 0,55·sin(2πx/41 + 1,1) + 0,35·sin(2πx/23 + 0,4). */
export function ripple(x: number): number {
  return 0.55 * Math.sin((2 * Math.PI * x) / 41 + 1.1) + 0.35 * Math.sin((2 * Math.PI * x) / 23 + 0.4);
}

/** Lower windows get smaller mounds: k from 0.85 at 620 px tall to 1 at 1000 px. */
export function heightFactor(height: number): number {
  const t = Math.min(1, Math.max(0, (height - 620) / 380));
  return 0.85 + 0.15 * (Number.isFinite(t) ? t : 0);
}

const smooth = (t: number) => (t <= 0 ? 0 : t >= 1 ? 1 : t * t * (3 - 2 * t));

/** One corner mound at distance `d` from its wall: A·(1 − u²)², zero past its half-width. */
function mound(d: number, height: number, peak: number, half: number): number {
  const u = Math.abs(d - peak) / half;
  if (u >= 1) return 0;
  const v = 1 - u * u;
  return height * v * v;
}

type Corner = { a: number; peak: number; half: number; backPeak: number; backHalf: number };

function corner(gutter: number, k: number): Corner | null {
  if (gutter < MIN_GUTTER) return null;
  const half = Math.min(0.9 * gutter + 10, MAX_HALF_WIDTH);
  return { a: Math.min(0.2 * gutter, MAX_MOUND) * k, peak: 0.45 * gutter, half, backPeak: 0.95 * gutter, backHalf: 1.2 * half };
}

export type Profile = {
  front: Float32Array;
  back: Float32Array;
  /** Highest loose snow may stand per column (px). */
  ceil: Float32Array;
};

/** A fixed pseudo-random number in [0, 1) for a dune's index and a salt. */
const jitter = (j: number, salt: number) => {
  const v = Math.sin(j * 12.9898 + salt * 78.233) * 43758.5453;
  return v - Math.floor(v);
};

/**
 * Target heights per column: a dust of about 3 px everywhere, a mound in each free corner
 * (a back crest behind it for depth), and only dust over the free band where content reaches the
 * floor. `clearLeft`/`clearRight` are the outer edges of the content that counts, or null when
 * none does.
 */
export function capProfile(
  width: number,
  height: number,
  clearLeft: number | null,
  clearRight: number | null,
  out?: Profile,
): Profile {
  const n = columns(width);
  const front = out && out.front.length === n ? out.front : new Float32Array(n);
  const back = out && out.back.length === n ? out.back : new Float32Array(n);
  const ceil = out && out.ceil.length === n ? out.ceil : new Float32Array(n);
  const k = heightFactor(height);
  const dust = 3 * k;
  const free = clearLeft !== null && clearRight !== null;
  const gutterL = free ? Math.min(MAX_GUTTER, Math.max(0, clearLeft - BAND_MARGIN)) : Math.min(0.2 * width, MAX_GUTTER);
  const gutterR = free ? Math.min(MAX_GUTTER, Math.max(0, width - clearRight - BAND_MARGIN)) : gutterL;
  const bandFrom = free ? clearLeft - BAND_MARGIN : 0;
  const bandTo = free ? clearRight + BAND_MARGIN : 0;
  const left = corner(gutterL, k);
  const right = corner(gutterR, k);
  const top = MAX_MOUND * k + dust + CEIL_EXTRA;
  // Dunes over the free floor between the corner mounds, only when nothing reaches the floor and
  // it is wide (full screen): a gentle windward side, a steeper lee, each a little different.
  const from = left ? left.peak + 0.75 * left.half : 0;
  const to = width - (right ? right.peak + 0.75 * right.half : 0);
  const span = to - from;
  const dunes = !free && span > DUNE_FROM ? Math.max(1, Math.round(span / DUNE_SPACING)) : 0;
  const duneA = DUNE_SHARE * MAX_MOUND * k * smooth((span - DUNE_FROM) / DUNE_RAMP);
  for (let i = 0; i < n; i++) {
    const x = i * COL;
    const r = ripple(x);
    let f = dust + r;
    let b = dust + r;
    for (let j = 0; j < dunes; j++) {
      const cell = span / dunes;
      const c = from + (j + 0.5 + (jitter(j, 1) - 0.5) * 0.3) * cell;
      const wind = cell * 0.55 * (0.9 + 0.2 * jitter(j, 3));
      const a = duneA * (0.72 + 0.28 * jitter(j, 2));
      const u = (x - c) / (x < c ? wind : 0.62 * wind);
      if (u > -1 && u < 1) {
        const v = 1 - u * u;
        f += a * v * v;
      }
      // Its back crest, a little behind and lower, for depth.
      const ub = (x - c + 0.3 * wind) / (x < c - 0.3 * wind ? wind : 0.62 * wind);
      if (ub > -1 && ub < 1) {
        const v = 1 - ub * ub;
        b += 0.65 * a * v * v;
      }
    }
    if (left) {
      f += mound(x, left.a, left.peak, left.half);
      b += mound(x, 0.72 * left.a, left.backPeak, left.backHalf);
    }
    if (right) {
      f += mound(width - x, right.a, right.peak, right.half);
      b += mound(width - x, 0.72 * right.a, right.backPeak, right.backHalf);
    }
    let c = top;
    if (free) {
      // Over the whole free band only dust stays, reached through a 40 px ease just outside
      // each edge, so no mound ever sits behind content that reaches the floor.
      const inBand = smooth((x - (bandFrom - BAND_EASE)) / BAND_EASE) * (1 - smooth((x - bandTo) / BAND_EASE));
      const fLimit = dust + 0.6 + 0.5 * r;
      const bLimit = dust + 1;
      if (f > fLimit) f -= (f - fLimit) * inBand;
      if (b > bLimit) b -= (b - bLimit) * inBand;
      c -= (top - fLimit) * inBand;
    }
    front[i] = f;
    back[i] = b;
    ceil[i] = Math.max(c, f);
  }
  return { front, back, ceil };
}

export type Ground = {
  width: number;
  /** Fill per column, 0 to 1. */
  phi: Float32Array;
  /** Landing marks per column, in px. */
  b: Float32Array;
  /** Current profile, easing to the target. */
  front: Float32Array;
  back: Float32Array;
  target: Profile;
  /** Snow lifted in the last shake, per column (px²), for the flakes it becomes. */
  lifted: Float32Array;
  /** Loose snow on top, per column (px; double precision: it moves around a lot). */
  loose: Float64Array;
  /** There is loose snow at all (settle keeps its plain loop while there is none). */
  hasLoose: boolean;
  /** Loose snow may still slide (it landed, or the ceiling changed). */
  unsettled: boolean;
  /** Sliding passes owed to the clock (see relax), and the direction of the next one. */
  relaxClock: number;
  relaxBack: boolean;
};

export function makeGround(width: number, height: number, clearLeft: number | null, clearRight: number | null, fill = START_FILL): Ground {
  const target = capProfile(width, height, clearLeft, clearRight);
  const n = target.front.length;
  return {
    width,
    phi: new Float32Array(n).fill(fill),
    b: new Float32Array(n),
    front: Float32Array.from(target.front),
    back: Float32Array.from(target.back),
    target,
    lifted: new Float32Array(n),
    loose: new Float64Array(n),
    hasLoose: false,
    unsettled: false,
    relaxClock: 0,
    relaxBack: false,
  };
}

/** A new target profile for the same width (the free band or the window height changed). */
export function retarget(g: Ground, height: number, clearLeft: number | null, clearRight: number | null): void {
  capProfile(g.width, height, clearLeft, clearRight, g.target);
  // The ceiling may have dropped under loose snow (a free band appeared): let it slide out.
  g.unsettled = true;
}

/**
 * The same snow on a new width: φ follows the relative position, φnew(x) = φold(x·Lold/Lnew),
 * and so do the current profile and the marks; the target is recomputed.
 */
export function resample(g: Ground, width: number, height: number, clearLeft: number | null, clearRight: number | null): Ground {
  const next = makeGround(width, height, clearLeft, clearRight, 0);
  const last = g.phi.length - 1;
  const ratio = width > 0 ? g.width / width : 0;
  for (let i = 0; i < next.phi.length; i++) {
    const at = i * ratio;
    const a = Math.min(last, Math.max(0, Math.floor(at)));
    const c = Math.min(last, a + 1);
    const f = Math.min(1, Math.max(0, at - a));
    if (last < 0) {
      next.phi[i] = START_FILL;
      continue;
    }
    next.phi[i] = g.phi[a] * (1 - f) + g.phi[c] * f;
    next.b[i] = g.b[a] * (1 - f) + g.b[c] * f;
    next.front[i] = g.front[a] * (1 - f) + g.front[c] * f;
    next.back[i] = g.back[a] * (1 - f) + g.back[c] * f;
    next.loose[i] = g.loose[a] * (1 - f) + g.loose[c] * f;
  }
  next.hasLoose = g.hasLoose;
  return next;
}

/** Corner zone kept at its distance from the wall when the floor changes width (px, at most). */
export const CORNER_ZONE = 352;

/**
 * Where x on a floor `w0` wide goes on one `w1` wide: within the corner zones (the same on both
 * floors) it keeps its distance from its wall, as the profile places the mounds; in between, the
 * floor stretches or closes up evenly. anchoredX(w1, w0) is its exact inverse.
 */
export function anchoredX(w0: number, w1: number): (x: number) => number {
  const a = Math.min(CORNER_ZONE, 0.45 * Math.min(w0, w1));
  if (!(w0 > 2 * a) || !(w1 > 2 * a)) {
    const k = w0 > 0 ? w1 / w0 : 1;
    return (x) => x * k;
  }
  const k = (w1 - 2 * a) / (w0 - 2 * a);
  return (x) => (x <= a ? x : x >= w0 - a ? w1 - (w0 - x) : a + (x - a) * k);
}

/**
 * Adds `part(i)` px of each column of `g` to `next.loose`, mass for mass, through the map from g's
 * floor to next's: each column's snow spreads evenly over where its two edges land.
 */
export function rebin(g: Ground, next: Ground, map: (x: number) => number, part: (i: number) => number): void {
  const n1 = next.loose.length;
  const { loose } = next;
  for (let i = 0; i < g.phi.length; i++) {
    const h = part(i);
    if (!(h > 0)) continue;
    const u0 = map(i * COL);
    const u1 = map((i + 1) * COL);
    if (!(u1 > u0)) continue;
    const density = (h * COL) / (u1 - u0);
    const j1 = Math.min(n1 - 1, Math.floor(u1 / COL));
    for (let j = Math.max(0, Math.floor(u0 / COL)); j <= j1; j++) {
      const overlap = Math.min(u1, (j + 1) * COL) - Math.max(u0, j * COL);
      if (overlap > 0) loose[j] += (density * overlap) / COL;
    }
  }
  next.hasLoose = true;
}

/** A landed flake of radius r at x: a soft mark of 0,4 + 0,25·r px, σ = 2,5 + 2·r. */
export function deposit(g: Ground, x: number, r: number): void {
  const amp = 0.4 + 0.25 * r;
  const sigma = 2.5 + 2 * r;
  const reach = Math.ceil((3 * sigma) / COL);
  const center = Math.round(x / COL);
  const { b } = g;
  for (let k = -reach; k <= reach; k++) {
    const i = center + k;
    if (i < 0 || i >= b.length) continue;
    const dx = i * COL - x;
    b[i] += amp * Math.exp((-dx * dx) / (2 * sigma * sigma));
  }
}

/**
 * The same snow on another window, following it: the drawn snow is rebinned mass for mass through
 * anchoredX (the corner mounds stay as they are at their walls, the floor between closes up or
 * stretches), the exact inverse of what a growing window does. In the corner zones it stands up to
 * the ceiling; between them, only up to the profile: what a closing floor cannot hold there goes
 * with the window, never a bank across the middle. Nothing slides: what fits the profile is
 * packed, the rest stays loose on top.
 */
export function follow(g: Ground, next: Ground): void {
  next.loose.fill(0);
  rebin(g, next, anchoredX(g.width, next.width), (i) => g.front[i] * g.phi[i] + g.loose[i]);
  const zone = Math.min(CORNER_ZONE, 0.45 * Math.min(g.width, next.width));
  let any = false;
  for (let i = 0; i < next.phi.length; i++) {
    const x = i * COL;
    let h = next.loose[i];
    const top = x <= zone || x >= next.width - zone ? next.target.ceil[i] : next.front[i];
    if (h > top) h = top;
    const cap = next.front[i];
    const p = cap > 0 ? Math.min(1, h / cap) : 0;
    next.phi[i] = p;
    next.loose[i] = Math.max(0, h - cap * p);
    next.b[i] = 0;
    if (next.loose[i] > 0) any = true;
  }
  next.hasLoose = any;
  next.unsettled = false;
}

export function settle(g: Ground, dt: number, snowing: boolean): void {
  if (!(dt > 0)) return;
  if (g.hasLoose) {
    settleLoose(g, dt, snowing);
    return;
  }
  const { phi, b, front, back, target } = g;
  const reshape = 1 - Math.exp(-dt / RESHAPE_S);
  const settleK = 1 - Math.exp(-dt / SETTLE_S);
  const grow = snowing ? 1 - Math.exp(-dt / GROW_S) : 0;
  for (let i = 0; i < phi.length; i++) {
    front[i] += (target.front[i] - front[i]) * reshape;
    back[i] += (target.back[i] - back[i]) * reshape;
    let p = phi[i];
    if (b[i] > 0) {
      const out = b[i] * settleK;
      b[i] -= out;
      p += (0.5 * out) / Math.max(front[i], 3);
    }
    p += (1 - p) * grow;
    phi[i] = p > 1 ? 1 : p;
  }
}

/** settle with loose snow on the floor: it packs, and only the valleys grow. */
function settleLoose(g: Ground, dt: number, snowing: boolean): void {
  const { phi, b, front, back, target, loose } = g;
  const reshape = 1 - Math.exp(-dt / RESHAPE_S);
  const settleK = 1 - Math.exp(-dt / SETTLE_S);
  const grow = snowing ? 1 - Math.exp(-dt / GROW_S) : 0;
  const pack = 1 - Math.exp(-dt / PACK_S);
  let any = false;
  for (let i = 0; i < phi.length; i++) {
    front[i] += (target.front[i] - front[i]) * reshape;
    back[i] += (target.back[i] - back[i]) * reshape;
    let p = phi[i];
    if (b[i] > 0) {
      const out = b[i] * settleK;
      b[i] -= out;
      p += (0.5 * out) / Math.max(front[i], 3);
    }
    const l = loose[i];
    if (l > 0) {
      // Loose snow packs into the profile where it has room (the drawn height stays), and while
      // it snows only what is still below the profile fills.
      const room = (1 - p) * front[i];
      if (room > 0) {
        const q = Math.min(l * pack, room);
        loose[i] = l - q;
        p += q / front[i];
      }
      const gap = 1 - p - loose[i] / front[i];
      if (gap > 0) p += gap * grow;
      if (loose[i] > 1e-6) any = true;
      else loose[i] = 0;
    } else p += (1 - p) * grow;
    phi[i] = p > 1 ? 1 : p;
  }
  g.hasLoose = any;
}

/** Loose snow landed at x: `mass` px², spread with σ = `sigma` px. It may slide (relax). */
export function pileAt(g: Ground, x: number, mass: number, sigma: number): void {
  if (!(mass > 0)) return;
  const { loose } = g;
  const n = loose.length;
  const s = Math.max(1, sigma);
  const reach = Math.ceil((3 * s) / COL);
  const center = Math.min(n - 1, Math.max(0, Math.round(x / COL)));
  let weight = 0;
  for (let k = -reach; k <= reach; k++) {
    const i = center + k;
    if (i >= 0 && i < n) weight += Math.exp((-k * k * COL * COL) / (2 * s * s));
  }
  for (let k = -reach; k <= reach; k++) {
    const i = center + k;
    if (i >= 0 && i < n) loose[i] += (mass * Math.exp((-k * k * COL * COL) / (2 * s * s))) / weight / COL;
  }
  g.hasLoose = true;
  g.unsettled = true;
}

/** Loose snow landed evenly over [a, b) (px): `mass` px². It may slide (relax). */
export function pileSpan(g: Ground, a: number, b: number, mass: number): void {
  if (!(mass > 0)) return;
  if (!(b - a >= COL)) {
    pileAt(g, (a + b) / 2, mass, COL);
    return;
  }
  const { loose } = g;
  const n = loose.length;
  const density = mass / (b - a);
  let placed = 0;
  const j1 = Math.min(n - 1, Math.floor(b / COL));
  for (let j = Math.max(0, Math.floor(a / COL)); j <= j1; j++) {
    const overlap = Math.min(b, (j + 1) * COL) - Math.max(a, j * COL);
    if (overlap > 0) {
      loose[j] += (density * overlap) / COL;
      placed += density * overlap;
    }
  }
  // What falls past a wall stays against it.
  if (mass - placed > 1e-9) loose[a < 0 ? 0 : n - 1] += (mass - placed) / COL;
  g.hasLoose = true;
  g.unsettled = true;
}

/** One sliding pass, left to right or back: returns the height moved (px). */
function relaxPass(g: Ground, back: boolean): number {
  const { phi, front, loose } = g;
  const ceil = g.target.ceil;
  const n = phi.length;
  const lim = REPOSE * COL;
  let moved = 0;
  // Never steeper than the angle of repose: 80% of the excess slides to the lower side, as far as
  // that side's ceiling lets it (a column at its ceiling is a wall: snow piles against it).
  for (let k = 0; k < n - 1; k++) {
    const i = back ? n - 2 - k : k;
    const j = i + 1;
    const hi = front[i] * phi[i] + loose[i];
    const hj = front[j] * phi[j] + loose[j];
    const d = hi - hj;
    if (d > lim) {
      if (loose[i] > 0) {
        const q = Math.min(loose[i], 0.4 * (d - lim), Math.max(0, ceil[j] - hj));
        loose[i] -= q;
        loose[j] += q;
        moved += q;
      }
    } else if (-d > lim && loose[j] > 0) {
      const q = Math.min(loose[j], 0.4 * (-d - lim), Math.max(0, ceil[i] - hi));
      loose[j] -= q;
      loose[i] += q;
      moved += q;
    }
  }
  // Never above the ceiling: each run of columns over it hands its excess (loose snow only) to
  // the columns just outside, half to each side (all to one side at a wall). Snow slides out of
  // a free band in one pass instead of creeping column by column.
  let i = 0;
  while (i < n) {
    if (!(loose[i] > 0 && front[i] * phi[i] + loose[i] > ceil[i] + 1e-9)) {
      i++;
      continue;
    }
    let excess = 0;
    let j = i;
    while (j < n && loose[j] > 0 && front[j] * phi[j] + loose[j] > ceil[j] + 1e-9) {
      const q = Math.min(loose[j], front[j] * phi[j] + loose[j] - ceil[j]);
      loose[j] -= q;
      excess += q;
      j++;
    }
    moved += excess;
    // Outward from both ends to the first columns with room, evenly while both sides have some.
    let a = i - 1;
    let c = j;
    let rest = excess;
    while (rest > 1e-12 && (a >= 0 || c < n)) {
      const ra = a >= 0 ? ceil[a] - front[a] * phi[a] - loose[a] : 0;
      const rc = c < n ? ceil[c] - front[c] * phi[c] - loose[c] : 0;
      if (ra > 1e-9 && rc > 1e-9) {
        const qa = Math.min(ra, rest / 2);
        const qc = Math.min(rc, rest / 2);
        loose[a] += qa;
        loose[c] += qc;
        rest -= qa + qc;
        if (qa >= ra) a--;
        if (qc >= rc) c++;
      } else if (ra > 1e-9) {
        const q = Math.min(ra, rest);
        loose[a] += q;
        rest -= q;
        a--;
        if (c < n) c++;
      } else if (rc > 1e-9) {
        const q = Math.min(rc, rest);
        loose[c] += q;
        rest -= q;
        c++;
        if (a >= 0) a--;
      } else {
        a--;
        c++;
      }
    }
    // No room anywhere: it stays where it was.
    if (rest > 0) loose[i] += rest;
    i = j;
  }
  return moved;
}

/**
 * Loose snow slides for `dt` seconds: RELAX_HZ passes a second whatever the frame rate (at most
 * RELAX_MAX_PASSES a frame). Returns whether it is still sliding; nothing runs once it has settled.
 */
export function relax(g: Ground, dt: number): boolean {
  if (!g.unsettled || !(dt > 0)) return false;
  g.relaxClock += dt * RELAX_HZ;
  let passes = Math.floor(g.relaxClock);
  g.relaxClock -= passes;
  if (passes > RELAX_MAX_PASSES) passes = RELAX_MAX_PASSES;
  let moved = Number.POSITIVE_INFINITY;
  for (let p = 0; p < passes; p++) {
    moved = relaxPass(g, g.relaxBack);
    g.relaxBack = !g.relaxBack;
  }
  if (moved < 4e-3) g.unsettled = false;
  return g.unsettled;
}

/** Loose snow packs into the profile at once, where there is room (the drawn height stays). */
export function packNow(g: Ground): void {
  const { phi, front, loose } = g;
  for (let i = 0; i < phi.length; i++) {
    const l = loose[i];
    if (!(l > 0) || !(front[i] > 0)) continue;
    const q = Math.min(l, (1 - phi[i]) * front[i]);
    if (q > 0) {
      loose[i] = l - q;
      phi[i] = Math.min(1, phi[i] + q / front[i]);
    }
  }
}

/** Everything slides to rest at once (reduced motion, a paused window, the tests). */
export function relaxNow(g: Ground): void {
  for (let p = 0; p < 20_000; p++) {
    const moved = relaxPass(g, (p & 1) === 1);
    if (moved < 1e-5) break;
  }
  g.unsettled = false;
  g.relaxClock = 0;
}

/** Height of the front snow at column i, in px. */
export function heightOf(g: Ground, i: number): number {
  return g.front[i] * g.phi[i] + g.b[i] + g.loose[i];
}

/** Height of the front snow at x (CSS px), between columns. */
export function heightAt(g: Ground, x: number): number {
  const at = x / COL;
  const last = g.phi.length - 1;
  if (last < 0) return 0;
  if (at <= 0) return heightOf(g, 0);
  if (at >= last) return heightOf(g, last);
  const a = Math.floor(at);
  const f = at - a;
  return heightOf(g, a) * (1 - f) + heightOf(g, a + 1) * f;
}

/**
 * Lifts snow off the floor: φ ×= keep and L ×= keep in the columns within `radius` of x
 * (everywhere when radius is Infinity), φ never below `least` (a shake leaves the mounds
 * standing; snow already lower stays as it is). Returns the snow lifted (px²) and leaves it per
 * column in `lifted`.
 */
export function lift(g: Ground, keep: number, x = 0, radius = Infinity, least = 0): number {
  const { phi, front, lifted, loose } = g;
  let total = 0;
  for (let i = 0; i < phi.length; i++) {
    if (radius !== Infinity && Math.abs(i * COL - x) > radius) {
      lifted[i] = 0;
      continue;
    }
    // Loose snow goes as easily as the packed snow, and first.
    const l = loose[i];
    let mass = 0;
    if (l > 0) {
      const q = l * (1 - keep);
      loose[i] = l - q;
      mass += q * COL;
    }
    const before = phi[i];
    if (before > least) {
      phi[i] = Math.max(least, before * keep);
      mass += front[i] * (before - phi[i]) * COL;
    }
    lifted[i] = mass;
    total += mass;
  }
  return total;
}

/** The floor's snow, Σ (capAtual·φ + L)·COL (px²): what a lift takes and a landing gives back. */
export function groundMass(g: Ground): number {
  let m = 0;
  for (let i = 0; i < g.phi.length; i++) m += g.front[i] * g.phi[i] + g.loose[i];
  return m * COL;
}

/** Spread of the snow a lifted flake brings back when it lands (px). */
export const RESTORE_SIGMA = 6;

/**
 * Snow lifted by a shake coming back: `mass` px² around x (σ = RESTORE_SIGMA). φ never passes 1;
 * what a full column cannot take goes to the columns with room, in proportion to it, so nothing is
 * lost unless the whole floor is full.
 */
export function restore(g: Ground, x: number, mass: number): void {
  if (!(mass > 0)) return;
  const { phi, front } = g;
  const n = phi.length;
  const reach = Math.ceil((3 * RESTORE_SIGMA) / COL);
  const center = Math.round(x / COL);
  let weight = 0;
  for (let k = -reach; k <= reach; k++) {
    const i = center + k;
    if (i >= 0 && i < n) weight += Math.exp((-k * k * COL * COL) / (2 * RESTORE_SIGMA * RESTORE_SIGMA));
  }
  let left = mass;
  if (weight > 0) {
    for (let k = -reach; k <= reach; k++) {
      const i = center + k;
      if (i < 0 || i >= n || !(front[i] > 0)) continue;
      const want = (mass * Math.exp((-k * k * COL * COL) / (2 * RESTORE_SIGMA * RESTORE_SIGMA))) / weight;
      const room = (1 - phi[i]) * front[i] * COL;
      const put = Math.min(want, Math.max(0, room));
      phi[i] = Math.min(1, phi[i] + put / (front[i] * COL));
      left -= put;
    }
  }
  if (left <= 1e-9) return;
  // The spill: every column with room takes a share of what is left, in proportion to its room.
  let room = 0;
  for (let i = 0; i < n; i++) room += Math.max(0, 1 - phi[i]) * front[i] * COL;
  if (!(room > 0)) return;
  const share = Math.min(1, left / room);
  for (let i = 0; i < n; i++) if (phi[i] < 1 && front[i] > 0) phi[i] = Math.min(1, phi[i] + Math.max(0, 1 - phi[i]) * share);
}

/** A column picked with weight on the snow just lifted (u in [0, 1)); its x in CSS px. */
export function liftedAt(g: Ground, total: number, u: number): number {
  let want = u * total;
  const { lifted } = g;
  for (let i = 0; i < lifted.length; i++) {
    want -= lifted[i];
    if (want <= 0) return i * COL;
  }
  return (lifted.length - 1) * COL;
}

/** Everything at a fill and still (reduced motion: full): no marks, profile at its target. */
export function fillGround(g: Ground, fill = 1): void {
  g.phi.fill(Math.min(1, Math.max(0, fill)));
  g.b.fill(0);
  g.front.set(g.target.front);
  g.back.set(g.target.back);
}

/** The current profile jumps to its target: when nothing animates (paused, reduced motion). */
export function reshapeNow(g: Ground): void {
  g.front.set(g.target.front);
  g.back.set(g.target.back);
}
