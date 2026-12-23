// Every file that carries the app version must say the same thing. A manifest that announces a
// version above the binary's makes the updater reinstall the same build in a loop.
// Usage: node scripts/build-check-versions.mjs [--engines] [tag or version that must match, e.g. v2.0.0]
// --engines also checks that the engines in vendor/bin are the versions of vendor/manifest.json.
import { readFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

// Same rule as the updater: plain MAJOR.MINOR.PATCH, no pre-release suffix.
const PLAIN = /^\d+\.\d+\.\d+$/;

function read(root, file) {
  return readFileSync(join(root, file), "utf8");
}

function cargoPackageVersion(text) {
  const section = text.split(/^\[/m).find((part) => part.startsWith("package]"));
  return section?.match(/^version\s*=\s*"([^"]+)"/m)?.[1];
}

function cargoLockVersion(text) {
  return text.match(/\[\[package\]\]\r?\nname = "boladao"\r?\nversion = "([^"]+)"/)?.[1];
}

export function readVersions(root) {
  const lock = JSON.parse(read(root, "package-lock.json"));
  return [
    { file: "package.json", version: JSON.parse(read(root, "package.json")).version },
    { file: "package-lock.json", version: lock.version },
    { file: 'package-lock.json (packages[""])', version: lock.packages?.[""]?.version },
    { file: "src-tauri/Cargo.toml", version: cargoPackageVersion(read(root, "src-tauri/Cargo.toml")) },
    { file: "src-tauri/Cargo.lock", version: cargoLockVersion(read(root, "src-tauri/Cargo.lock")) },
    { file: "src-tauri/tauri.conf.json", version: JSON.parse(read(root, "src-tauri/tauri.conf.json")).version },
  ];
}

export function checkVersions(root, expected) {
  const found = readVersions(root);
  const version = found[0].version;
  const problems = [];
  for (const { file, version: v } of found) {
    if (v !== version) problems.push(`${file}: ${v ?? "sem versão"} (package.json diz ${version})`);
  }
  if (!PLAIN.test(version ?? "")) {
    problems.push(`package.json: ${version ?? "sem versão"} não é MAJOR.MINOR.PATCH; o atualizador recusa pré-release`);
  }
  if (expected !== undefined && expected.replace(/^v/, "") !== version) {
    problems.push(`a tag ${expected} não bate com a versão ${version} dos manifestos`);
  }
  return { version, problems };
}

// Windows keeps its engines in vendor/bin, described by vendor/manifest.json
// (scripts/fetch-binaries.ps1). The build embeds them, so each `.version` must be the manifest's.
export function checkEngines(root) {
  const manifest = JSON.parse(read(root, "vendor/manifest.json"));
  const problems = [];
  for (const [key, entry] of Object.entries(manifest)) {
    let installed;
    try {
      installed = read(root, `vendor/bin/${key}/.version`).replace(/^\uFEFF/, "").trim();
    } catch {
      problems.push(`vendor/bin/${key}: motor ausente (manifesto pede ${entry.version})`);
      continue;
    }
    if (installed !== entry.version) {
      problems.push(`vendor/bin/${key}: ${installed}, mas o manifesto pede ${entry.version}`);
    }
  }
  return problems;
}

if (process.argv[1] && fileURLToPath(import.meta.url) === resolve(process.argv[1])) {
  const root = join(dirname(fileURLToPath(import.meta.url)), "..");
  const args = process.argv.slice(2);
  const withEngines = args.includes("--engines");
  const { version, problems } = checkVersions(root, args.find((a) => a !== "--engines"));
  if (withEngines) problems.push(...checkEngines(root));
  if (problems.length) {
    console.error(`Versões diferentes:\n  ${problems.join("\n  ")}`);
    process.exit(1);
  }
  console.log(`Versões conferidas: ${version}${withEngines ? " (motores conferidos)" : ""}`);
}
