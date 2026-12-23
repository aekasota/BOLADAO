import { describe, expect, it } from "vitest";
import { mkdtempSync, mkdirSync, readFileSync, rmSync, writeFileSync, existsSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { spawnSync } from "node:child_process";
import { checkEngines, checkVersions } from "./build-check-versions.mjs";

const repoRoot = join(dirname(fileURLToPath(import.meta.url)), "..");

function fakeRepo({ pkg = "2.0.0", lockTop = pkg, lockRoot = pkg, cargo = pkg, tauri = pkg, cargoLock = pkg } = {}) {
  const root = mkdtempSync(join(tmpdir(), "boladao-versions-"));
  mkdirSync(join(root, "src-tauri"));
  writeFileSync(join(root, "package.json"), JSON.stringify({ name: "boladao", version: pkg }, null, 2));
  writeFileSync(
    join(root, "package-lock.json"),
    JSON.stringify({ name: "boladao", version: lockTop, packages: { "": { name: "boladao", version: lockRoot } } }, null, 2),
  );
  writeFileSync(
    join(root, "src-tauri", "Cargo.toml"),
    `[package]\r\nname = "boladao"\r\nversion = "${cargo}"\r\n\r\n[dependencies]\r\nserde = { version = "1" }\r\n`,
  );
  writeFileSync(join(root, "src-tauri", "tauri.conf.json"), JSON.stringify({ productName: "Boladão", version: tauri }, null, 2));
  writeFileSync(
    join(root, "src-tauri", "Cargo.lock"),
    `[[package]]\nname = "bitflags"\nversion = "9.9.9"\n\n[[package]]\nname = "boladao"\nversion = "${cargoLock}"\n`,
  );
  return root;
}

describe("checkVersions", () => {
  it("accepts five manifests that agree", () => {
    const root = fakeRepo();
    try {
      expect(checkVersions(root)).toEqual({ version: "2.0.0", problems: [] });
    } finally {
      rmSync(root, { recursive: true, force: true });
    }
  });

  it("names every manifest that disagrees", () => {
    const root = fakeRepo({ cargo: "1.3.0", cargoLock: "1.3.0" });
    try {
      const { problems } = checkVersions(root);
      expect(problems.join("\n")).toContain("src-tauri/Cargo.toml");
      expect(problems.join("\n")).toContain("src-tauri/Cargo.lock");
    } finally {
      rmSync(root, { recursive: true, force: true });
    }
  });

  it("reads the package version, not a dependency version, from Cargo.toml", () => {
    const root = fakeRepo({ cargo: "2.0.0" });
    try {
      expect(checkVersions(root).problems).toEqual([]);
    } finally {
      rmSync(root, { recursive: true, force: true });
    }
  });

  it("checks the root entry of package-lock.json too", () => {
    const root = fakeRepo({ lockRoot: "1.3.0" });
    try {
      expect(checkVersions(root).problems.join("\n")).toContain("package-lock.json");
    } finally {
      rmSync(root, { recursive: true, force: true });
    }
  });

  it("refuses a tag that does not match the manifests", () => {
    const root = fakeRepo();
    try {
      expect(checkVersions(root, "v2.0.1").problems.join("\n")).toContain("v2.0.1");
      expect(checkVersions(root, "v2.0.0").problems).toEqual([]);
      expect(checkVersions(root, "2.0.0").problems).toEqual([]);
    } finally {
      rmSync(root, { recursive: true, force: true });
    }
  });

  it("refuses a pre-release version, which the updater never installs", () => {
    const root = fakeRepo({ pkg: "2.0.0-rc.1" });
    try {
      expect(checkVersions(root).problems.length).toBeGreaterThan(0);
    } finally {
      rmSync(root, { recursive: true, force: true });
    }
  });

  it("agrees on the real repository", () => {
    expect(checkVersions(repoRoot).problems).toEqual([]);
  });
});

describe("update-manifest.mjs", () => {
  const script = join(repoRoot, "scripts", "update-manifest.mjs");
  const asset = "Boladao-macos.app.tar.gz";
  const version = JSON.parse(readFileSync(join(repoRoot, "package.json"), "utf8")).version;

  it("refuses a tag above the version the binary was built with", () => {
    const dir = mkdtempSync(join(tmpdir(), "boladao-manifest-"));
    try {
      writeFileSync(join(dir, `${asset}.sig`), "assinatura\n");
      const out = join(dir, "latest-macos.json");
      const run = spawnSync(process.execPath, [script, "v99.0.0", asset, join(dir, `${asset}.sig`), out], { encoding: "utf8" });
      expect(run.status).not.toBe(0);
      expect(existsSync(out)).toBe(false);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  it("writes the manifest when the tag matches", () => {
    const dir = mkdtempSync(join(tmpdir(), "boladao-manifest-"));
    try {
      writeFileSync(join(dir, `${asset}.sig`), "assinatura\n");
      const out = join(dir, "latest-macos.json");
      const run = spawnSync(process.execPath, [script, `v${version}`, asset, join(dir, `${asset}.sig`), out], { encoding: "utf8" });
      expect(run.status).toBe(0);
      const manifest = JSON.parse(readFileSync(out, "utf8"));
      expect(manifest.version).toBe(version);
      expect(manifest.signature).toBe("assinatura");
      expect(manifest.url).toBe(`https://github.com/aekasota/BOLADAO/releases/download/v${version}/${asset}`);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });
});

describe("checkEngines", () => {
  function engines(installed) {
    const root = mkdtempSync(join(tmpdir(), "boladao-engines-"));
    const manifest = {};
    for (const [key, version] of Object.entries({ ytdlp: "2026.12.12", deno: "2.9.8", ffmpeg: "9.0.2" })) {
      manifest[key] = { version, sha256: "x" };
      if (installed[key] !== undefined) {
        mkdirSync(join(root, "vendor", "bin", key), { recursive: true });
        // fetch-binaries.ps1 writes some of these with a BOM.
        writeFileSync(join(root, "vendor", "bin", key, ".version"), installed[key]);
      }
    }
    mkdirSync(join(root, "vendor"), { recursive: true });
    writeFileSync(join(root, "vendor", "manifest.json"), JSON.stringify(manifest));
    return root;
  }

  it("accepts engines that match the manifest, with or without a BOM", () => {
    const root = engines({ ytdlp: "2026.12.12\n", deno: "\uFEFF2.9.8", ffmpeg: "\uFEFF9.0.2\r\n" });
    try {
      expect(checkEngines(root)).toEqual([]);
    } finally {
      rmSync(root, { recursive: true, force: true });
    }
  });

  it("names a stale engine and a missing one", () => {
    const root = engines({ ytdlp: "2026.10.26", deno: "2.9.8" });
    try {
      const problems = checkEngines(root).join("\n");
      expect(problems).toContain("ytdlp");
      expect(problems).toContain("2026.10.26");
      expect(problems).toContain("ffmpeg");
    } finally {
      rmSync(root, { recursive: true, force: true });
    }
  });

  // The CI runs the frontend tests before it fetches the engines.
  it.skipIf(!existsSync(join(repoRoot, "vendor", "bin", "ytdlp")))("agrees on the real repository", () => {
    expect(checkEngines(repoRoot)).toEqual([]);
  });
});
