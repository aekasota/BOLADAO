import { describe, expect, it } from "vitest";
import { COL, REPOSE, groundMass, heightAt, makeGround, pileAt, relax, relaxNow, settle, type Ground } from "./drift";
import { MAX_CLUMPS, MAX_MOTES, anchoredX, crumbleMass, crumbleState, grows, landCrumble, reground, stepCrumble, type Crumble } from "./crumble";

function seeded(seed = 7) {
  let s = seed;
  return () => {
    s = (s * 1103515245 + 12345) % 2147483648;
    return s / 2147483648;
  };
}

const DT = 1 / 60;

/** A window's floor with its corner mounds formed (φ high) and a little loose snow on top. */
function formed(w: number, h: number) {
  const g = makeGround(w, h, null, null, 0.95);
  pileAt(g, w * 0.08, 260, 18);
  relaxNow(g);
  return g;
}

type World = { c: Crumble; g: Ground; floor: number; width: number; height: number };

/** The window changes from (w0, h0) to (w1, h1): what Natal.tsx does in fit(). */
function resize(from: World | null, w0: number, h0: number, w1: number, h1: number, rand: () => number, still = false): World {
  const c = from?.c ?? crumbleState();
  const old = from?.g ?? formed(w0, h0);
  const oldFloor = from?.floor ?? h0 - 32;
  const g = makeGround(w1, h1, null, null, 0);
  const floor = h1 - 32;
  reground(c, old, oldFloor, h0, g, floor, h1, rand, still);
  return { c, g, floor, width: w1, height: h1 };
}

/** Runs the fall and the sliding for `seconds` at `hz`, calling `each` after every frame. */
function run(wd: World, seconds: number, rand: () => number, each?: (t: number) => void, hz = 60) {
  const dt = 1 / hz;
  for (let i = 0; i < Math.round(seconds * hz); i++) {
    stepCrumble(wd.c, wd.g, wd.floor, dt, rand);
    relax(wd.g, dt);
    settle(wd.g, dt, false);
    each?.(i * dt);
  }
}

const total = (wd: World) => groundMass(wd.g) + crumbleMass(wd.c);

