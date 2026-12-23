import { describe, expect, it } from "vitest";
import {
  BLANK,
  ERASE_FRAMES,
  GREETING,
  GREETING_HEIGHT,
  MARK_MS,
  MARKS,
  STROKE_FILL,
  STROKE_GAP_MS,
  WRITE_FRAMES,
  WRITTEN,
  greetingSpot,
  SPOT_GAP,
  SPOT_ROOM,
  writing,
  writingTotal,
} from "./greeting";

describe("greeting in the status bar", () => {
  it("says it in the app's language, at the widths of the lettering", () => {
    expect(GREETING.pt.label).toBe("Feliz Natal");
    expect(GREETING.en.label).toBe("Merry Christmas");
    expect(GREETING.es.label).toBe("Feliz Navidad");
    expect([GREETING.pt.width, GREETING.en.width, GREETING.es.width]).toEqual([71, 101, 87]);
    expect(GREETING_HEIGHT).toBe(21);
  });

  it("is drawn only with paths that stay inside their box", () => {
    for (const g of Object.values(GREETING)) {
      expect(g.strokes.length).toBeGreaterThan(4);
      for (const d of g.strokes) {
        expect(d).toMatch(/^M/);
        const nums = d.match(/-?\d*\.?\d+/g)!.map(Number);
        // Absolute coordinates (h is relative and tiny: the dots).
        const abs = d.includes("h") ? nums.slice(0, 2) : nums;
        for (let i = 0; i + 1 < abs.length; i += 2) {
          expect(abs[i]).toBeGreaterThanOrEqual(0);
          expect(abs[i]).toBeLessThanOrEqual(g.width);
          expect(abs[i + 1]).toBeGreaterThanOrEqual(0);
          expect(abs[i + 1]).toBeLessThanOrEqual(GREETING_HEIGHT);
        }
      }
    }
  });

  it("ends each greeting with its dots and bars", () => {
    expect(GREETING.pt.strokes.at(-2)).toContain("h.01");
    expect(GREETING.en.strokes.at(-2)).toContain("h.01");
    expect(GREETING.es.strokes.at(-1)).toContain("h.01");
    expect(Object.values(MARKS)).toEqual([2, 2, 2]);
  });

  it("sits in the free gap left of the chips without taking room from anything", () => {
    // 1120 px: summary 182–892 with its 144 px text centered (609–681), chips from 908.
    const at = greetingSpot({ left: 182, width: 710 }, 144, 908, 71);
    // 20 px from the first chip, so the lettering never looks glued to the filled red chip.
    expect(SPOT_GAP).toBe(20);
    expect(at).toBe(908 - 20 - 71);
    // The greeting never comes closer than SPOT_ROOM to the summary's text.
    expect(at! - (182 + (710 + 144) / 2)).toBeGreaterThanOrEqual(SPOT_ROOM);
  });

  it("hides when the gap is too small: a narrow window with both update chips", () => {
    // 920 px with two update chips: chips from 470, summary text ends at 465.
    expect(greetingSpot({ left: 182, width: 272 }, 144, 470, 101)).toBeNull();
    // Exactly the room it needs, then one px less.
    const textRight = 182 + (300 + 100) / 2;
    const chips = textRight + SPOT_ROOM + 71 + SPOT_GAP;
    expect(greetingSpot({ left: 182, width: 300 }, 100, chips, 71)).toBe(textRight + SPOT_ROOM);
    expect(greetingSpot({ left: 182, width: 300 }, 100, chips - 1, 71)).toBeNull();
  });

  it("counts a cut summary (with an ellipsis) as reaching its own right edge", () => {
    // Text wider than its box: it fills the box up to 300 + 182.
    expect(greetingSpot({ left: 182, width: 300 }, 400, 482 + SPOT_ROOM + 71 + SPOT_GAP, 71)).toBe(482 + SPOT_ROOM);
  });

  it("writes at a constant 200 px/s, 70 ms between strokes, dots and bars at 90 ms each", () => {
    const plan = writing([200, 100, 3, 1], 2);
    expect(plan[0]).toEqual({ delay: 0, duration: 1000 });
    expect(plan[1]).toEqual({ delay: 1000 + STROKE_GAP_MS, duration: 500 });
    expect(plan[2].duration).toBe(MARK_MS);
    expect(plan[3].duration).toBe(MARK_MS);
    expect(plan[3].delay).toBe(plan[2].delay + MARK_MS + STROKE_GAP_MS);
    expect(writingTotal(plan)).toBe(plan[3].delay + MARK_MS);
    expect(writingTotal([])).toBe(0);
  });

  it("keeps every stroke hidden until its own turn, so a round cap never shows as a loose dot", () => {
    // Before writing, and during each stroke's delay (the base style shows, not the first frame).
    expect(BLANK).toEqual({ visibility: "hidden", strokeDashoffset: "1" });
    expect(STROKE_FILL).toBe("forwards");
    // While it is written and after: visible.
    expect(WRITE_FRAMES.map((f) => f.visibility)).toEqual(["visible", "visible"]);
    expect(WRITE_FRAMES.map((f) => f.strokeDashoffset)).toEqual([1, 0]);
    expect(WRITTEN).toEqual({ visibility: "visible", strokeDashoffset: "0" });
  });

  it("hides each stroke again as soon as it has been erased at the chime", () => {
    expect(ERASE_FRAMES[0]).toEqual({ strokeDashoffset: 0, visibility: "visible" });
    expect(ERASE_FRAMES[ERASE_FRAMES.length - 1]).toEqual({ strokeDashoffset: 1, visibility: "hidden" });
  });
});

