import { describe, expect, it } from "vitest";
import { makeGround, fillGround, groundMass, heightAt, settle } from "./drift";
import { followWindow, forgetPosition, windowTrack } from "./track";
import {
  BIRTH_Y,
  LAYERS,
  LIFT_V_MAX,
  MAX_EXTRAS,
  SHAKE_S,
  airMass,
  extraPool,
  flakeCount,
  flakeX,
  flow,
  frameInterval,
  landAll,
  launchExtra,
  layerOf,
  layoutReads,
  makeFlake,
  nextPhase,
  puff,
  resizeFlakes,
  shakeVelocity,
  slosh,
  throwSnow,
  step,
  wind,
  type Flake,
  type Snow,
} from "./snow";

/** Deterministic random numbers for the tests. */
function seeded(seed = 7) {
  let s = seed;
  return () => {
    s = (s * 1103515245 + 12345) % 2147483648;
    return s / 2147483648;
  };
}

const flake = (over: Partial<Flake> = {}): Flake => ({
  x0: 100,
  y: 0,
  r: 1,
  speed: 20,
  layer: 2,
  alpha: 0.8,
  amp: 0,
  period: 8,
  phase: 0,
  vx: 0,
  vy: 0,
  lx: 0,
  ly: 0,
  extra: false,
  mass: 0,
  alive: true,
  ...over,
});