describe("a growing window", () => {
  it("keeps the corners at their walls and stretches the floor between them", () => {
    const f = anchoredX(1120, 1920);
    expect(f(0)).toBe(0);
    expect(f(100)).toBe(100);
    expect(f(1120)).toBe(1920);
    expect(f(1020)).toBe(1820);
    expect(f(560)).toBeCloseTo(960, 6);
    for (let x = 0; x < 1120; x += 10) expect(f(x + 10)).toBeGreaterThan(f(x));
  });

  it("knows a grow from a shrink: only a bigger window breaks the snow", () => {
    expect(grows(1120, 740, 1920, 1040)).toBe(true);
    expect(grows(920, 620, 2560, 1400)).toBe(true);
    expect(grows(1920, 1040, 1120, 740)).toBe(false);
    expect(grows(1120, 740, 1140, 750)).toBe(false);
    expect(grows(1120, 740, 1120, 740)).toBe(false);
  });

  it("drops the mounds as clumps and keeps every bit of snow, on the floor, falling or in the air", () => {
    const rand = seeded(3);
    const before = formed(1120, 740);
    const m0 = groundMass(before);
    const wd = resize({ c: crumbleState(), g: before, floor: 708, width: 1120, height: 740 }, 1120, 740, 1920, 1040, rand);
    expect(wd.c.clumps.some((k) => k.alive)).toBe(true);
    expect(Math.abs(total(wd) - m0) / m0).toBeLessThan(1e-6);
    run(wd, 8, rand, () => expect(Math.abs(total(wd) - m0) / m0).toBeLessThan(1e-5));
    expect(crumbleMass(wd.c)).toBe(0);
    expect(Math.abs(groundMass(wd.g) - m0) / m0).toBeLessThan(1e-5);
  });

  it("keeps the snow over several changes in a row, even mid-fall", () => {
    const rand = seeded(9);
    let wd = resize(null, 920, 620, 1400, 900, rand);
    const m0 = groundMass(formed(920, 620));
    expect(Math.abs(total(wd) - m0) / m0).toBeLessThan(1e-6);
    run(wd, 0.3, rand);
    wd = resize(wd, 1400, 900, 1920, 1040, rand);
    expect(Math.abs(total(wd) - m0) / m0).toBeLessThan(1e-5);
    run(wd, 0.5, rand);
    wd = resize(wd, 1920, 1040, 2560, 1400, rand);
    run(wd, 8, rand);
    expect(crumbleMass(wd.c)).toBe(0);
    expect(Math.abs(groundMass(wd.g) - m0) / m0).toBeLessThan(1e-4);
  });

  it("lands every clump in under 2.5 s, the break starting where the mound was tallest", () => {
    for (const [w0, h0, w1, h1] of [
      [1120, 740, 1920, 1040],
      [920, 620, 2560, 1400],
    ]) {
      const rand = seeded(4);
      const wd = resize(null, w0, h0, w1, h1, rand);
      const clumps = wd.c.clumps.filter((k) => k.alive);
      expect(clumps.length).toBeGreaterThan(8);
      expect(clumps.length).toBeLessThanOrEqual(MAX_CLUMPS);
      // The first ones to go come from the tallest snow; the stagger stays under half a second.
      const byDelay = [...clumps].sort((a, b) => a.delay - b.delay);
      const tallest = Math.max(...clumps.map((k) => k.mass));
      expect(byDelay[0].mass).toBeGreaterThan(0.6 * tallest);
      expect(Math.max(...clumps.map((k) => k.delay))).toBeLessThan(0.5);
      let last = 0;
      run(wd, 3, rand, (t) => {
        if (wd.c.clumps.some((k) => k.alive)) last = t;
      });
      expect(last).toBeLessThan(2.5);
      expect(last).toBeGreaterThan(0.25);
    }
  });

  it("falls like heavy snow: with gravity, much faster than flakes, turning a little", () => {
    const rand = seeded(5);
    const wd = resize(null, 1120, 740, 1920, 1040, rand);
    const k = wd.c.clumps.find((c) => c.alive)!;
    let fastest = 0;
    let lastV = 0;
    let accelerating = 0;
    let turned = 0;
    const a0 = k.angle;
    run(wd, 1, rand, () => {
      if (!k.alive || k.delay > 0) return;
      if (k.vy > lastV) accelerating++;
      lastV = k.vy;
      fastest = Math.max(fastest, k.vy);
      turned = Math.abs(k.angle - a0);
    });
    expect(fastest).toBeGreaterThan(300);
    expect(accelerating).toBeGreaterThan(5);
    expect(turned).toBeGreaterThan(0.05);
    expect(turned).toBeLessThan(1.6);
  });

  it("bursts each clump into 6 to 12 motes on landing, which rise a little and settle slowly", () => {
    const rand = seeded(6);
    const wd = resize(null, 1120, 740, 1920, 1040, rand);
    let most = 0;
    let highest = 0;
    let lastMote = 0;
    run(wd, 10, rand, (t) => {
      let alive = 0;
      for (const m of wd.c.motes) {
        if (!m.alive) continue;
        alive++;
        highest = Math.max(highest, wd.floor - heightAt(wd.g, m.x) - m.y);
      }
      most = Math.max(most, alive);
      if (alive > 0) lastMote = t;
    });
    const landed = wd.c.landed;
    expect(landed).toBeGreaterThan(8);
    // 6 to 12 per clump (unless the pool is full).
    expect(wd.c.motesBorn).toBeGreaterThanOrEqual(6 * landed * 0.9);
    expect(wd.c.motesBorn).toBeLessThanOrEqual(12 * landed);
    expect(most).toBeLessThanOrEqual(MAX_MOTES);
    expect(highest).toBeGreaterThan(4);
    expect(highest).toBeLessThan(45);
    expect(lastMote).toBeGreaterThan(2);
    expect(lastMote).toBeLessThan(9);
  });

  it("never lets a clump or a mote through the floor", () => {
    const rand = seeded(7);
    const wd = resize(null, 920, 620, 2560, 1400, rand);
    let worst = Number.NEGATIVE_INFINITY;
    run(wd, 6, rand, () => {
      for (const k of wd.c.clumps) if (k.alive) worst = Math.max(worst, k.y - wd.floor);
      for (const m of wd.c.motes) if (m.alive) worst = Math.max(worst, m.y - wd.floor);
    });
    expect(worst).toBeLessThan(0);
  }, 20_000);

  it("leaves mounds where the old ones were, at their walls and their size, never a flat line", () => {
    const rand = seeded(8);
    const wd = resize(null, 1120, 740, 1920, 1040, rand);
    run(wd, 4, rand);
    let lo = Infinity;
    let hi = 0;
    for (let i = 0; i < wd.g.phi.length; i++) {
      const h = heightAt(wd.g, i * COL);
      lo = Math.min(lo, h);
      hi = Math.max(hi, h);
    }
    expect(hi - lo).toBeGreaterThan(10);
    // The old left mound (around 100 px from its wall) lands around there, about as tall.
    let peak = 0;
    for (let x = 0; x < 600; x += COL) if (heightAt(wd.g, x) > heightAt(wd.g, peak)) peak = x;
    expect(peak).toBeGreaterThan(40);
    expect(peak).toBeLessThan(260);
    const before = formed(1120, 740);
    let oldPeak = 0;
    for (let x = 0; x < 600; x += COL) oldPeak = Math.max(oldPeak, heightAt(before, x));
    expect(heightAt(wd.g, peak)).toBeGreaterThan(0.6 * oldPeak);
    // The loose snow stands at its angle of repose.
    let steep = 0;
    for (let i = 1; i < wd.g.phi.length; i++) {
      if (wd.g.loose[i] < 0.05 && wd.g.loose[i - 1] < 0.05) continue;
      const a = wd.g.front[i - 1] * wd.g.phi[i - 1] + wd.g.loose[i - 1];
      const b = wd.g.front[i] * wd.g.phi[i] + wd.g.loose[i];
      steep = Math.max(steep, Math.abs(a - b) / COL);
    }
    expect(steep).toBeLessThanOrEqual(REPOSE + 0.05);
  });

  it("shows the final, settled shape at once with reduced motion: one call, nothing falling", () => {
    const rand = seeded(2);
    const before = formed(1120, 740);
    const m0 = groundMass(before);
    const wd = resize({ c: crumbleState(), g: before, floor: 708, width: 1120, height: 740 }, 1120, 740, 1920, 1040, rand, true);
    expect(wd.c.active).toBe(false);
    expect(wd.c.clumps.every((k) => !k.alive)).toBe(true);
    expect(wd.c.motes.every((m) => !m.alive)).toBe(true);
    expect(wd.g.unsettled).toBe(false);
    expect(Math.abs(groundMass(wd.g) - m0) / m0).toBeLessThan(1e-5);
    // Nothing left to slide: one more step moves nothing.
    const copy = Float64Array.from(wd.g.loose);
    relax(wd.g, 1 / 30);
    expect(Array.from(wd.g.loose)).toEqual(Array.from(copy));
  });
});

