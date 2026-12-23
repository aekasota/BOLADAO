import { describe, expect, it } from "vitest";
import {
  CEIL_EXTRA,
  COL,
  MAX_MOUND,
  REPOSE,
  START_FILL,
  capProfile,
  anchoredX,
  follow,
  deposit,
  fillGround,
  groundMass,
  heightAt,
  heightFactor,
  heightOf,
  lift,
  liftedAt,
  makeGround,
  pileAt,
  relax,
  relaxNow,
  resample,
  reshapeNow,
  restore,
  retarget,
  settle,
} from "./drift";

const maxIn = (a: Float32Array, from: number, to: number) => {
  let m = 0;
  for (let i = Math.max(0, Math.ceil(from / COL)); i <= Math.min(a.length - 1, Math.floor(to / COL)); i++) m = Math.max(m, a[i]);
  return m;
};
const slope = (a: Float32Array) => {
  let s = 0;
  for (let i = 1; i < a.length; i++) s = Math.max(s, Math.abs(a[i] - a[i - 1]) / COL);
  return s;
};
const sum = (a: Float32Array) => a.reduce((s, v) => s + v, 0);

/** The Queue's column (max 940 px, centered) in a window `w` wide. */
const queue = (w: number): [number, number] => [(w - 940) / 2, (w + 940) / 2];

describe("floor profile", () => {
  it("matches the heights of the table: about 23 to 27 px on an empty Baixar, by window size", () => {
    const cases: Array<[number, number, number]> = [
      [920, 620, 23.4],
      [1120, 740, 24.6],
      [1600, 900, 26.3],
      [1920, 1080, 27.4],
    ];
    for (const [w, h, expected] of cases) {
      const { front } = capProfile(w, h, null, null);
      expect(maxIn(front, 0, w / 2)).toBeCloseTo(expected, 0);
      expect(maxIn(front, w / 2, w)).toBeCloseTo(expected, 0);
      // A mini mountain: never past about 27 px.
      expect(maxIn(front, 0, w)).toBeLessThanOrEqual(28);
    }
  });

  it("leaves only dust under the Queue's column when it takes the whole width, and small mounds beside it", () => {
    // At 920 px the column fills the window (with its 20 px margins): only dust.
    const narrow = capProfile(920, 620, 20, 900);
    expect(maxIn(narrow.front, 0, 920)).toBeLessThan(4.5);
    const [l, r] = queue(1120);
    const mid = capProfile(1120, 740, l, r);
    expect(maxIn(mid.front, 0, 120)).toBeCloseTo(16.8, 0);
    const [lw, rw] = queue(1600);
    expect(maxIn(capProfile(1600, 900, lw, rw).front, 0, 400)).toBeCloseTo(26.3, 0);
  });

  it("keeps dust over the whole free band, with no step at its edges", () => {
    const [l, r] = queue(1120);
    const { front, back } = capProfile(1120, 740, l, r);
    const k = heightFactor(740);
    for (let x = l - 12; x <= r + 12; x += COL) {
      expect(front[Math.round(x / COL)]).toBeLessThanOrEqual(3 * k + 0.6 + 0.5 + 0.6);
      expect(back[Math.round(x / COL)]).toBeLessThanOrEqual(3 * k + 1 + 0.01);
    }
    // No step: neighbouring columns never differ by more than a gentle slope.
    expect(slope(front)).toBeLessThan(0.7);
  });

  it("keeps the corner mounds gentle: slope ≤ 0.35 plus the dust's ripple", () => {
    for (const [w, h] of [
      [920, 620],
      [1120, 740],
      [1920, 1080],
    ]) {
      const { front, back } = capProfile(w, h, null, null);
      // The ripple alone slopes up to 0.18 between 2 px columns.
      expect(slope(front)).toBeLessThanOrEqual(0.35 + 0.05);
      expect(slope(back)).toBeLessThanOrEqual(0.35 + 0.05);
    }
  });

  it("puts the back crest further from the wall, lower and wider, for depth", () => {
    const { front, back } = capProfile(1120, 740, null, null);
    let peakF = 0;
    let peakB = 0;
    for (let i = 0; i < 280 / COL; i++) {
      if (front[i] > front[peakF]) peakF = i;
      if (back[i] > back[peakB]) peakB = i;
    }
    expect(peakB).toBeGreaterThan(peakF);
    expect(back[peakB]).toBeLessThan(front[peakF]);
  });

  it("makes no mound in a corner narrower than 30 px", () => {
    const { front } = capProfile(1120, 740, 40, 1080);
    expect(maxIn(front, 0, 40)).toBeLessThan(4.5);
  });
});

