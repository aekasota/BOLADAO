import { describe, expect, it } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import {
  NumberField,
  clampNumber,
  commitNumber,
  decimalSeparator,
  fieldPrecision,
  formatNumber,
  isDraft,
  parseNumber,
  stepNumber,
} from "./NumberField";

const noop = () => {};

describe("NumberField", () => {
  it("writes decimals in the app language", () => {
    expect(decimalSeparator("pt-BR")).toBe(",");
    expect(decimalSeparator("es")).toBe(",");
    expect(decimalSeparator("en")).toBe(".");
    expect(formatNumber(1.5, 2, ",")).toBe("1,5");
    expect(formatNumber(1.25, 2, ".")).toBe("1.25");
    expect(formatNumber(12, 0, ",")).toBe("12");
    expect(formatNumber(null, 2, ",")).toBe("");
    expect(formatNumber(-14, 0, ",")).toBe("\u221214");
  });

  it("reads both separators and tells empty from unfinished text", () => {
    expect(parseNumber("1,5")).toBe(1.5);
    expect(parseNumber("1.5")).toBe(1.5);
    expect(parseNumber(",5")).toBe(0.5);
    expect(parseNumber("2,")).toBe(2);
    expect(parseNumber("-14")).toBe(-14);
    expect(parseNumber("\u221214,5")).toBe(-14.5);
    expect(parseNumber("")).toBeNull();
    expect(parseNumber("  ")).toBeNull();
    expect(parseNumber("-")).toBeUndefined();
    expect(parseNumber(",")).toBeUndefined();
    expect(parseNumber("1e3")).toBeUndefined();
  });

  it("only lets numeric text be typed", () => {
    expect(isDraft("12,3", false)).toBe(true);
    expect(isDraft("", false)).toBe(true);
    expect(isDraft("-", true)).toBe(true);
    expect(isDraft("-", false)).toBe(false);
    expect(isDraft("\u221214", true)).toBe(true);
    expect(isDraft("1,2,3", true)).toBe(false);
    expect(isDraft("12a", true)).toBe(false);
    expect(isDraft("1 000", true)).toBe(false);
  });

  it("steps by step, ten steps with Shift, inside the limits and without float noise", () => {
    expect(stepNumber(3, 1, { min: 1, max: 6 })).toBe(4);
    expect(stepNumber(6, 1, { min: 1, max: 6 })).toBe(6);
    expect(stepNumber(1, -1, { min: 1, max: 6 })).toBe(1);
    expect(stepNumber(0.1, 1, { step: 0.1 })).toBe(0.2);
    expect(stepNumber(0.7, 1, { step: 0.1, factor: 10 })).toBe(1.7);
    expect(stepNumber(2, -1, { min: 0, step: 0.01, factor: 10 })).toBe(1.9);
    expect(stepNumber(-14, -1, { min: -23, max: -14 })).toBe(-15);
  });

  it("starts an empty field from its limit", () => {
    expect(stepNumber(null, 1, { min: 1, max: 6 })).toBe(1);
    expect(stepNumber(null, -1, { min: 1, max: 6 })).toBe(6);
    expect(stepNumber(null, 1, {})).toBe(0);
  });

  it("clamps and rounds when the field is left", () => {
    expect(commitNumber("9", { min: 1, max: 6 })).toBe(6);
    expect(commitNumber("0", { min: 1, max: 6 })).toBe(1);
    expect(commitNumber("1,234", { step: 0.01 })).toBe(1.23);
    expect(commitNumber("", { min: 1 })).toBeNull();
    expect(commitNumber("-", { min: -5 })).toBeUndefined();
    expect(clampNumber(5, undefined, 3)).toBe(3);
    expect(fieldPrecision(0.01)).toBe(2);
    expect(fieldPrecision(1, 0.5)).toBe(1);
    expect(fieldPrecision(1e-7)).toBe(7);
  });

  it("is a text field with spin-button semantics, no native arrows and no spellcheck", () => {
    const html = renderToStaticMarkup(
      <NumberField value={1.5} onChange={noop} min={0} max={10} step={0.5} unit="s" label="Início" />,
    );
    expect(html).toContain('type="text"');
    expect(html).not.toContain('type="number"');
    expect(html).toContain('role="spinbutton"');
    expect(html).toContain('aria-label="Início"');
    expect(html).toContain('aria-valuenow="1.5"');
    expect(html).toContain('aria-valuemin="0"');
    expect(html).toContain('aria-valuemax="10"');
    expect(html).toContain('value="1,5"');
    expect(html).toContain('aria-valuetext="1,5 s"');
    expect(html).toContain('spellCheck="false"');
    expect(html).toContain('inputMode="decimal"');
    expect(html).toContain(">s</span>");
  });

  it("shows an empty value as an empty field", () => {
    const html = renderToStaticMarkup(<NumberField value={null} onChange={noop} min={1} max={6} label="Downloads" />);
    expect(html).toContain('value=""');
    expect(html).not.toContain("aria-valuenow");
    expect(html).toContain('inputMode="numeric"');
  });
});

describe("NumberField when empty", () => {
  it("says what empty means and hides the unit without moving anything", () => {
    const html = renderToStaticMarkup(
      <NumberField value={null} onChange={noop} unit="kbps" label="Taxa de bits" placeholder="Auto" />,
    );
    expect(html).toContain('placeholder="Auto"');
    expect(html).toContain('data-empty="true"');
    expect(html).toContain(">kbps</span>");
    const filled = renderToStaticMarkup(<NumberField value={320} onChange={noop} unit="kbps" label="Taxa de bits" />);
    expect(filled).not.toContain("data-empty");
  });
});