describe("a shrinking window", () => {
  it("carries its snow along: no clumps, no motes, the corner mounds as they were, the middle closing up, nothing sliding", () => {
    const rand = seeded(3);
    // A full-screen floor as a maximize leaves it.
    let wd = resize(null, 1120, 740, 1920, 1040, rand);
    run(wd, 4, rand);
    const big = wd.g;
    const m0 = groundMass(big);
    wd = resize(wd, 1920, 1040, 1120, 740, rand);
    expect(wd.c.active).toBe(false);
    expect(wd.c.clumps.every((k) => !k.alive)).toBe(true);
    expect(wd.c.motes.every((m) => !m.alive)).toBe(true);
    const H = (g: Ground, x: number) => heightAt(g, x) - g.b[Math.round(x / COL)];
    // Each corner keeps its distance from its wall.
    for (let x = 0; x <= 300; x += 10) {
      expect(H(wd.g, x)).toBeCloseTo(Math.min(H(big, x), wd.g.target.ceil[Math.round(x / COL)]), 0);
      expect(H(wd.g, 1118 - x)).toBeCloseTo(Math.min(H(big, 1918 - x), wd.g.target.ceil[Math.round((1118 - x) / COL)]), 0);
    }
    // The corners keep all their snow (but for what the lower ceiling cuts); the floor between
    // keeps only what its profile holds: the rest goes with the window.
    const mass = (g: Ground, from: number, to: number) => {
      let m = 0;
      for (let x = from; x < to; x += COL) m += (heightAt(g, x) - g.b[Math.round(x / COL)]) * COL;
      return m;
    };
    const cornersBig = mass(big, 0, 352) + mass(big, 1920 - 352, 1920);
    const cornersNew = mass(wd.g, 0, 352) + mass(wd.g, 1120 - 352, 1120);
    expect(Math.abs(cornersNew - cornersBig) / cornersBig).toBeLessThan(3e-3);
    for (let x = 352 + COL; x < 1120 - 352; x += COL) {
      const i = Math.round(x / COL);
      expect(heightAt(wd.g, x) - wd.g.b[i]).toBeLessThanOrEqual(wd.g.front[i] + 1e-6);
    }
    expect(groundMass(wd.g)).toBeLessThanOrEqual(m0 + 1e-6);
    // Nothing moves afterwards (no snowfall here): the drawn heights stay.
    const before = Array.from({ length: wd.g.phi.length }, (_, i) => heightAt(wd.g, i * COL));
    run(wd, 2, rand);
    for (let i = 0; i < wd.g.phi.length; i++) expect(heightAt(wd.g, i * COL)).toBeCloseTo(before[i], 3);
  });

  it("gives back the mounds as they were after maximizing and restoring, again and again, falling or not", () => {
    const peaks = (g: Ground) => {
      let l = 0;
      let r = 0;
      for (let x = 0; x < 400; x += COL) {
        l = Math.max(l, heightAt(g, x));
        r = Math.max(r, heightAt(g, g.width - x));
      }
      return [l, r];
    };
    for (const midFall of [false, true]) {
      const rand = seeded(9);
      let wd: World = { c: crumbleState(), g: makeGround(1120, 740, null, null, 0.9), floor: 708, width: 1120, height: 740 };
      const m0 = groundMass(wd.g);
      const [l0, r0] = peaks(wd.g);
      for (let cycle = 0; cycle < 5; cycle++) {
        wd = resize(wd, 1120, 740, 1920, 1040, rand);
        run(wd, midFall ? 0.35 : 3, rand);
        wd = resize(wd, 1920, 1040, 1120, 740, rand);
        run(wd, 1, rand);
        const [l, r] = peaks(wd.g);
        // All the snow, but for what the lower ceiling cuts at each restore (a fraction of a percent).
        expect(Math.abs(groundMass(wd.g) - m0) / m0).toBeLessThan(3e-3);
        // The same mounds: a crumble is physical, never exact, but nothing wears them away.
        expect(l / l0).toBeGreaterThan(0.92);
        expect(r / r0).toBeGreaterThan(0.92);
        expect(l / l0).toBeLessThan(1.08);
        expect(r / r0).toBeLessThan(1.08);
      }
    }
  });
});

