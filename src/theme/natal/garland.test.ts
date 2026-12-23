import { describe, expect, it } from "vitest";
import { ANCHOR_Y, GLASS_DROP, breath, garland, lightsUpAt, lit, lowestBulb, spanCount, waveBoost } from "./garland";

describe("string of lights", () => {
  it("has max(5, round(L/150)) equal spans", () => {
    expect(spanCount(920)).toBe(6);
    expect(spanCount(1120)).toBe(7);
    expect(spanCount(600)).toBe(5);
    expect(spanCount(1920)).toBe(13);
    const g = garland(1120);
    expect(g.spans).toHaveLength(7);
    expect(g.spans[0].x0).toBe(0);
    expect(g.spans[6].x1).toBeCloseTo(1120);
  });

  it("hangs three bulbs per span at 0.22, 0.5 and 0.78, numbered from the left after the hole's", () => {
    const g = garland(1500);
    expect(g.bulbs).toHaveLength(30);
    const [a, b, c] = g.bulbs;
    const span = 1500 / 10;
    expect(a.x).toBeCloseTo(0.22 * span, 6);
    expect(b.x).toBeCloseTo(0.5 * span, 6);
    expect(c.x).toBeCloseTo(0.78 * span, 6);
    expect(g.bulbs.map((x) => x.index)).toEqual(g.bulbs.map((_, i) => i + 1));
    // The middle bulb hangs from the lowest point of its span: the anchor plus the sag (14).
    expect(b.wireY).toBeCloseTo(ANCHOR_Y + 14, 6);
    expect(b.gy).toBeCloseTo(b.wireY + GLASS_DROP, 6);
  });

  it("never reaches the content: the lowest bulb ends above 42 px (about 30)", () => {
    for (const w of [920, 1120, 1600, 1920, 2560]) {
      const low = lowestBulb(garland(w));
      expect(low).toBeLessThan(42);
      expect(low).toBeCloseTo(4.5 + 18 + 4.4 + 2.9, 0);
    }
  });

  it("hangs the same string lower when asked, wire and bulbs together", () => {
    const top = garland(1120);
    const low = garland(1120, 58);
    expect(top.y).toBe(ANCHOR_Y);
    expect(low.y).toBe(ANCHOR_Y + 58);
    low.spans.forEach((s, i) => expect(s).toEqual({ ...top.spans[i], cy: top.spans[i].cy + 58 }));
    low.bulbs.forEach((b, i) => {
      expect(b.x).toBe(top.bulbs[i].x);
      expect(b.wireY).toBeCloseTo(top.bulbs[i].wireY + 58, 6);
      expect(b.gy).toBeCloseTo(top.bulbs[i].gy + 58, 6);
    });
  });

  it("breathes slowly between 0.72 and 1, as a wave along the string", () => {
    let low = 1;
    let high = 0;
    for (let t = 0; t < 10; t += 0.05) {
      low = Math.min(low, breath(3, t));
      high = Math.max(high, breath(3, t));
    }
    expect(low).toBeCloseTo(0.72, 2);
    expect(high).toBeCloseTo(1, 2);
    expect(breath(0, 0)).not.toBeCloseTo(breath(5, 0), 2);
  });

  it("sends a wave of light across the string in 0.9 s", () => {
    expect(waveBoost(10, 10, 0, 1000)).toBeCloseTo(0.6);
    expect(waveBoost(10.9, 10, 1000, 1000)).toBeCloseTo(0.6);
    expect(waveBoost(10, 10, 1000, 1000)).toBeLessThan(0.01);
    expect(waveBoost(12, 10, 0, 1000)).toBeLessThan(0.001);
  });

  it("lights up from the hole, left to right, at the opening", () => {
    expect(lightsUpAt(0, 1000)).toBeCloseTo(0.5);
    expect(lightsUpAt(1000, 1000)).toBeCloseTo(1.6);
    expect(lit(0.4, 0.5)).toBe(0);
    expect(lit(0.74, 0.5)).toBe(1);
    expect(lit(0.62, 0.5)).toBeGreaterThan(0.5);
  });
});
