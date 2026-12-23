// Small images drawn once per theme or scale and stamped many times per frame: three soft
// flakes, the bulbs' halo and the clumps a growing window drops. Gradients exist only here, never
// in the frame loop.

/** Radii of the three flake sprites, in CSS px (far, middle, near). */
export const FLAKE_RADII = [1.0, 1.6, 2.4] as const;
/** Halo sprite radius, in CSS px. */
export const HALO_R = 10;

/** Canvas size of a flake sprite of radius r: the disc plus its soft edge, in CSS px. */
export const flakeBox = (r: number) => 2 * (0.7 * r + 0.8) + 2;

function canvas(size: number, scale: number): [HTMLCanvasElement, CanvasRenderingContext2D] | null {
  const c = document.createElement("canvas");
  c.width = c.height = Math.max(1, Math.ceil(size * scale));
  const ctx = c.getContext("2d");
  if (!ctx) return null;
  ctx.setTransform(scale, 0, 0, scale, 0, 0);
  return [c, ctx];
}

/** A soft disc: full to 70% of its radius, then an edge that fades over 0,8 px. */
export function flakeSprite(r: number, color: string, scale: number): HTMLCanvasElement | null {
  const size = flakeBox(r);
  const made = canvas(size, scale);
  if (!made) return null;
  const [c, ctx] = made;
  const mid = size / 2;
  const core = 0.7 * r;
  const edge = core + 0.8;
  // A white disc tinted afterwards: a gradient to transparent black would darken the edge.
  const w = ctx.createRadialGradient(mid, mid, 0, mid, mid, edge);
  w.addColorStop(0, "rgba(255,255,255,1)");
  w.addColorStop(core / edge, "rgba(255,255,255,1)");
  w.addColorStop(1, "rgba(255,255,255,0)");
  ctx.fillStyle = w;
  ctx.fillRect(0, 0, size, size);
  ctx.globalCompositeOperation = "source-in";
  ctx.fillStyle = color;
  ctx.fillRect(0, 0, size, size);
  return c;
}

/** The bulbs' halo: warm light fading out to HALO_R, in `color` (which carries its own alpha). */
export function haloSprite(color: string, scale: number): HTMLCanvasElement | null {
  const size = HALO_R * 2;
  const made = canvas(size, scale);
  if (!made) return null;
  const [c, ctx] = made;
  const g = ctx.createRadialGradient(HALO_R, HALO_R, 0, HALO_R, HALO_R, HALO_R);
  g.addColorStop(0, "rgba(255,255,255,1)");
  g.addColorStop(0.22, "rgba(255,255,255,0.62)");
  g.addColorStop(0.55, "rgba(255,255,255,0.2)");
  g.addColorStop(1, "rgba(255,255,255,0)");
  ctx.fillStyle = g;
  ctx.fillRect(0, 0, size, size);
  ctx.globalCompositeOperation = "source-in";
  ctx.fillStyle = color;
  ctx.fillRect(0, 0, size, size);
  return c;
}

/** A bulb's glass: an ellipse in `fill` with a fine `edge`, on a canvas of 2·(rx + 1) × 2·(ry + 1). */
export function glassSprite(rx: number, ry: number, fill: string, edge: string, scale: number): HTMLCanvasElement | null {
  const c = document.createElement("canvas");
  c.width = Math.max(1, Math.ceil((rx + 1) * 2 * scale));
  c.height = Math.max(1, Math.ceil((ry + 1) * 2 * scale));
  const ctx = c.getContext("2d");
  if (!ctx) return null;
  ctx.setTransform(scale, 0, 0, scale, 0, 0);
  ctx.beginPath();
  ctx.ellipse(rx + 1, ry + 1, rx, ry, 0, 0, Math.PI * 2);
  ctx.fillStyle = fill;
  ctx.fill();
  if (edge) {
    ctx.lineWidth = 0.6;
    ctx.strokeStyle = edge;
    ctx.stroke();
  }
  return c;
}

/** Clump sprite radius, in CSS px: drawn scaled to each clump's own radius. */
export const CLUMP_R = 12;
/** Canvas size of a clump sprite, in CSS px. */
export const clumpBox = () => 2 * CLUMP_R + 4;

/** A fixed pseudo-random number in [0, 1) for a shape and a salt. */
const rnd = (shape: number, salt: number) => {
  const v = Math.sin(shape * 91.345 + salt * 47.853) * 24634.6345;
  return v - Math.floor(v);
};

/**
 * A clump of snow: a cohesive group of round lobes (irregular, never a disc), a few grains at its
 * edge, `snow` on top of a `shade` showing at the lower right, and a fine `edge` around it where
 * the theme has one. `shape` picks one of a few fixed shapes.
 */
export function clumpSprite(shape: number, snow: string, shade: string, edge: string, scale: number): HTMLCanvasElement | null {
  const size = clumpBox();
  const made = canvas(size, scale);
  if (!made) return null;
  const [c, ctx] = made;
  const mid = size / 2;
  const lobes: Array<[number, number, number]> = [[0, 0, 0.6 * CLUMP_R]];
  const count = 5 + Math.floor(rnd(shape, 1) * 3);
  for (let i = 0; i < count; i++) {
    const a = (2 * Math.PI * i) / count + (rnd(shape, 10 + i) - 0.5) * 0.9;
    const d = (0.32 + 0.18 * rnd(shape, 20 + i)) * CLUMP_R;
    const r = (0.36 + 0.2 * rnd(shape, 30 + i)) * CLUMP_R;
    lobes.push([Math.cos(a) * d, Math.sin(a) * d * 0.86, r]);
  }
  const grains: Array<[number, number, number]> = [];
  for (let i = 0; i < 3; i++) {
    const a = rnd(shape, 40 + i) * Math.PI * 2;
    const d = (0.78 + 0.12 * rnd(shape, 50 + i)) * CLUMP_R;
    grains.push([Math.cos(a) * d, Math.sin(a) * d * 0.86, 0.09 * CLUMP_R + 0.4]);
  }
  const blob = (dx: number, dy: number, grow: number, color: string) => {
    ctx.fillStyle = color;
    ctx.beginPath();
    for (const [x, y, r] of lobes) {
      ctx.moveTo(mid + x + dx + r + grow, mid + y + dy);
      ctx.arc(mid + x + dx, mid + y + dy, r + grow, 0, Math.PI * 2);
    }
    for (const [x, y, r] of grains) {
      ctx.moveTo(mid + x + dx + r + grow, mid + y + dy);
      ctx.arc(mid + x + dx, mid + y + dy, r + grow, 0, Math.PI * 2);
    }
    ctx.fill();
  };
  if (edge) blob(0.3, 0.4, 0.6, edge);
  blob(0.9, 1.2, 0, shade);
  blob(-0.3, -0.4, 0, snow);
  return c;
}