describe("after a long while at full screen", () => {
  it("leaves no bank of snow across the middle when restored, however long it snowed", () => {
    for (const minutes of [1, 5]) {
      const rand = seeded(11);
      let wd = resize(null, 1120, 740, 1920, 1040, rand);
      const dt = 1 / 30;
      // It snows at full screen: the dunes between the corners fill up.
      for (let i = 0; i < minutes * 60 * 30; i++) {
        stepCrumble(wd.c, wd.g, wd.floor, dt, rand);
        relax(wd.g, dt);
        settle(wd.g, dt, true);
      }
      wd = resize(wd, 1920, 1040, 1120, 740, rand);
      const middle = (g: Ground) => {
        let h = 0;
        let cap = 0;
        let n = 0;
        let worst = 0;
        for (let x = 352 + COL; x < 1120 - 352; x += COL) {
          const i = Math.round(x / COL);
          const v = heightAt(g, x) - g.b[i];
          h += v;
          cap += g.front[i];
          n++;
          worst = Math.max(worst, v - g.front[i]);
        }
        return { mean: h / n, cap: cap / n, worst };
      };
      const now = middle(wd.g);
      expect(now.mean).toBeLessThanOrEqual(now.cap + 0.05);
      expect(now.worst).toBeLessThanOrEqual(1e-6);
      // And still none ten minutes later, snowing.
      for (let i = 0; i < 10 * 60 * 30; i++) settle(wd.g, dt, true);
      const later = middle(wd.g);
      expect(later.mean).toBeLessThanOrEqual(later.cap + 0.05);
    }
  }, 20_000);
});

