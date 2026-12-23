import { it, expect } from "vitest";
import { dateText, moveMonth, localSlot, parseDay, isClock } from "./localDate";
it("checks the exact day and the 24 hour clock", () => {
  expect(parseDay("2024-02-29")).toBeDefined();
  expect(parseDay("2025-02-29")).toBeUndefined();
  expect(localSlot("2029-01-01", "23:59")?.value.getHours()).toBe(23);
  expect(isClock("24:00")).toBe(false);
  expect(isClock("09:60")).toBe(false);
  expect(isClock("1:7")).toBe(false);
});
it("clamps month navigation at both leap and year boundaries", () => {
  expect(dateText(moveMonth(parseDay("2024-01-31")!, 1))).toBe("2024-02-29");
  expect(dateText(moveMonth(parseDay("2025-01-01")!, -1))).toBe("2024-12-01");
});
it("types and reads dates in the app language", async () => {
  const { typedDay, readTypedDay, dayPlaceholder, dayCaption } = await import("./localDate");
  expect(dayPlaceholder("pt")).toBe("dd/mm/aaaa");
  expect(dayPlaceholder("es")).toBe("dd/mm/aaaa");
  expect(dayPlaceholder("en")).toBe("mm/dd/yyyy");
  expect(typedDay("2026-12-21", "pt")).toBe("21/12/2026");
  expect(typedDay("2026-12-21", "en")).toBe("12/21/2026");
  expect(typedDay("2026-13-01", "pt")).toBe("");
  expect(readTypedDay("21/12/2026", "pt")).toBe("2026-12-21");
  expect(readTypedDay("3.1.2027", "es")).toBe("2027-01-03");
  expect(readTypedDay("12/21/2026", "en")).toBe("2026-12-21");
  expect(readTypedDay("21/12/2026", "en")).toBeUndefined();
  expect(readTypedDay("29/02/2025", "pt")).toBeUndefined();
  expect(readTypedDay("2026-12-21", "en")).toBe("2026-12-21");
  expect(readTypedDay("21/12", "pt")).toBeUndefined();
  const now = new Date(2026, 11, 21, 12);
  expect(dayCaption(new Date(2026, 11, 21, 12), "pt-BR", now)).toBe("21 de dez.");
  expect(dayCaption(new Date(2025, 11, 21, 12), "pt-BR", now)).toBe("21 de dez. de 2025");
  expect(dayCaption(new Date(2026, 11, 21, 12), "en-US", now)).toBe("Dec 21");
});
