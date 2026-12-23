import { afterEach, describe, expect, it } from "vitest";
import { christmasAvailable, nextChime, silentNight } from "./availability";

// The tests run in Node, which applies a new TZ immediately; the project has no @types/node.
declare const process: { env: Record<string, string | undefined> };

const zone = process.env.TZ;
afterEach(() => {
  if (zone === undefined) delete process.env.TZ;
  else process.env.TZ = zone;
});

describe("christmasAvailable", () => {
  it("lasts until the last second of 2 January and ends at midnight of the 3rd", () => {
    expect(christmasAvailable(new Date(2026, 11, 21, 12, 0, 0))).toBe(true);
    expect(christmasAvailable(new Date(2027, 0, 2, 23, 59, 59))).toBe(true);
    expect(christmasAvailable(new Date(2027, 0, 2, 23, 59, 59, 999))).toBe(true);
    expect(christmasAvailable(new Date(2027, 0, 3, 0, 0, 0))).toBe(false);
    expect(christmasAvailable(new Date(2027, 0, 3, 0, 0, 1))).toBe(false);
    expect(christmasAvailable(new Date(2027, 11, 25, 12, 0, 0))).toBe(false);
  });

  it("does not show the theme for an invalid clock", () => {
    expect(christmasAvailable(new Date(Number.NaN))).toBe(false);
  });

  it.each(["America/Sao_Paulo", "America/Los_Angeles", "Asia/Tokyo", "Pacific/Kiritimati", "UTC"])(
    "follows the local clock in %s",
    (tz) => {
      process.env.TZ = tz;
      expect(christmasAvailable(new Date(2027, 0, 2, 23, 59, 59))).toBe(true);
      expect(christmasAvailable(new Date(2027, 0, 3, 0, 0, 0))).toBe(false);
    },
  );

  it("ends at a different instant in each time zone", () => {
    // 3 January, 02:30 UTC: still 2 January, 23:30 in São Paulo; already 11:30 of the 3rd in Tokyo.
    const instant = new Date(Date.UTC(2027, 0, 3, 2, 30, 0));
    process.env.TZ = "America/Sao_Paulo";
    expect(new Date(2027, 0, 3).getTimezoneOffset()).toBe(180);
    expect(christmasAvailable(instant)).toBe(true);
    process.env.TZ = "Asia/Tokyo";
    expect(new Date(2027, 0, 3).getTimezoneOffset()).toBe(-540);
    expect(christmasAvailable(instant)).toBe(false);
  });
});

describe("Christmas night and the chimes", () => {
  it("snows more from 24 December at 18:00 to the end of the 25th, local time", () => {
    expect(silentNight(new Date(2026, 11, 24, 17, 59, 59))).toBe(false);
    expect(silentNight(new Date(2026, 11, 24, 18, 0, 0))).toBe(true);
    expect(silentNight(new Date(2026, 11, 25, 23, 59, 59))).toBe(true);
    expect(silentNight(new Date(2026, 11, 26, 0, 0, 0))).toBe(false);
    expect(silentNight(new Date(2026, 11, 22, 12, 0, 0))).toBe(false);
  });

  it("chimes at midnight of the 25th (writing the greeting again) and of 1 January (not)", () => {
    const christmas = nextChime(new Date(2026, 11, 22, 1, 0, 0));
    expect(christmas?.at.getTime()).toBe(new Date(2026, 11, 25, 0, 0, 0).getTime());
    expect(christmas?.rewrite).toBe(true);
    const newYear = nextChime(new Date(2026, 11, 25, 0, 0, 0));
    expect(newYear?.at.getTime()).toBe(new Date(2027, 0, 1, 0, 0, 0).getTime());
    expect(newYear?.rewrite).toBe(false);
  });

  it("has no chime once the theme is gone", () => {
    expect(nextChime(new Date(2027, 0, 1, 0, 0, 1))).toBeNull();
    expect(nextChime(new Date(Number.NaN))).toBeNull();
  });
});

