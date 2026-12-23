import { describe, expect, it } from "vitest";
import { middlePath } from "./middlePath";

/** A monospace measure: a text fits when it has at most `n` characters. */
const upTo = (n: number) => (text: string) => text.length <= n;

describe("middlePath", () => {
  const file = "C:\\Users\\Teste\\Músicas\\Arquivo\\Nils Frahm\\Says.mp4";

  it("keeps a path that fits", () => {
    expect(middlePath(file, upTo(200))).toBe(file);
  });

  it("cuts the middle, keeping the start, the last folder and the file name", () => {
    expect(middlePath(file, upTo(40))).toBe("C:\\Users\\Teste\\…\\Nils Frahm\\Says.mp4");
    expect(middlePath(file, upTo(30))).toBe("C:\\Users\\…\\Nils Frahm\\Says.mp4");
    expect(middlePath(file, upTo(25))).toBe("C:\\…\\Nils Frahm\\Says.mp4");
  });

  it("drops the last folder before the file name", () => {
    expect(middlePath(file, upTo(15))).toBe("C:\\…\\Says.mp4");
  });

  it("cuts inside the name, keeping its end and extension, when nothing else fits", () => {
    const out = middlePath(file, upTo(10));
    expect(out.length).toBeLessThanOrEqual(10);
    expect(out).toContain("…");
    expect(out.endsWith(".mp4")).toBe(true);
  });

  it("keeps the separator style of each system", () => {
    expect(middlePath("/home/teste/Vídeos/Shows/2024/Ao vivo.mkv", upTo(30))).toBe("/home/teste/…/2024/Ao vivo.mkv");
    expect(middlePath("\\\\nas\\share\\a\\b\\c\\file.flac", upTo(25))).toBe("\\\\nas\\share\\…\\c\\file.flac");
  });
});