describe("filling, landing and settling", () => {
  it("starts at 30% and fills to about 88% in 3 minutes and 98% in 6 while it snows", () => {
    const g = makeGround(1120, 740, null, null);
    expect(g.phi[100]).toBeCloseTo(START_FILL);
    for (let s = 0; s < 180 * 30; s++) settle(g, 1 / 30, true);
    expect(g.phi[100]).toBeGreaterThan(0.84);
    expect(g.phi[100]).toBeLessThan(0.92);
    for (let s = 0; s < 180 * 30; s++) settle(g, 1 / 30, true);
    expect(g.phi[100]).toBeGreaterThan(0.97);
  });

  it("does not grow while paused and never melts", () => {
    const g = makeGround(1120, 740, null, null);
    const before = Float32Array.from(g.phi);
    for (let s = 0; s < 600; s++) settle(g, 1 / 30, false);
    expect(Array.from(g.phi)).toEqual(Array.from(before));
    settle(g, 0, true);
    expect(Array.from(g.phi)).toEqual(Array.from(before));
  });

  it("leaves a soft mark where a flake lands, which settles into the mound", () => {
    const g = makeGround(1120, 740, null, null);
    const i = Math.round(100 / COL);
    const phiBefore = g.phi[i];
    deposit(g, 100, 2);
    expect(g.b[i]).toBeCloseTo(0.4 + 0.25 * 2, 1);
    expect(g.b[i + 10]).toBeLessThan(g.b[i]);
    const marks = sum(g.b);
    for (let s = 0; s < 20 * 30; s++) settle(g, 1 / 30, false);
    expect(sum(g.b)).toBeLessThan(marks * 0.001);
    expect(g.phi[i]).toBeGreaterThan(phiBefore);
  });

  it("never fills past 1, however much snow lands", () => {
    const g = makeGround(1120, 740, null, null);
    for (let k = 0; k < 5000; k++) {
      deposit(g, (k * 37) % 1120, 2.8);
      settle(g, 1 / 30, true);
    }
    expect(Math.max(...g.phi)).toBeLessThanOrEqual(1);
  });

  it("eases to a new profile when the free band changes, instead of jumping", () => {
    const g = makeGround(1120, 740, null, null);
    fillGround(g);
    const tall = heightOf(g, 50);
    retarget(g, 740, 90, 1030);
    settle(g, 1 / 30, false);
    expect(heightOf(g, 50)).toBeLessThan(tall);
    expect(heightOf(g, 50)).toBeGreaterThan(tall * 0.8);
    for (let s = 0; s < 90; s++) settle(g, 1 / 30, false);
    expect(heightOf(g, 50)).toBeCloseTo(g.target.front[50] * g.phi[50], 1);
  });

  it("follows the relative position on resize: φnew(x) = φold(x·Lold/Lnew)", () => {
    const g = makeGround(1000, 740, null, null);
    for (let i = 0; i < g.phi.length; i++) g.phi[i] = i / (g.phi.length - 1);
    const wide = resample(g, 2000, 900, null, null);
    expect(wide.width).toBe(2000);
    expect(wide.phi[Math.round(1000 / COL)]).toBeCloseTo(g.phi[Math.round(500 / COL)], 2);
    expect(wide.phi[0]).toBeCloseTo(0, 5);
    const narrow = resample(g, 500, 620, null, null);
    expect(narrow.phi[Math.round(250 / COL)]).toBeCloseTo(g.phi[Math.round(500 / COL)], 2);
  });

  it("lifts snow in a shake and tells where it came from", () => {
    const g = makeGround(1120, 740, null, null);
    fillGround(g);
    const before = heightAt(g, 100);
    const mass = lift(g, 0.92);
    expect(mass).toBeGreaterThan(0);
    expect(heightAt(g, 100)).toBeCloseTo(before * 0.92, 1);
    // Picks come from where the snow was: the corners, not the dusty middle.
    let corners = 0;
    for (let k = 0; k < 200; k++) {
      const x = liftedAt(g, mass, (k + 0.5) / 200);
      if (x < 300 || x > 820) corners++;
    }
    expect(corners).toBeGreaterThan(150);
    // A local lift only touches its radius.
    const far = heightAt(g, 1000);
    lift(g, 0.8, 100, 80);
    expect(heightAt(g, 1000)).toBe(far);
  });

  it("measures the mound's snow as Σ cap·φ·2 px, and a lift takes exactly what it reports", () => {
    const g = makeGround(1120, 740, null, null, 0.8);
    let expected = 0;
    for (let i = 0; i < g.phi.length; i++) expected += g.front[i] * g.phi[i] * COL;
    expect(groundMass(g)).toBeCloseTo(expected, 3);
    const before = groundMass(g);
    const mass = lift(g, 0.7, 100, 80);
    expect(groundMass(g)).toBeCloseTo(before - mass, 1);
  });

  it("puts landed snow back where it lands, all of it, spilling over a full column instead of losing it", () => {
    const g = makeGround(1120, 740, null, null, 0.5);
    const before = groundMass(g);
    restore(g, 100, 14);
    expect(groundMass(g)).toBeCloseTo(before + 14, 2);
    const i = Math.round(100 / COL);
    expect(g.phi[i]).toBeGreaterThan(0.5);
    expect(g.phi[i + 40]).toBeCloseTo(0.5, 6);
    // Where the snow is already full, the rest spills to the columns with room: nothing is lost.
    const full = makeGround(1120, 740, null, null, 1);
    full.phi[300] = 0.5;
    const room = groundMass(makeGround(1120, 740, null, null, 1)) - groundMass(full);
    restore(full, 100, room / 2);
    expect(Math.max(...full.phi)).toBeLessThanOrEqual(1);
    expect(groundMass(full)).toBeCloseTo(groundMass(makeGround(1120, 740, null, null, 1)) - room / 2, 1);
  });

  it("shows the mound full and still with reduced motion", () => {
    const g = makeGround(1120, 740, null, null);
    deposit(g, 300, 2);
    fillGround(g);
    expect(g.phi.every((v) => v === 1)).toBe(true);
    expect(g.b.every((v) => v === 0)).toBe(true);
  });

  it("never lifts the corner mounds below 35% in a shake, however long it lasts", () => {
    const g = makeGround(1120, 740, null, null);
    fillGround(g);
    for (let f = 0; f < 600; f++) lift(g, 1 - 0.05, 0, Infinity, 0.35);
    expect(Math.min(...g.phi)).toBeCloseTo(0.35, 5);
    // Snow already below the floor stays where it is (a shake never adds snow).
    const low = makeGround(1120, 740, null, null, 0.2);
    expect(lift(low, 0.95, 0, Infinity, 0.35)).toBe(0);
    expect(low.phi[10]).toBeCloseTo(0.2, 6);
  });

  it("takes the new profile at once when nothing animates (paused or reduced motion)", () => {
    const g = makeGround(1120, 740, null, null);
    fillGround(g);
    // From the empty Baixar (mounds in the corners) to the Queue's column (dust over 86–1026).
    retarget(g, 740, 98, 1014);
    reshapeNow(g);
    for (let x = 86; x <= 1026; x += COL) expect(heightAt(g, x)).toBeLessThan(4.5);
    expect(Array.from(g.front)).toEqual(Array.from(g.target.front));
    expect(Array.from(g.back)).toEqual(Array.from(g.target.back));
  });
});