/** A 1120 × 740 window whose floor (the status bar) starts at 708 (or another size, floor 32 px up). */
function snow(flakes: Flake[] = [], width = 1120, height = 740): Snow {
  return {
    width,
    height,
    floor: height - 32,
    flakes,
    extras: extraPool(),
    ground: makeGround(width, height, null, null),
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
}

const DT = 1 / 30;

/**
 * Runs `s` at 30 fps for `seconds`, feeding it the window's velocity `v(t)` (px/s) as Natal.tsx
 * does after a step, settling the floor's snow (no new snow, so only a shake changes it), and
 * calling `each` after every frame.
 */
function run(s: Snow, rand: () => number, seconds: number, v: (t: number) => [number, number], each?: (t: number) => void, t0 = 0) {
  const frames = Math.round(seconds / DT);
  for (let i = 0; i < frames; i++) {
    const t = t0 + i * DT;
    step(s, DT, t, rand);
    const [vx, vy] = v(t - t0);
    slosh(s, vx, vy);
    settle(s.ground, DT, false);
    each?.(t);
  }
  return t0 + frames * DT;
}

const still = (): [number, number] => [0, 0];
/** A strong shake: the window flung left and right, ±2600 px/s at 2.5 Hz, for 1.2 s. */
const strongShake = (t: number): [number, number] => [t < 1.2 ? 2600 * Math.sin(2 * Math.PI * 2.5 * t) : 0, 0];
/** A plain drag: the window moved once, peaking at `peak` px/s, over 0.8 s. */
const drag =
  (peak: number) =>
  (t: number): [number, number] => [t < 0.8 ? peak * Math.sin((Math.PI * t) / 0.8) ** 2 : 0, 0];

/** Snow on the floor to the left and to the right of the middle. */
function sides(s: Snow) {
  let left = 0;
  let right = 0;
  const g = s.ground;
  for (let i = 0; i < g.phi.length; i++) {
    const m = g.front[i] * g.phi[i] * 2;
    if (i * 2 < s.width / 2) left += m;
    else right += m;
  }
  return { left, right };
}

describe("falling snow", () => {
  it("uses one flake per 22,000 px², between 24 and 64, and 1.3× on Christmas night up to 80", () => {
    expect(flakeCount(920, 620)).toBe(26);
    expect(flakeCount(1120, 740)).toBe(38);
    expect(flakeCount(1600, 900)).toBe(64);
    expect(flakeCount(3840, 2160)).toBe(64);
    expect(flakeCount(400, 300)).toBe(24);
    expect(flakeCount(0, 740)).toBe(0);
    expect(flakeCount(1120, 740, true)).toBe(49);
    expect(flakeCount(1920, 1080, true)).toBe(80);
  });

  it("splits the flakes 55/33/12 between far, middle and near", () => {
    const count = (n: number) => {
      const c = [0, 0, 0];
      for (let i = 0; i < n; i++) c[layerOf(i, n)]++;
      return c;
    };
    expect(count(100)).toEqual([55, 33, 12]);
    expect(count(38).reduce((a, b) => a + b)).toBe(38);
    expect(count(64)[2]).toBeGreaterThan(0);
  });

  it("draws every flake inside its layer's ranges", () => {
    const rand = seeded();
    LAYERS.forEach((layer, l) => {
      for (let i = 0; i < 200; i++) {
        const f = makeFlake(l, 1000, 700, rand, true);
        expect(f.r).toBeGreaterThanOrEqual(layer.r[0]);
        expect(f.r).toBeLessThanOrEqual(layer.r[1]);
        expect(f.speed).toBeGreaterThanOrEqual(layer.speed[0]);
        expect(f.speed).toBeLessThanOrEqual(layer.speed[1]);
        expect(f.alpha).toBeGreaterThanOrEqual(layer.alpha[0]);
        expect(f.alpha).toBeLessThanOrEqual(layer.alpha[1]);
        expect(f.amp).toBeGreaterThanOrEqual(4);
        expect(f.amp).toBeLessThanOrEqual(14);
        expect(f.period).toBeGreaterThanOrEqual(5);
        expect(f.period).toBeLessThanOrEqual(11);
        expect(f.y).toBeGreaterThanOrEqual(BIRTH_Y);
      }
    });
    expect(makeFlake(0, 1000, 700, rand, false).y).toBe(BIRTH_Y);
    expect(LAYERS.map((l) => l.wind)).toEqual([0.5, 0.75, 1]);
  });

  it("sways around its column", () => {
    const f = flake({ amp: 10 });
    expect(flakeX(f, 0)).toBeCloseTo(100);
    expect(flakeX(f, 2)).toBeCloseTo(110);
    expect(flakeX(f, 6)).toBeCloseTo(90);
  });

  it("follows w(t) = 5·sin(2πt/29) + 2.5·sin(2πt/11 + 1.3), scaled by layer, and wraps around", () => {
    expect(wind(0)).toBeCloseTo(2.5 * Math.sin(1.3), 6);
    expect(Math.abs(wind(7.25))).toBeLessThanOrEqual(7.5);
    const s = snow([flake({ x0: 500, y: 100, layer: 0 }), flake({ x0: 500, y: 100, layer: 2 }), flake({ x0: 1119.9, y: 100, layer: 2 })]);
    step(s, 1, 7.25, seeded());
    expect(Math.abs(s.flakes[1].x0 - 500)).toBeGreaterThan(Math.abs(s.flakes[0].x0 - 500));
    expect(s.flakes[2].x0).toBeGreaterThanOrEqual(0);
    expect(s.flakes[2].x0).toBeLessThan(1120);
  });

  it("lands on the floor's snow, leaves a mark and is born again at the top", () => {
    const s = snow([flake({ x0: 300, y: 700, r: 2 })]);
    step(s, 0.5, 0, seeded());
    expect(s.flakes[0].y).toBe(BIRTH_Y);
    expect(s.ground.b[150]).toBeGreaterThan(0.5);
  });

  it("drifts away from the pointer, sideways, gently, and only within 64 px", () => {
    const near = snow([flake({ x0: 110, y: 100, speed: 0 }), flake({ x0: 300, y: 100, speed: 0 }), flake({ x0: 100, y: 90 })]);
    near.px = 100;
    near.py = 110;
    step(near, 0.1, 0, seeded());
    expect(near.flakes[0].x0).toBeGreaterThan(110);
    expect(near.flakes[0].x0 - 110).toBeLessThanOrEqual(36 * 0.1);
    // Far from the pointer, only the wind moves it.
    expect(Math.abs(near.flakes[1].x0 - 300)).toBeLessThan(1);
    // Right above the pointer a flake moves aside and keeps falling: the pointer never lifts it.
    expect(near.flakes[2].x0).toBeGreaterThan(101);
    expect(near.flakes[2].y).toBeCloseTo(90 + 20 * 0.1, 9);
  });

  it("blows outwards from a puff and the push fades away", () => {
    const s = snow([flake({ x0: 140, y: 100, speed: 0 })]);
    puff(s, 100, 100, 160, 60, 0);
    expect(s.flakes[0].vx).toBeCloseTo(60 * (1 - 40 / 160), 3);
    for (let i = 0; i < 90; i++) step(s, 1 / 30, 0, seeded());
    expect(s.flakes[0].vx).toBeLessThan(45 * 0.02);
  });

  it("throws an extra from the floor's snow, slowed by the liquid, which falls back, lands once and returns its snow", () => {
    const s = snow();
    fillGround(s.ground, 0.6);
    const rand = seeded();
    const before = groundMass(s.ground);
    expect(launchExtra(s, 100, -60, -150, 14, rand)).toBe(true);
    const e = s.extras.find((x) => x.alive)!;
    expect(e.vy).toBe(-150);
    expect(e.mass).toBe(14);
    // Born on the snow, never inside it.
    expect(e.y + e.r).toBeLessThanOrEqual(708 - heightAt(s.ground, 100));
    let highest = 0;
    let landed = false;
    for (let i = 0; i < 60 * 30 && !landed; i++) {
      step(s, 1 / 30, i / 30, rand);
      highest = Math.max(highest, 708 - e.y);
      landed = !e.alive;
    }
    expect(landed).toBe(true);
    // Viscous, not ballistic: 150 px/s fading with τ = 0,7 s rises about 0,7·150 − fall, not v²/2g.
    expect(highest).toBeGreaterThan(50);
    expect(highest).toBeLessThan(130);
    expect(groundMass(s.ground)).toBeCloseTo(before + 14, 1);
    // The pool never grows.
    for (let i = 0; i < MAX_EXTRAS + 20; i++) launchExtra(s, 500, 0, -100, 14, rand);
    expect(s.extras).toHaveLength(MAX_EXTRAS);
    expect(launchExtra(s, 500, 0, -100, 14, rand)).toBe(false);
  });

  it("throws a little snow up from a puff near the floor (a finished download), and gets all of it back", () => {
    const rand = seeded(4);
    const s = snow();
    fillGround(s.ground, 0.9);
    const total = groundMass(s.ground);
    throwSnow(s, 200, 0.8, 80, 0.5, rand);
    const thrown = s.extras.filter((e) => e.alive);
    expect(thrown.length).toBeGreaterThan(5);
    for (const e of thrown) {
      expect(e.vy).toBeLessThanOrEqual(-60);
      expect(e.vy).toBeGreaterThanOrEqual(-160);
    }
    expect(groundMass(s.ground) + airMass(s)).toBeCloseTo(total, 0);
    run(s, rand, 30, still);
    expect(s.extras.every((e) => !e.alive)).toBe(true);
    expect(groundMass(s.ground)).toBeCloseTo(total, 0);
  });

  it("draws 30 frames per second, 15 after 30 s without focus", () => {
    expect(frameInterval(10_000, 9_000)).toBeCloseTo(1000 / 30);
    expect(frameInterval(40_001, 10_000)).toBeCloseTo(1000 / 15);
  });

  it("keeps the falling flakes when the window changes size", () => {
    const rand = seeded();
    const first = resizeFlakes([], 1120, 740, rand);
    expect(first).toHaveLength(38);
    const kept = first[0];
    const bigger = resizeFlakes(first, 1920, 1080, rand);
    expect(bigger).toHaveLength(64);
    expect(bigger[0]).toBe(kept);
    expect(resizeFlakes(bigger, 920, 620, rand).every((f) => f.x0 <= 920)).toBe(true);
  });
});

describe("the snow globe", () => {
  it("keeps the liquid still at rest: no flow anywhere", () => {
    const s = snow();
    const out = { u: 1, v: 1 };
    for (const [x, y] of [
      [10, 10],
      [560, 350],
      [1100, 700],
    ]) {
      flow(s, x, y, 3, out);
      expect(out.u).toBe(0);
      expect(out.v).toBe(0);
    }
  });

  it("answers the window's acceleration, against it, and calms down in a steady drag", () => {
    const s = snow();
    // Pushed to the right: the liquid lags behind, to the left.
    run(s, seeded(), 0.2, (t) => [Math.min(1, t / 0.1) * 2000, 0]);
    expect(s.ux).toBeLessThan(-60);
    // Held at the same speed: the liquid catches up and calms down.
    run(s, seeded(), 4, () => [2000, 0]);
    expect(Math.abs(s.ux)).toBeLessThan(2);
    // Up and down too.
    const v = snow();
    run(v, seeded(), 0.2, (t) => [0, Math.min(1, t / 0.1) * 2000]);
    expect(v.uy).toBeLessThan(-60);
  });

  it("flows around like a liquid: smooth, and back along the top when it runs along the bottom", () => {
    const s = snow();
    s.ux = -150;
    const out = { u: 0, v: 0 };
    flow(s, 560, 700, 0, out);
    const bottom = out.u;
    flow(s, 560, 8, 0, out);
    expect(bottom).toBeLessThan(-100);
    expect(out.u).toBeGreaterThan(100);
    // Up the left wall, down the right one.
    flow(s, 8, 354, 0, out);
    expect(out.v).toBeLessThan(-50);
    flow(s, 1112, 354, 0, out);
    expect(out.v).toBeGreaterThan(50);
    // No jumps: two points half a px apart flow almost alike, eddies included.
    s.swirl = 80;
    const a = { u: 0, v: 0 };
    for (let x = 0; x < 1120; x += 37) {
      for (let y = 0; y < 708; y += 41) {
        flow(s, x, y, 1.7, a);
        flow(s, x + 0.5, y + 0.5, 1.7, out);
        expect(Math.abs(a.u - out.u) + Math.abs(a.v - out.v)).toBeLessThan(8);
      }
    }
  });

  /** Window sizes from the smallest to a tall portrait one: the threshold must not depend on them. */
  const SIZES: Array<[number, number]> = [
    [1120, 740],
    [920, 620],
    [920, 1040],
    [920, 1400],
    [1920, 1040],
  ];

  it("only sways the flakes in the air with a plain drag, any way and in any window: the floor keeps all its snow", () => {
    for (const [w, h] of SIZES) {
      for (const peak of [700, 1000, 1300, 1600]) {
        for (const axis of [0, 1]) {
          const rand = seeded(2);
          const s = snow([], w, h);
          fillGround(s.ground, 0.9);
          s.flakes = resizeFlakes([], w, h, rand);
          const phi = Float32Array.from(s.ground.phi);
          let swayed = 0;
          let lost = 0;
          let flying = 0;
          run(
            s,
            rand,
            3,
            (t) => {
              const [v] = drag(peak)(t);
              return axis === 0 ? [v, 0] : [0, v];
            },
            () => {
              for (const f of s.flakes) swayed = Math.max(swayed, Math.abs(f.lx), Math.abs(f.ly));
              // Nothing leaves the floor (the flakes landing keep adding to it).
              const g = s.ground.phi;
              for (let i = 0; i < g.length; i++) {
                if (g[i] < phi[i]) lost = Math.max(lost, phi[i] - g[i]);
                phi[i] = g[i];
              }
              for (const e of s.extras) if (e.alive) flying++;
            },
          );
          expect(lost).toBe(0);
          expect(flying).toBe(0);
          expect(s.carry).toBe(0);
          expect(swayed).toBeGreaterThan(2);
        }
      }
    }
   }, 20_000);

  it("lifts nothing in a light shake, even straight from the window with no smoothing, in any window", () => {
    for (const [w, h] of SIZES) {
      for (const shake of [
        (t: number): [number, number] => [t < 1.2 ? 1300 * Math.sin(2 * Math.PI * 2 * t) : 0, 0],
        (t: number): [number, number] => [0, t < 1.2 ? 1300 * Math.sin(2 * Math.PI * 2 * t) : 0],
        // The one a maximize makes (and its 0.5 intensity), straight into the liquid.
        (t: number): [number, number] => [shakeVelocity(0.5, t), 0],
      ]) {
        const rand = seeded(5);
        const s = snow([], w, h);
        fillGround(s.ground, 0.9);
        const before = groundMass(s.ground);
        let swirled = 0;
        run(s, rand, 4, shake, () => {
          expect(s.extras.every((e) => !e.alive)).toBe(true);
          swirled = Math.max(swirled, s.swirl);
        });
        expect(groundMass(s.ground)).toBeCloseTo(before, 6);
        // It still stirs the liquid: the flakes in the air swirl.
        expect(swirled).toBeGreaterThan(20);
      }
    }
  });

  it("makes a maximize only the light shake it stands for: the window's jump is not a drag", () => {
    const rand = seeded(5);
    const s = snow([], 1920, 1040);
    fillGround(s.ground, 0.9);
    const tr = windowTrack();
    let hold = 0;
    let fastest = 0;
    for (let i = 0; i < 30 * 20; i++) {
      const t = i * DT;
      step(s, DT, t, rand);
      // At frame 10 the window jumps from (400, 200) to (0, 0) and grows: Natal.tsx forgets the
      // old position and starts the made-up shake (I = 0.5).
      const jumped = i >= 10;
      if (i === 10) {
        forgetPosition(tr);
        hold = SHAKE_S;
      }
      followWindow(tr, jumped ? 0 : 400, jumped ? 0 : 200, Number.NaN, Number.NaN, DT);
      fastest = Math.max(fastest, Math.hypot(tr.vx, tr.vy));
      let vx = tr.vx;
      if (hold > 0) {
        vx += shakeVelocity(0.5, SHAKE_S - hold);
        hold -= DT;
      }
      slosh(s, vx, tr.vy);
      settle(s.ground, DT, false);
      expect(s.extras.every((e) => !e.alive)).toBe(true);
    }
    expect(fastest).toBe(0);
    // A snap (Win+arrow) that moves the window without the made-up shake, missed by the resize:
    // the jump is still not a drag.
    const snap = windowTrack();
    for (let i = 0; i < 40; i++) {
      followWindow(snap, i < 10 ? 400 : 0, i < 10 ? 200 : 0, Number.NaN, Number.NaN, DT);
      expect(snap.vx).toBe(0);
    }
  });

  it("lifts nothing in a fast plain drag, however often onMoved reports it", () => {
    for (const every of [0, 1, 2, 3]) {
      const rand = seeded(5);
      const s = snow();
      fillGround(s.ground, 0.9);
      const tr = windowTrack();
      let x = 400;
      let reported = x;
      let fastest = 0;
      let flying = 0;
      for (let i = 0; i < 30 * 6; i++) {
        step(s, DT, i * DT, rand);
        // Up to 2600 px/s and back to rest over 1.2 s, as a hand drags.
        x += (i < 36 ? 2600 * Math.sin((Math.PI * i) / 36) : 0) * DT;
        if (every > 0 && i % every === 0) reported = x;
        followWindow(tr, x, 100, every > 0 ? reported : Number.NaN, every > 0 ? 100 : Number.NaN, DT);
        fastest = Math.max(fastest, tr.vx);
        slosh(s, tr.vx, tr.vy);
        settle(s.ground, DT, false);
        for (const e of s.extras) if (e.alive) flying++;
      }
      // The speed it measures is the drag's, never more.
      expect(fastest).toBeLessThan(2600 * 1.05);
      expect(fastest).toBeGreaterThan(2600 * 0.9);
      expect(flying).toBe(0);
    }
  });

  it("lifts nothing in a plain stop-and-go drag with abrupt starts, however sparse the reports", () => {
    for (const speed of [1300, 1600]) {
      for (const every of [1, 2, 3]) {
        for (let phase = 0; phase < every; phase++) {
          const rand = seeded(5);
          const s = snow();
          fillGround(s.ground, 0.9);
          const tr = windowTrack();
          let x = 400;
          let reported = x;
          let flying = 0;
          for (let i = 0; i < 30 * 8; i++) {
            step(s, DT, i * DT, rand);
            // 0.5 s moving, 0.5 s still, back the other way, from rest to full speed at once.
            const moving = Math.floor(i / 15) % 2 === 1;
            const dir = Math.floor(i / 30) % 2 === 1 ? -1 : 1;
            x += (moving ? dir * speed : 0) * DT;
            if ((i + phase) % every === 0) reported = x;
            followWindow(tr, x, 100, reported, 100, DT);
            slosh(s, tr.vx, tr.vy);
            settle(s.ground, DT, false);
            for (const e of s.extras) if (e.alive) flying++;
          }
          expect(flying).toBe(0);
        }
      }
    }
  });

  it("keeps the strong shake strong: it fills the air with lifted snow, in any window", () => {
    for (const [w, h] of SIZES) {
      const rand = seeded(5);
      const s = snow([], w, h);
      fillGround(s.ground, 0.9);
      let most = 0;
      run(s, rand, 3, strongShake, () => {
        let alive = 0;
        for (const e of s.extras) if (e.alive) alive++;
        most = Math.max(most, alive);
      });
      expect(most).toBeGreaterThanOrEqual(MAX_EXTRAS * 0.75);
    }
  });

  it("lifts snow off the mound on the side opposite the push", () => {
    // One hard push to the right: the liquid hits the left wall. A little snow, all from there.
    const rand = seeded(3);
    const s = snow();
    fillGround(s.ground, 0.9);
    const before = sides(s);
    run(s, rand, 0.4, (t) => [Math.min(1, t / 0.12) * 2600, 0]);
    const after = sides(s);
    expect(before.left - after.left).toBeGreaterThan(40);
    expect(before.right - after.right).toBeLessThan(1);
    // A shake of sharp pushes to the right and gentle returns: more, and still from the left.
    const saw = (t: number): [number, number] => {
      if (t >= 1.2) return [0, 0];
      const u = (t % 0.4) / 0.4;
      return [u < 0.15 ? (2600 * u) / 0.15 : 2600 * (1 - (u - 0.15) / 0.85), 0];
    };
    const g = snow();
    fillGround(g.ground, 0.9);
    const b0 = sides(g);
    run(g, seeded(3), 1.2, saw);
    const b1 = sides(g);
    expect(b0.left - b1.left).toBeGreaterThan(150);
    expect(b0.right - b1.right).toBeLessThan((b0.left - b1.left) / 3);
  });

  it("lifts in proportion to the shake: a harder one takes more", () => {
    const lifted = (amp: number) => {
      const s = snow();
      fillGround(s.ground, 0.9);
      const before = groundMass(s.ground);
      run(s, seeded(8), 0.4, (t) => [amp * Math.sin(2 * Math.PI * 2.5 * t), 0]);
      return before - groundMass(s.ground);
    };
    // Below the pool's ceiling (MAX_EXTRAS flakes in the air), more shake, more snow.
    const [soft, mid, hard] = [lifted(1500), lifted(1900), lifted(2300)];
    expect(hard).toBeLessThan(MAX_EXTRAS * 14);
    expect(soft).toBeLessThan(mid);
    expect(mid).toBeLessThan(hard);
  });

  it("keeps the snow a shake lifts: it is in the air and comes back to the floor as it lands", () => {
    const rand = seeded(5);
    const s = snow();
    fillGround(s.ground, 0.9);
    const total = groundMass(s.ground);
    let lowest = total;
    run(s, rand, 40, strongShake, () => {
      expect(groundMass(s.ground) + airMass(s)).toBeCloseTo(total, 0);
      lowest = Math.min(lowest, groundMass(s.ground));
    });
    expect(total - lowest).toBeGreaterThan(300);
    expect(s.extras.every((e) => !e.alive)).toBe(true);
    expect(groundMass(s.ground)).toBeCloseTo(total, 0);
  });

  it("raises the snow like a liquid: swirling, slowing down, then falling back slowly for seconds", () => {
    const rand = seeded(6);
    const s = snow();
    fillGround(s.ground, 0.9);
    const start = new Map<Flake, { x: number; peak: number; turned: boolean }>();
    let fastest = 0;
    let lastLanding = 0;
    const end = run(s, rand, 2, strongShake, () => {
      for (const e of s.extras) {
        if (!e.alive) continue;
        fastest = Math.max(fastest, -(e.vy + e.ly));
        if (!start.has(e)) start.set(e, { x: flakeX(e, 0), peak: 708 - e.y, turned: false });
      }
    });
    expect(start.size).toBeGreaterThan(20);
    // No straight jets: nothing leaves the floor faster than LIFT_V_MAX plus the eddies.
    expect(fastest).toBeLessThan(LIFT_V_MAX + 120);
    // Track them until they all land; 7 s after the shake, the slowest and fastest fall of any of
    // them between two frames (px/s).
    const prev = new Map<Flake, number>();
    let slowestLate = Number.POSITIVE_INFINITY;
    let fastestLate = 0;
    run(
      s,
      rand,
      60,
      still,
      (t) => {
        for (const e of s.extras) {
          const k = start.get(e);
          if (!k) continue;
          if (!e.alive) {
            if (prev.has(e)) lastLanding = t;
            prev.delete(e);
            continue;
          }
          k.peak = Math.max(k.peak, 708 - e.y);
          const y0 = prev.get(e);
          if (y0 !== undefined && e.y > y0) k.turned = true;
          // 7 s after the shake the eddies are weaker than the sinking: every lifted flake is
          // falling, calmly.
          if (t > end + 7 && y0 !== undefined) {
            slowestLate = Math.min(slowestLate, (e.y - y0) / DT);
            fastestLate = Math.max(fastestLate, (e.y - y0) / DT);
          }
          prev.set(e, e.y);
        }
      },
      end,
    );
    expect(slowestLate).toBeGreaterThan(0);
    expect(fastestLate).toBeLessThan(40);
    const peaks = [...start.values()].map((k) => k.peak).sort((a, b) => a - b);
    // Up to a few hundred px, not shot to the top.
    expect(peaks[peaks.length - 1]).toBeGreaterThan(120);
    expect(peaks[peaks.length - 1]).toBeLessThan(420);
    // They come back down slowly: the last ones land many seconds after the shake.
    expect(lastLanding - end).toBeGreaterThan(8);
    expect(s.extras.every((e) => !e.alive)).toBe(true);
  }, 20_000);

  it("never lets a flake through the floor, shake or not", () => {
    const rand = seeded(12);
    const s = snow();
    fillGround(s.ground, 0.9);
    s.flakes = resizeFlakes([], 1120, 740, rand);
    let seen = 0;
    // The worst case over every flake and every frame: how far below the floor line one got, and how
    // far into the snow (other flakes landing next to it in the same frame may raise the snow by a
    // px or two, hence the 3 px).
    let belowFloor = Number.NEGATIVE_INFINITY;
    let intoSnow = Number.NEGATIVE_INFINITY;
    const hard = (t: number): [number, number] =>
      t < 3 ? [2600 * Math.sin(2 * Math.PI * 2.5 * t), 1800 * Math.sin(2 * Math.PI * 1.7 * t)] : [0, 0];
    run(s, rand, 30, hard, (t) => {
      for (const list of [s.flakes, s.extras]) {
        for (const f of list) {
          if (!f.alive) continue;
          seen++;
          belowFloor = Math.max(belowFloor, f.y - s.floor);
          intoSnow = Math.max(intoSnow, f.y + f.r - (s.floor - heightAt(s.ground, flakeX(f, t))));
        }
      }
    });
    expect(seen).toBeGreaterThan(1000);
    expect(belowFloor).toBeLessThan(0);
    expect(intoSnow).toBeLessThanOrEqual(3);
  }, 20_000);

  it("never lifts a flake without a shake: snow falls calmly from the top, whatever the pointer does", () => {
    const rand = seeded(21);
    const s = snow();
    s.flakes = resizeFlakes([], 1120, 740, rand);
    const before = new Float64Array(s.flakes.length);
    let landed = 0;
    // The worst case over every flake and every frame: how far a fall strayed from the flake's own
    // speed (up or down).
    let stray = 0;
    for (let i = 0; i < 30 * 60; i++) {
      const t = i * DT;
      s.px = 560 + 500 * Math.sin(t * 0.7);
      s.py = 360 + 300 * Math.sin(t * 1.3);
      for (let k = 0; k < s.flakes.length; k++) before[k] = s.flakes[k].y;
      step(s, DT, t, rand);
      for (let k = 0; k < s.flakes.length; k++) {
        const f = s.flakes[k];
        if (f.y === BIRTH_Y) landed++;
        else stray = Math.max(stray, Math.abs(f.y - before[k] - f.speed * DT));
      }
    }
    expect(stray).toBeLessThan(1e-9);
    expect(landed).toBeGreaterThan(20);
    expect(s.extras.every((e) => !e.alive)).toBe(true);
  }, 20_000);

  it("shakes the globe by itself for the chimes and a maximize: a short swing that starts and ends at rest", () => {
    expect(shakeVelocity(1, 0)).toBeCloseTo(0);
    expect(Math.max(...Array.from({ length: 60 }, (_, i) => Math.abs(shakeVelocity(1, i / 60))))).toBeGreaterThan(2000);
    expect(Math.abs(shakeVelocity(0.5, 0.1))).toBeLessThan(Math.abs(shakeVelocity(1, 0.1)));
    expect(shakeVelocity(1, SHAKE_S)).toBeCloseTo(0, 6);
    expect(shakeVelocity(1, SHAKE_S + 0.3)).toBe(0);
    // Strong enough to lift a little snow at full intensity.
    const s = snow();
    fillGround(s.ground, 0.9);
    const before = groundMass(s.ground);
    run(s, seeded(), 1.2, (t) => [shakeVelocity(1, t), 0]);
    expect(groundMass(s.ground)).toBeLessThan(before);
  });

  it("lifts loose snow too: right after a maximize a strong shake takes about as much", () => {
    const lifted = (loose: boolean) => {
      const s = snow();
      fillGround(s.ground, loose ? 0.35 : 0.9);
      if (loose) {
        for (let i = 0; i < s.ground.phi.length; i++) s.ground.loose[i] = 0.55 * s.ground.front[i];
        s.ground.hasLoose = true;
      }
      const before = groundMass(s.ground);
      run(s, seeded(8), 0.8, strongShake);
      return before - groundMass(s.ground);
    };
    expect(lifted(true)).toBeGreaterThan(0.8 * lifted(false));
  });

  it("puts all the lifted snow back at once when the loop stops (pause, reduced motion)", () => {
    const rand = seeded(9);
    const s = snow();
    fillGround(s.ground, 0.9);
    const total = groundMass(s.ground);
    run(s, rand, 0.8, strongShake);
    expect(airMass(s)).toBeGreaterThan(0);
    landAll(s);
    expect(airMass(s)).toBe(0);
    expect(s.extras.every((e) => !e.alive)).toBe(true);
    expect(groundMass(s.ground)).toBeCloseTo(total, 0);
    expect(s.ux).toBe(0);
    expect(s.swirl).toBe(0);
  });
});

describe("the loop", () => {
  it("runs while visible and in motion", () => {
    expect(nextPhase("rest", false, false, false)).toBe("run");
    expect(nextPhase("fade", false, false, false)).toBe("run");
  });

  it("fades the flakes out before stopping in Game Mode, and stops at once when hidden", () => {
    expect(nextPhase("run", false, true, false)).toBe("fade");
    expect(nextPhase("fade", false, true, false)).toBe("fade");
    expect(nextPhase("run", false, true, true)).toBe("rest");
    expect(nextPhase("rest", false, true, false)).toBe("rest");
  });

  it("never runs with reduced motion", () => {
    for (const phase of ["run", "fade", "rest"] as const) {
      expect(nextPhase(phase, true, false, false)).toBe("rest");
    }
  });

  it("moves nothing in a step of zero seconds", () => {
    const s = snow([flake({ x0: 300, y: 200 })]);
    step(s, 0, 5, seeded());
    expect(s.flakes[0].y).toBe(200);
    expect(s.flakes[0].x0).toBe(300);
  });

  it("reads the layout again after a tab change or a resize in every state but minimized", () => {
    for (const phase of ["run", "fade", "rest"] as const) {
      for (const still of [false, true]) {
        // Tabs animate in: read right away and again once the new screen has settled.
        expect(layoutReads("tab", phase, still, false).length).toBeGreaterThan(1);
        expect(Math.max(...layoutReads("tab", phase, still, false))).toBeGreaterThanOrEqual(600);
        expect(layoutReads("resize", phase, still, false)).toEqual([0]);
        expect(layoutReads("resume", phase, still, false)).toEqual([0]);
      }
    }
    // Minimized: nothing at all; coming back counts as a resume.
    expect(layoutReads("tab", "rest", false, true)).toEqual([]);
    expect(layoutReads("resize", "rest", true, true)).toEqual([]);
  });
});
