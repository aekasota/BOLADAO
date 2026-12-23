// Writes the update manifest of one package (latest-linux-x86_64.json, latest-linux-aarch64.json,
// latest-macos.json) in the same format as the Windows latest.json made by
// scripts/build-installer.ps1. The package has to be next to its signature: an installed app takes
// whatever a valid manifest points to, so the wrong architecture would replace it for good.
// Usage: node scripts/update-manifest.mjs <tag> <asset name> <signature file> <output>
import { closeSync, openSync, readFileSync, readSync, writeFileSync } from "node:fs";
import { basename, dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { checkVersions } from "./build-check-versions.mjs";

// The one package each manifest may announce. `machine` is e_machine in the ELF header.
const PACKAGES = {
  "latest-linux-x86_64.json": { asset: "Boladao-linux-x86_64.AppImage", machine: 0x3e },
  "latest-linux-aarch64.json": { asset: "Boladao-linux-aarch64.AppImage", machine: 0xb7 },
  "latest-macos.json": { asset: "Boladao-macos.app.tar.gz" },
};
const MACHINES = { 0x3e: "x86_64", 0xb7: "aarch64" };

/** CPU a 64-bit little-endian ELF file was built for (e_machine), or null when it is not one. */
export function elfMachine(path) {
  const head = Buffer.alloc(20);
  const fd = openSync(path, "r");
  try {
    readSync(fd, head, 0, head.length, 0);
  } finally {
    closeSync(fd);
  }
  const elf64 = head.subarray(0, 6).equals(Buffer.from([0x7f, 0x45, 0x4c, 0x46, 2, 1]));
  return elf64 ? head.readUInt16LE(18) : null;
}

/** Reasons why `output` may not announce `asset`, signed in `sigFile` (empty when it may). */
export function packageProblems(output, asset, sigFile) {
  const name = basename(output);
  const expected = PACKAGES[name];
  if (!expected) return [`${name} não é um manifesto conhecido (${Object.keys(PACKAGES).join(", ")})`];
  if (asset !== expected.asset) return [`${name} anuncia ${expected.asset}, não ${asset}`];
  if (basename(sigFile) !== `${asset}.sig`) return [`a assinatura de ${asset} é ${asset}.sig, não ${basename(sigFile)}`];
  if (!expected.machine) return [];
  let machine;
  try {
    machine = elfMachine(sigFile.slice(0, -".sig".length));
  } catch (e) {
    return [`${asset} não está ao lado da assinatura: ${e.message}`];
  }
  if (machine === expected.machine) return [];
  const found = machine === null ? "não é um executável ELF de 64 bits" : `é de ${MACHINES[machine] ?? `outra arquitetura (${machine})`}`;
  return [`${asset} ${found}; ${name} pede ${MACHINES[expected.machine]}`];
}

/** The manifest of `asset` in the release `tag`. */
export function buildManifest({ version, tag, asset, signature, now = new Date() }) {
  return {
    version,
    notes: `https://github.com/aekasota/BOLADAO/releases/tag/${tag}`,
    pub_date: now.toISOString().replace(/\.\d{3}Z$/, "Z"),
    url: `https://github.com/aekasota/BOLADAO/releases/download/${tag}/${asset}`,
    signature: signature.trim(),
  };
}

if (process.argv[1] && fileURLToPath(import.meta.url) === resolve(process.argv[1])) {
  const [tag, asset, sigFile, output] = process.argv.slice(2);
  if (!tag || !asset || !sigFile || !output) {
    console.error("Uso: node scripts/update-manifest.mjs <tag> <asset> <arquivo .sig> <saída>");
    process.exit(2);
  }
  // The manifest may only announce the version the binary was built with.
  const { version, problems } = checkVersions(join(dirname(fileURLToPath(import.meta.url)), ".."), tag);
  problems.push(...packageProblems(output, asset, sigFile));
  if (problems.length) {
    console.error(`Manifesto não gerado:\n  ${problems.join("\n  ")}`);
    process.exit(1);
  }
  const manifest = buildManifest({ version, tag, asset, signature: readFileSync(sigFile, "utf8") });
  // UTF-8 without BOM: the app's JSON reader does not take a BOM.
  writeFileSync(output, JSON.stringify(manifest, null, 2));
  console.log(`${output}: ${version}`);
}