/** Largest height difference between neighbouring columns where loose snow lies (px per px). */
const looseSlope = (g: ReturnType<typeof makeGround>) => {
  let m = 0;
  for (let i = 1; i < g.phi.length; i++) {
    if (g.loose[i] <= 0.01 && g.loose[i - 1] <= 0.01) continue;
    const a = g.front[i - 1] * g.phi[i - 1] + g.loose[i - 1];
    const b = g.front[i] * g.phi[i] + g.loose[i];
    m = Math.max(m, Math.abs(a - b) / COL);
  }
  return m;
};

describe("dunes on a wide floor", () => {
  it("rolls the free floor between the corner mounds into dunes at full screen, and keeps the default window as it was", () => {
    const wide = capProfile(1920, 1040, null, null);
    let lo = Infinity;
    let hi = 0;
    let peaks = 0;
    for (let i = Math.round(480 / COL); i <= Math.round(1440 / COL); i++) {
      lo = Math.min(lo, wide.front[i]);
      hi = Math.max(hi, wide.front[i]);
      if (wide.front[i] > wide.front[i - 1] && wide.front[i] >= wide.front[i + 1] && wide.front[i] > 6) peaks++;
    }
    expect(hi - lo).toBeGreaterThan(8);
    expect(peaks).toBeGreaterThanOrEqual(2);
    // Lower than the corner mounds, and as gentle.
    expect(hi).toBeLessThan(maxIn(wide.front, 0, 300));
    expect(slope(wide.front)).toBeLessThanOrEqual(0.35 + 0.05);
    // The default window keeps its dusty middle.
    expect(maxIn(capProfile(1120, 740, null, null).front, 330, 790)).toBeLessThan(4.5);
    // Content reaching the floor still gets only dust, dunes or not.
    const [l, r] = [(1920 - 940) / 2, (1920 + 940) / 2];
    expect(maxIn(capProfile(1920, 1040, l, r).front, l, r)).toBeLessThan(4.8);
  });

  it("sets a ceiling for loose snow: the tallest mound outside the free band, dust inside it", () => {
    const k = heightFactor(1040);
    const open = capProfile(1920, 1040, null, null);
    for (let i = 0; i < open.ceil.length; i += 37) expect(open.ceil[i]).toBeCloseTo(MAX_MOUND * k + 3 * k + CEIL_EXTRA, 3);
    const [l, r] = [(1920 - 940) / 2, (1920 + 940) / 2];
    const band = capProfile(1920, 1040, l, r);
    expect(band.ceil[Math.round(960 / COL)]).toBeLessThan(4.8);
    expect(band.ceil[2]).toBeGreaterThan(20);
  });
});

