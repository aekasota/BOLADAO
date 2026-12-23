import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { stepNumber } from "../../ui/NumberField";
import { arrowAt, hold } from "./spin";

describe("arrows of a number", () => {
  const box = { top: 100, right: 200, height: 24 };

  it("adds on the upper half and takes away on the lower half", () => {
    expect(arrowAt(box, 190, 101)).toBe("up");
    expect(arrowAt(box, 190, 111)).toBe("up");
    expect(arrowAt(box, 190, 112)).toBe("down");
    expect(arrowAt(box, 199, 123)).toBe("down");
  });

  it("leaves the rest of the field to the text", () => {
    expect(arrowAt(box, 182, 105)).toBe("up");
    expect(arrowAt(box, 181, 105)).toBeUndefined();
    expect(arrowAt(box, 20, 120)).toBeUndefined();
  });
});

describe("a held arrow", () => {
  beforeEach(() => void vi.useFakeTimers());
  afterEach(() => void vi.useRealTimers());

  it("steps at once, waits, then repeats until it is let go", () => {
    const step = vi.fn();
    const stop = hold(step);
    expect(step).toHaveBeenCalledTimes(1);
    vi.advanceTimersByTime(399);
    expect(step).toHaveBeenCalledTimes(1);
    vi.advanceTimersByTime(1);
    expect(step).toHaveBeenCalledTimes(2);
    vi.advanceTimersByTime(180);
    expect(step).toHaveBeenCalledTimes(5);
    stop();
    vi.advanceTimersByTime(1000);
    expect(step).toHaveBeenCalledTimes(5);
  });

  it("stops where the step lets it go", () => {
    let stop = () => {};
    const step = vi.fn(() => stop());
    stop = hold(step);
    vi.advanceTimersByTime(2000);
    expect(step).toHaveBeenCalledTimes(2);
  });

  it("stays inside the limits however long it is held", () => {
    let value = 8;
    const stop = hold(() => (value = stepNumber(value, 1, { min: 1, max: 10 })));
    vi.advanceTimersByTime(3000);
    stop();
    expect(value).toBe(10);
  });
});
