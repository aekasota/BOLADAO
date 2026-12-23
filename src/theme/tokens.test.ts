import { describe, expect, it } from "vitest";

// Read from disk: Vitest turns CSS imports (even ?raw) into empty modules. The specifier is a
// plain string so TypeScript does not look for Node's types, which the project does not ship.
const fsModule: string = "node:fs";
const { readFileSync } = (await import(/* @vite-ignore */ fsModule)) as {
  readFileSync(path: URL, encoding: "utf8"): string;
};
const tokens = readFileSync(new URL("./tokens.css", import.meta.url), "utf8");

type Rgb = [number, number, number];
const THEMES = ["sangue", "papel", "acido", "cobalto", "breu", "nostalgia"];

function themeVars(theme: string): Record<string, string> {
  const block = new RegExp(`\\[data-theme="${theme}"\\]\\s*\\{([^}]*)\\}`).exec(tokens)?.[1] ?? "";
  return Object.fromEntries([...block.matchAll(/(--[\w-]+):\s*([^;]+);/g)].map((m) => [m[1], m[2].trim()]));
}
const rgb = (hex: string): Rgb => [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16)) as Rgb;
const mix = (a: Rgb, b: Rgb, p: number): Rgb => a.map((v, i) => v * p + b[i] * (1 - p)) as Rgb;
function luminance([r, g, b]: Rgb) {
  const c = (v: number) => ((v /= 255) <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4);
  return 0.2126 * c(r) + 0.7152 * c(g) + 0.0722 * c(b);
}
function contrast(a: Rgb, b: Rgb) {
  const [x, y] = [luminance(a), luminance(b)].sort((m, n) => n - m);
  return (x + 0.05) / (y + 0.05);
}

describe("tokens", () => {
  it("never puts a weight in font-variation-settings, which would cancel every font-weight", () => {
    expect(tokens).not.toMatch(/font-variation-settings[^;]*wght/);
  });

  it("declares a color scheme for every theme", () => {
    for (const theme of THEMES) {
      expect(themeVars(theme)).toBeDefined();
      expect(new RegExp(`\\[data-theme="${theme}"\\]\\s*\\{\\s*color-scheme: (dark|light);`).test(tokens)).toBe(
        true,
      );
    }
  });

  it("keeps the empty slider rail at 3:1 or more against every surface in every theme", () => {
    const rule = /--track:\s*color-mix\(in srgb, var\(--text-3\) (\d+)%, var\(--surface-2\)\)/.exec(tokens);
    expect(rule).not.toBeNull();
    const p = Number(rule![1]) / 100;
    for (const theme of THEMES) {
      const v = themeVars(theme);
      const track = mix(rgb(v["--text-3"]), rgb(v["--surface-2"]), p);
      for (const surface of ["--bg", "--surface-1", "--surface-2"]) {
        expect(contrast(track, rgb(v[surface])), theme + " " + surface).toBeGreaterThanOrEqual(3);
      }
    }
  });

  it("gives the sent chat bubble a readable time and every theme its snow", () => {
    for (const theme of THEMES) {
      const v = themeVars(theme);
      // --bubble-out-bg is var(--text) in every theme.
      expect(contrast(rgb(v["--bubble-out-meta"]), rgb(v["--text"])), theme).toBeGreaterThanOrEqual(4.5);
      expect(v["--snow"], theme).toMatch(/^#[0-9A-F]{6}$/i);
      expect(v["--snow-edge"], theme).toBeDefined();
    }
    expect(tokens).toMatch(/--bubble-out-bg:\s*var\(--text\);/);
    expect(tokens).toMatch(/--bubble-out-text:\s*var\(--bg\);/);
  });

  it("draws field edges with the 3:1 rail, keeping --line for dividers", () => {
    // The rail itself is checked at 3:1 against bg, surface-1 and surface-2 above.
    expect(tokens).toMatch(/--field-line:\s*var\(--track\);/);
    expect(tokens).toMatch(/\.op-input \{[^}]*border: 1px solid var\(--field-line\);/);
  });

  it("sizes controls by the spec: fields 36/12 (32/8 dense), menu rows 34, icon buttons 28/24/36", () => {
    for (const [token, value] of [
      ["--field-h", "36px"],
      ["--field-h-sm", "32px"],
      ["--field-r", "var(--radius-input)"],
      ["--field-r-sm", "8px"],
      ["--control-r", "8px"],
      ["--menu-row-h", "34px"],
      ["--menu-row-r", "6px"],
      ["--icon-btn", "28px"],
      ["--icon-btn-row", "24px"],
      ["--icon-btn-composer", "36px"],
    ]) {
      expect(tokens, token).toContain(token + ": " + value + ";");
    }
  });

  it("ships no window-shell rules to the phone page", () => {
    expect(tokens).not.toMatch(/\.(notch-|status-chip|lang-pop|res-pop|update-chip|win-ctrl|resize-)/);
  });

  it("keeps the label of a primary button readable on hover", () => {
    for (const theme of THEMES) {
      const v = themeVars(theme);
      expect(contrast(rgb(v["--on-accent"]), rgb(v["--accent-hover"])), theme).toBeGreaterThanOrEqual(4.5);
    }
  });
});
