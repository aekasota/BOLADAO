import { describe, expect, it } from "vitest";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { keepPreviousRelease } from "./build-keep-previous.mjs";

function published(version, files = ["Boladao-Instalador.exe", "Boladao-Instalador.exe.sig", "SHA256SUMS.txt"]) {
  const dir = mkdtempSync(join(tmpdir(), "boladao-instalador-"));
  // build-installer.ps1 writes it without a BOM; an older one may have one.
  writeFileSync(join(dir, "latest.json"), `\uFEFF${JSON.stringify({ version })}`);
  for (const f of files) writeFileSync(join(dir, f), `${f} ${version}`);
  return dir;
}

describe("keepPreviousRelease", () => {
  it("copies the published release to v<version> before the candidate overwrites it", () => {
    const dir = published("1.3.0");
    try {
      const kept = keepPreviousRelease(dir, "2.0.0");
      expect(kept).toBe(join(dir, "v1.3.0"));
      for (const f of ["Boladao-Instalador.exe", "Boladao-Instalador.exe.sig", "latest.json", "SHA256SUMS.txt"]) {
        expect(readFileSync(join(kept, f), "utf8")).toBe(readFileSync(join(dir, f), "utf8"));
      }
      // The originals stay until the build replaces them.
      expect(existsSync(join(dir, "Boladao-Instalador.exe"))).toBe(true);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  it("does nothing when the files are a candidate of the same version", () => {
    const dir = published("2.0.0");
    try {
      expect(keepPreviousRelease(dir, "2.0.0")).toBeNull();
      expect(existsSync(join(dir, "v2.0.0"))).toBe(false);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  it("never overwrites a copy it kept before", () => {
    const dir = published("1.3.0");
    try {
      mkdirSync(join(dir, "v1.3.0"));
      writeFileSync(join(dir, "v1.3.0", "Boladao-Instalador.exe"), "a publicada");
      keepPreviousRelease(dir, "2.0.0");
      expect(readFileSync(join(dir, "v1.3.0", "Boladao-Instalador.exe"), "utf8")).toBe("a publicada");
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  it("has nothing to keep without a manifest", () => {
    const dir = mkdtempSync(join(tmpdir(), "boladao-instalador-"));
    try {
      expect(keepPreviousRelease(dir, "2.0.0")).toBeNull();
      expect(keepPreviousRelease(join(dir, "nao-existe"), "2.0.0")).toBeNull();
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  it("refuses a manifest version that is not a plain release, since it names a folder", () => {
    const dir = published("../../fora");
    try {
      expect(() => keepPreviousRelease(dir, "2.0.0")).toThrow();
      expect(existsSync(join(dir, "..", "fora"))).toBe(false);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });
});