describe("loose snow", () => {
  it("keeps settle's plain loop at rest: no loose snow, no loose work", () => {
    const g = makeGround(1120, 740, null, null, 0.5);
    expect(g.hasLoose).toBe(false);
    // On the corner mound, where the profile has room for it.
    pileAt(g, 100, 40, 4);
    expect(g.hasLoose).toBe(true);
    // Once it has all packed into the profile, the flag drops again.
    for (let s = 0; s < 30 * 120; s++) settle(g, 1 / 30, false);
    expect(g.hasLoose).toBe(false);
  });

  it("counts in the drawn height and in the snow on the floor", () => {
    const g = makeGround(1120, 740, null, null, 0.5);
    const m = groundMass(g);
    const far = heightOf(g, 100);
    pileAt(g, 400, 300, 6);
    expect(groundMass(g)).toBeCloseTo(m + 300, 2);
    // Where it lands it is drawn on top of the packed snow; far away nothing changes.
    expect(heightOf(g, 200)).toBeCloseTo(g.front[200] * g.phi[200] + g.b[200] + g.loose[200], 5);
    expect(g.loose[200]).toBeGreaterThan(5);
    expect(heightOf(g, 100)).toBeCloseTo(far, 5);
    expect(g.unsettled).toBe(true);
  });

  it("packs into the profile over seconds without changing what is drawn, and only up to it", () => {
    const g = makeGround(1120, 740, null, null, 0.4);
    pileAt(g, 600, 400, 8);
    const heights = Array.from({ length: g.phi.length }, (_, i) => heightOf(g, i));
    const m = groundMass(g);
    for (let s = 0; s < 30 * 30; s++) settle(g, 1 / 30, false);
    for (let i = 0; i < g.phi.length; i++) expect(heightOf(g, i)).toBeCloseTo(heights[i], 3);
    expect(groundMass(g)).toBeCloseTo(m, 1);
    expect(Math.max(...g.phi)).toBeLessThanOrEqual(1);
    // Over the dusty middle the profile is full long before the pile is gone: the rest stays loose.
    expect(g.loose[300]).toBeGreaterThan(1);
  });

  it("fills only the valleys while it snows: where loose snow already reaches the profile, nothing grows", () => {
    const g = makeGround(1120, 740, null, null, 0);
    const i = 300;
    g.loose[i] = g.front[i] * 2;
    g.hasLoose = true;
    const h = heightOf(g, i);
    for (let s = 0; s < 60 * 30; s++) settle(g, 1 / 30, true);
    expect(heightOf(g, i)).toBeCloseTo(h, 3);
    // An empty valley next to it fills.
    expect(g.phi[100]).toBeGreaterThan(0.4);
  });

  it("slides down to the angle of repose, keeping every bit of snow, never touching the packed snow", () => {
    const g = makeGround(1920, 1040, null, null, 0.5);
    const phi = Float32Array.from(g.phi);
    pileAt(g, 900, 2400, 5);
    const m = groundMass(g);
    expect(looseSlope(g)).toBeGreaterThan(1);
    relaxNow(g);
    expect(looseSlope(g)).toBeLessThanOrEqual(REPOSE + 0.02);
    // Float32 columns: kept to a hundred-thousandth.
    expect(Math.abs(groundMass(g) - m) / m).toBeLessThan(1e-5);
    expect(Array.from(g.phi)).toEqual(Array.from(phi));
    expect(g.unsettled).toBe(false);
  });

  it("never piles loose snow above the ceiling: over a free band it slides out of it", () => {
    const [l, r] = [(1920 - 940) / 2, (1920 + 940) / 2];
    const g = makeGround(1920, 1040, l, r, 0.5);
    pileAt(g, 960, 1500, 10);
    const m = groundMass(g);
    relaxNow(g);
    for (let i = 0; i < g.phi.length; i++) expect(heightOf(g, i) - g.b[i]).toBeLessThanOrEqual(g.target.ceil[i] + 0.05);
    expect(Math.abs(groundMass(g) - m) / m).toBeLessThan(1e-5);
  });

  it("slides at the same pace at 30, 60 and 144 Hz", () => {
    const run = (hz: number) => {
      const g = makeGround(1120, 740, null, null, 0.3);
      pileAt(g, 500, 900, 4);
      for (let t = 0; t < 0.4 * hz; t++) relax(g, 1 / hz);
      return g.loose;
    };
    const [a, b, c] = [run(30), run(60), run(144)];
    let worst = 0;
    for (let i = 200; i < 300; i++) worst = Math.max(worst, Math.abs(a[i] - c[i]), Math.abs(b[i] - c[i]));
    expect(worst).toBeLessThan(1.5);
  });
});

