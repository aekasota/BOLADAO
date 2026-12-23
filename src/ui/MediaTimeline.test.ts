import { expect, it } from "vitest";
import { clockTime, tickPlaces } from "./MediaTimeline";

it("writes the ruler as a clock in the app language", () => {
  expect(clockTime(825, 0, ",")).toBe("13:45");
  expect(clockTime(3932, 0, ",")).toBe("1:05:32");
  expect(clockTime(7, 0, ".")).toBe("0:07");
  expect(clockTime(65.25, 2, ",")).toBe("1:05,25");
  expect(clockTime(65.25, 2, ".")).toBe("1:05.25");
  expect(clockTime(3599.96, 1, ",")).toBe("1:00:00,0");
  expect(clockTime(12.34, 1, ",")).toBe("0:12,3");
  expect(clockTime(Number.NaN, 0, ",")).toBe("0:00");
  expect(clockTime(-3, 0, ",")).toBe("0:00");
});

it("shows tenths only when the zoom asks for them", () => {
  expect(tickPlaces(825.4, 0)).toBe(0);
  expect(tickPlaces(12, 0)).toBe(0);
  expect(tickPlaces(2, 31)).toBe(0);
  expect(tickPlaces(2.5, 0)).toBe(1);
  expect(tickPlaces(0.4, 0)).toBe(1);
  expect(tickPlaces(2, 31.5)).toBe(1);
});
