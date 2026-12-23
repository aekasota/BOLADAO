// Before a candidate is built, keeps the release it replaces: instalador\ is ignored by Git, so its
// installer, signature and latest.json are the only local copy of what was last published, and
// the update and rollback rehearsals start from it.
// Usage: node scripts/build-keep-previous.mjs <installer folder> <version being built>
import { copyFileSync, existsSync, mkdirSync, readFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const FILES = ["Boladao-Instalador.exe", "Boladao-Instalador.exe.sig", "latest.json", "SHA256SUMS.txt"];

/** Copies the release in `dir` to `dir/v<its version>` unless it is `building` or already kept.
 * Returns the folder it filled, or null when there was nothing to keep. */
export function keepPreviousRelease(dir, building) {
  const manifest = join(dir, "latest.json");
  if (!existsSync(manifest)) return null;
  const version = JSON.parse(readFileSync(manifest, "utf8").replace(/^\uFEFF/, "")).version;
  if (version === building) return null;
  // The version names a folder: nothing but a plain release gets that far.
  if (typeof version !== "string" || !/^\d+\.\d+\.\d+$/.test(version)) {
    throw new Error(`versão do latest.json inválida: ${version}`);
  }
  const kept = join(dir, `v${version}`);
  mkdirSync(kept, { recursive: true });
  for (const file of FILES) {
    if (existsSync(join(dir, file)) && !existsSync(join(kept, file))) {
      copyFileSync(join(dir, file), join(kept, file));
    }
  }
  return kept;
}

if (process.argv[1] && fileURLToPath(import.meta.url) === resolve(process.argv[1])) {
  const [dir, building] = process.argv.slice(2);
  if (!dir || !building) {
    console.error("Uso: node scripts/build-keep-previous.mjs <pasta do instalador> <versão em build>");
    process.exit(2);
  }
  const kept = keepPreviousRelease(resolve(dir), building);
  console.log(kept ? `Versão anterior guardada em ${kept}` : "Nada a guardar da versão anterior");
}
