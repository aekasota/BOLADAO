import { describe, expect, it } from "vitest";
import { dice } from "./hill";
import { fit } from "./picture";

describe("the size a photo is kept at", () => {
  it("brings a camera photo down to 2560 px wide, same proportions", () => {
    expect(fit(5370, 4320)).toEqual({ width: 2560, height: 2059 });
    expect(fit(4032, 3024)).toEqual({ width: 2560, height: 1920 });
  });

  it("never enlarges a small one", () => {
    expect(fit(800, 600)).toEqual({ width: 800, height: 600 });
    expect(fit(2560, 1440)).toEqual({ width: 2560, height: 1440 });
  });

  it("keeps a very tall strip inside what a canvas can hold, and never reaches zero", () => {
    expect(fit(1080, 20000)).toEqual({ width: 442, height: 8192 });
    expect(fit(100000, 10)).toEqual({ width: 2560, height: 1 });
  });
});

describe("the random numbers of the hill", () => {
  it("are the same every time, with green repeating red one layer up", () => {
    const pairs = dice();
    expect(pairs).toHaveLength(256 * 256 * 2);
    expect(dice()).toEqual(pairs);
    const red = (x: number, y: number) => pairs[((y & 255) * 256 + (x & 255)) * 2];
    const green = (x: number, y: number) => pairs[((y & 255) * 256 + (x & 255)) * 2 + 1];
    for (const [x, y] of [[0, 0], [250, 3], [17, 201]]) expect(green(x, y)).toBe(red(x + 37, y + 239));
    const mean = pairs.reduce((sum, n) => sum + n, 0) / pairs.length;
    expect(mean).toBeGreaterThan(125);
    expect(mean).toBeLessThan(130);
  });
});