describe("in flight", () => {
  it("lands what is still falling, where it is, before the window changes again", () => {
    const rand = seeded(4);
    const wd = resize(null, 1120, 740, 1920, 1040, rand);
    run(wd, 0.45, rand);
    const falling = crumbleMass(wd.c);
    expect(falling).toBeGreaterThan(0);
    const fast = wd.c.clumps.filter((k) => k.alive && k.vy > 150).length;
    expect(fast).toBeGreaterThan(0);
    const on = groundMass(wd.g);
    const next = makeGround(2560, 1400, null, null, 0);
    reground(wd.c, wd.g, wd.floor, 1040, next, 1368, 1400, rand, false);
    // It all landed on the floor it was falling to, at once.
    expect(groundMass(wd.g)).toBeCloseTo(on + falling, 1);
    // What falls now is new: let go of the old floor, nothing already fast.
    for (const k of wd.c.clumps) if (k.alive) expect(k.vy).toBeLessThanOrEqual(80);
  });

  it("falls the same at 15 and at 240 Hz: exact over any frame", () => {
    const positions = (hz: number) => {
      const rand = seeded(6);
      const wd = resize(null, 1120, 740, 1920, 1040, rand);
      // Everything from here on uses its own random numbers: only the frame rate differs.
      const r2 = seeded(1);
      for (let i = 0; i < Math.round(0.4 * hz); i++) stepCrumble(wd.c, wd.g, wd.floor, 1 / hz, r2);
      return wd.c.clumps.filter((k) => k.alive).map((k) => [k.y, k.vy, k.angle]);
    };
    const a = positions(15);
    const b = positions(240);
    expect(a.length).toBe(b.length);
    for (let i = 0; i < a.length; i++) {
      expect(a[i][0]).toBeCloseTo(b[i][0], 3);
      expect(a[i][1]).toBeCloseTo(b[i][1], 3);
      expect(a[i][2]).toBeCloseTo(b[i][2], 6);
    }
  });
});

describe("at rest", () => {
  it("costs nothing: with nothing falling, a step touches nothing", () => {
    const c = crumbleState();
    const g = formed(1120, 740);
    const copy = Float64Array.from(g.loose);
    const phi = Float32Array.from(g.phi);
    expect(stepCrumble(c, g, 708, DT, seeded())).toBe(false);
    expect(Array.from(g.loose)).toEqual(Array.from(copy));
    expect(Array.from(g.phi)).toEqual(Array.from(phi));
    expect(c.active).toBe(false);
  });

  it("lands everything at once when the loop stops (pause, reduced motion), keeping the snow", () => {
    const rand = seeded(5);
    const wd = resize(null, 1120, 740, 1920, 1040, rand);
    run(wd, 0.6, rand);
    const m = total(wd);
    landCrumble(wd.c, wd.g);
    expect(wd.c.active).toBe(false);
    expect(crumbleMass(wd.c)).toBe(0);
    expect(Math.abs(groundMass(wd.g) - m) / m).toBeLessThan(1e-6);
  });
});
