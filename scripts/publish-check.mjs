// Run before every `git commit` of a release: refuses staged files that must not go public.
//   git add … && npm run publish-check   (or: node scripts/publish-check.mjs)
// It only reads `git diff --cached` (nothing changes) and exits with 1 when something staged is
// internal: the documents in docs/ other than the public ones (audits with exploit proofs, plans,
// specs, previews, the draft commit message), the QA scripts, which run on the owner's machine and
// were never public, Python bytecode, scratch files and build outputs. Unstage them with
// `git restore --staged <file>` and run it again.
import { execFileSync } from "node:child_process";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

/** The only public files inside docs/ (besides docs/screenshots/**). */
export const PUBLIC_DOCS = [
  "docs/CELULAR.md",
  "docs/NOTAS-2.0.0.md",
  "docs/NOTAS-2.1.0.md",
  "docs/NOTAS-2.1.1.md",
  "docs/arquitetura-claro.svg",
  "docs/arquitetura-escuro.svg",
];

/** Why `file` (a repository path) must not be committed, or null when it may. */
function reason(file) {
  const parts = file.split(/[\\/]/).filter(Boolean);
  const path = parts.join("/");
  const name = parts.at(-1) ?? "";
  if (parts[0] === "docs") {
    if (parts[1] === "screenshots" && parts.length > 2) return null;
    if (PUBLIC_DOCS.includes(path)) return null;
    return "documento interno de docs/ (só CELULAR, NOTAS, o desenho da arquitetura e screenshots são públicos)";
  }
  if (parts.includes("__pycache__") || name.endsWith(".pyc")) return "bytecode do Python";
  if (parts.some((p) => p.toLowerCase().includes("scratchpad"))) return "arquivo de rascunho";
  if (parts[0] === "scripts" && (name.startsWith("qa-") || name === "prepare-speech-test.ps1")) {
    return "roteiro de QA interno (usa a máquina e o perfil do dono)";
  }
  if (parts[0] === "instalador" || parts[0] === "dist") return "artefato de build (vai pela release, não pelo Git)";
  return null;
}

/** The staged files that must not go public, each with the reason. */
export function blockedFiles(files) {
  return files.map((file) => ({ file, reason: reason(file) })).filter((b) => b.reason);
}

if (process.argv[1] && fileURLToPath(import.meta.url) === resolve(process.argv[1])) {
  const root = join(dirname(fileURLToPath(import.meta.url)), "..");
  // Added, copied, modified or renamed: removing an internal file from the repository is fine.
  let listed;
  try {
    listed = execFileSync(
      "git",
      ["-c", "core.quotepath=false", "diff", "--cached", "--name-only", "--diff-filter=ACMR", "-z"],
      { cwd: root, encoding: "utf8", stdio: ["ignore", "pipe", "pipe"] },
    );
  } catch {
    console.error(`publish-check: ${root} não é um repositório git (ou o git não está instalado). Rode dentro do repositório do Boladão.`);
    process.exit(2);
  }
  const staged = listed.split("\0").filter(Boolean);
  const blocked = blockedFiles(staged);
  if (blocked.length) {
    console.error(`Não publique estes arquivos (git restore --staged <arquivo>):`);
    for (const { file, reason } of blocked) console.error(`  ${file}: ${reason}`);
    process.exit(1);
  }
  console.log(`${staged.length} arquivo(s) staged, nenhum interno.`);
}
