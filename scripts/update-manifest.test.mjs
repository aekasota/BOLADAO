import { afterAll, describe, expect, it } from "vitest";
import { spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { buildManifest, elfMachine, packageProblems } from "./update-manifest.mjs";

const repoRoot = join(dirname(fileURLToPath(import.meta.url)), "..");
const version = JSON.parse(readFileSync(join(repoRoot, "package.json"), "utf8")).version;
const dir = mkdtempSync(join(tmpdir(), "boladao-manifesto-"));
afterAll(() => rmSync(dir, { recursive: true, force: true }));

const X86_64 = 0x3e;
const AARCH64 = 0xb7;

/** An ELF header for `machine` (or other bytes) under the asset's name, with a signature beside it. */
function packageFile(asset, machine) {
  const head = Buffer.alloc(64);
  if (machine) {
    Buffer.from([0x7f, 0x45, 0x4c, 0x46, 2, 1]).copy(head);
    head.writeUInt16LE(machine, 18);
  }
  writeFileSync(join(dir, asset), head);
  writeFileSync(join(dir, `${asset}.sig`), "assinatura\n");
  return join(dir, `${asset}.sig`);
}

describe("packageProblems", () => {
  it("accepts each package in its own manifest", () => {
    const x86 = packageFile("Boladao-linux-x86_64.AppImage", X86_64);
    const arm = packageFile("Boladao-linux-aarch64.AppImage", AARCH64);
    const mac = packageFile("Boladao-macos.app.tar.gz");
    expect(packageProblems("out/latest-linux-x86_64.json", "Boladao-linux-x86_64.AppImage", x86)).toEqual([]);
    expect(packageProblems("out/latest-linux-aarch64.json", "Boladao-linux-aarch64.AppImage", arm)).toEqual([]);
    expect(packageProblems("out/latest-macos.json", "Boladao-macos.app.tar.gz", mac)).toEqual([]);
  });

  it("refuses the package of the other architecture by its name", () => {
    const x86 = packageFile("Boladao-linux-x86_64.AppImage", X86_64);
    const arm = packageFile("Boladao-linux-aarch64.AppImage", AARCH64);
    expect(packageProblems("latest-linux-aarch64.json", "Boladao-linux-x86_64.AppImage", x86)).toHaveLength(1);
    expect(packageProblems("latest-linux-x86_64.json", "Boladao-linux-aarch64.AppImage", arm)).toHaveLength(1);
  });

  it("refuses the other architecture under the right name", () => {
    const swapped = packageFile("Boladao-linux-aarch64.AppImage", X86_64);
    const [problem] = packageProblems("latest-linux-aarch64.json", "Boladao-linux-aarch64.AppImage", swapped);
    expect(problem).toMatch(/é de x86_64; latest-linux-aarch64\.json pede aarch64/);
  });

  it("refuses a file that is not an executable, a missing package and another file's signature", () => {
    const asset = "Boladao-linux-x86_64.AppImage";
    expect(packageProblems("latest-linux-x86_64.json", asset, packageFile(asset))[0]).toMatch(/não é um executável/);
    const lone = join(dir, "vazia", `${asset}.sig`);
    expect(packageProblems("latest-linux-x86_64.json", asset, lone)[0]).toMatch(/não está ao lado/);
    const other = packageFile("Boladao-linux-aarch64.AppImage", AARCH64);
    expect(packageProblems("latest-linux-x86_64.json", asset, other)[0]).toMatch(/a assinatura de/);
  });

  it("refuses a manifest name the apps never ask for", () => {
    const sig = packageFile("Boladao-linux-x86_64.AppImage", X86_64);
    expect(packageProblems("latest-linux-arm64.json", "Boladao-linux-x86_64.AppImage", sig)[0]).toMatch(/não é um manifesto/);
  });
});

describe("elfMachine", () => {
  it("reads the architecture of a 64-bit ELF header only", () => {
    packageFile("a", AARCH64);
    expect(elfMachine(join(dir, "a"))).toBe(AARCH64);
    writeFileSync(join(dir, "b"), "MZ");
    expect(elfMachine(join(dir, "b"))).toBeNull();
  });
});

describe("the command", () => {
  const script = join(repoRoot, "scripts", "update-manifest.mjs");
  const run = (...args) => spawnSync(process.execPath, [script, ...args], { encoding: "utf8" });

  it("writes the ARM64 manifest in the format of the others", () => {
    const asset = "Boladao-linux-aarch64.AppImage";
    const sig = packageFile(asset, AARCH64);
    const output = join(dir, "latest-linux-aarch64.json");
    const done = run(`v${version}`, asset, sig, output);
    expect(done.stderr).toBe("");
    expect(done.status).toBe(0);
    const written = readFileSync(output);
    expect(written[0]).toBe("{".charCodeAt(0));
    const manifest = JSON.parse(written);
    expect(manifest).toEqual(
      buildManifest({ version, tag: `v${version}`, asset, signature: "assinatura", now: new Date(manifest.pub_date) }),
    );
    expect(manifest.url).toBe(`https://github.com/aekasota/BOLADAO/releases/download/v${version}/${asset}`);
  });

  it("writes nothing when the tag or the architecture is wrong", () => {
    const asset = "Boladao-linux-x86_64.AppImage";
    const output = join(dir, "latest-linux-x86_64.json");
    expect(run("v0.0.1", asset, packageFile(asset, X86_64), output).status).toBe(1);
    expect(run(`v${version}`, asset, packageFile(asset, AARCH64), output).status).toBe(1);
    expect(() => readFileSync(output)).toThrow();
  });
});