describe("following another window", () => {
  it("keeps each corner at its wall, stretching or closing up the floor between, and undoes itself exactly", () => {
    const small = makeGround(1120, 740, null, null, 0.9);
    pileAt(small, 160, 300, 20);
    relaxNow(small);
    const m = groundMass(small);
    const big = makeGround(1920, 1040, null, null, 0);
    follow(small, big);
    const back = makeGround(1120, 740, null, null, 0);
    follow(big, back);
    const H = (x: ReturnType<typeof makeGround>, i: number) => x.front[i] * x.phi[i] + x.loose[i];
    // The corners stay put on the wide floor.
    for (let i = 0; i < 150; i++) {
      expect(H(big, i)).toBeCloseTo(H(small, i), 1);
      expect(H(big, big.phi.length - 1 - i)).toBeCloseTo(H(small, small.phi.length - 1 - i), 1);
    }
    // And back, all of it, where it was.
    expect(Math.abs(groundMass(big) - m) / m).toBeLessThan(2e-3);
    expect(Math.abs(groundMass(back) - m) / m).toBeLessThan(2e-3);
    for (let i = 0; i < small.phi.length; i++) expect(H(back, i)).toBeCloseTo(H(small, i), 0);
    expect(back.unsettled).toBe(false);
    for (let i = 0; i < back.phi.length; i++) {
      expect(back.phi[i]).toBeLessThanOrEqual(1);
      expect(H(back, i)).toBeLessThanOrEqual(back.target.ceil[i] + 1e-4);
    }
  });

  it("cuts only what passes the new ceiling: full dunes closed up into a narrow window", () => {
    const g = makeGround(1920, 1040, null, null, 1);
    const next = makeGround(1120, 740, null, null, 0);
    follow(g, next);
    for (let i = 0; i < next.phi.length; i++) expect(next.front[i] * next.phi[i] + next.loose[i]).toBeLessThanOrEqual(next.target.ceil[i] + 1e-4);
    expect(groundMass(next)).toBeLessThan(groundMass(g));
  });

  it("maps the corners and the floor between both ways, each the inverse of the other", () => {
    const up = anchoredX(1120, 1920);
    const down = anchoredX(1920, 1120);
    for (let x = 0; x <= 1120; x += 7) expect(down(up(x))).toBeCloseTo(x, 6);
    expect(up(100)).toBe(100);
    expect(up(1020)).toBe(1820);
    expect(down(1820)).toBeCloseTo(1020, 6);
  });
});

describe("a shake takes loose snow too", () => {
  it("lifts from fresh loose snow as from packed snow", () => {
    const packed = makeGround(1120, 740, null, null, 0.9);
    const fresh = makeGround(1120, 740, null, null, 0.35);
    for (let i = 0; i < fresh.phi.length; i++) {
      fresh.loose[i] = (0.9 - 0.35) * fresh.front[i];
    }
    fresh.hasLoose = true;
    expect(groundMass(fresh)).toBeCloseTo(groundMass(packed), 0);
    const a = lift(packed, 0.8, 100, 80);
    const b = lift(fresh, 0.8, 100, 80);
    expect(b).toBeGreaterThan(0.9 * a);
  });
});
