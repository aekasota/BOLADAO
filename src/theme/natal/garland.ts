// The string of lights along the top of the window and the bulb in the logo's hole.
// Pure geometry and timing; Natal.tsx draws it.

/** Height where the wire is tied, just under the header's 4 px rim (which hides the knots). */
export const ANCHOR_Y = 4.5;
/** Sag of each span, in turn. */
export const SAGS = [14, 17, 15, 18, 13.5] as const;
/** Bulbs per span and where they hang along it. */
export const BULB_AT = [0.22, 0.5, 0.78] as const;
/** Glass: center below the wire, and its radii; socket size and offset. */
export const GLASS_DROP = 4.4;
export const GLASS_RX = 2.0;
export const GLASS_RY = 2.9;
export const SOCKET_W = 2.2;
export const SOCKET_H = 1.8;
export const SOCKET_DROP = 0.3;
/** The bulb in the hole is a little bigger. */
export const HOLE_RX = 2.4;
export const HOLE_RY = 3.4;
/** Glow radius of a bulb and of the hole's bulb. */
export const GLOW_R = 9.5;
export const HOLE_GLOW_R = 10;
/** Brightness while paused or with reduced motion. */
export const STILL_GLOW = 0.86;

export type Bulb = {
  /** Point on the wire it hangs from. */
  x: number;
  wireY: number;
  /** Center of the glass. */
  gx: number;
  gy: number;
  /** Order from the left; the hole's bulb is 0. */
  index: number;
};

export type Garland = {
  /** Height where every span starts and ends. */
  y: number;
  /** Wire spans: for each span x0, x1, the control point's y. */
  spans: Array<{ x0: number; x1: number; cy: number }>;
  bulbs: Bulb[];
};

/** Spans for a width: max(5, round(L/150)). */
export function spanCount(width: number): number {
  return Math.max(5, Math.round(Math.max(0, width) / 150));
}

/**
 * The garland for a window `width` wide: equal spans, each a quadratic curve whose lowest
 * point is its sag below the anchor, three bulbs per span hanging straight down. Bulb indices
 * start at 1 from the left; the hole's bulb is 0. `drop` hangs everything that much lower.
 */
export function garland(width: number, drop = 0): Garland {
  const y = ANCHOR_Y + drop;
  const n = spanCount(width);
  const spans: Garland["spans"] = [];
  const bulbs: Bulb[] = [];
  for (let k = 0; k < n; k++) {
    const x0 = (k * width) / n;
    const x1 = ((k + 1) * width) / n;
    const sag = SAGS[k % SAGS.length];
    const cy = y + 2 * sag;
    spans.push({ x0, x1, cy });
    for (const t of BULB_AT) {
      const u = 1 - t;
      const x = u * u * x0 + 2 * u * t * ((x0 + x1) / 2) + t * t * x1;
      const wireY = u * u * y + 2 * u * t * cy + t * t * y;
      bulbs.push({ x, wireY, gx: x, gy: wireY + GLASS_DROP, index: bulbs.length + 1 });
    }
  }
  return { y, spans, bulbs };
}

/** Bottom of the lowest bulb's glass, in CSS px from the top. */
export function lowestBulb(g: Garland): number {
  return g.bulbs.reduce((m, b) => Math.max(m, b.gy + GLASS_RY), 0);
}

/** Breathing: bᵢ(t) = 0,72 + 0,28·(½ + ½·sin(2π·(t/4,8 − 0,09·i))), a slow wave along the wire. */
export function breath(index: number, t: number): number {
  return 0.72 + 0.28 * (0.5 + 0.5 * Math.sin(2 * Math.PI * (t / 4.8 - 0.09 * index)));
}

/**
 * A wave of light started at t0, as the boost of a bulb at x: 0,6·exp(−((t − t0 − 0,9·x/L)/0,18)²).
 * It crosses the whole garland in 0.9 s.
 */
export function waveBoost(t: number, t0: number, x: number, width: number): number {
  const u = (t - t0 - (0.9 * x) / Math.max(width, 1)) / 0.18;
  return 0.6 * Math.exp(-u * u);
}

/** Opening: when a bulb at x lights up (s), 0.5 + 1.1·x/L; the hole's bulb at 0.35 s. */
export const HOLE_LIGHTS_AT = 0.35;
export const LIGHT_MS = 240;
export function lightsUpAt(x: number, width: number): number {
  return 0.5 + (1.1 * x) / Math.max(width, 1);
}

/** How lit a bulb is (0 to 1) at `t` seconds into the opening, if it lights at `at`: ease-out over 240 ms. */
export function lit(t: number, at: number): number {
  const u = Math.min(1, Math.max(0, (t - at) / (LIGHT_MS / 1000)));
  return 1 - (1 - u) * (1 - u) * (1 - u);
}
