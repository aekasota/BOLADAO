import { describe, expect, it } from "vitest";
import { spawnSync } from "node:child_process";
import { copyFileSync, mkdirSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { blockedFiles } from "./publish-check.mjs";

describe("blockedFiles", () => {
  it("lets the public files through", () => {
    expect(
      blockedFiles([
        "README.md",
        "LICENSE",
        "docs/CELULAR.md",
        "docs/NOTAS-2.0.0.md",
        "docs/NOTAS-2.1.0.md",
        "docs/NOTAS-2.1.1.md",
        "docs/arquitetura-claro.svg",
        "docs/arquitetura-escuro.svg",
        "docs/screenshots/baixar.png",
        "docs/screenshots/escuro/fila.png",
        ".github/ISSUE_TEMPLATE/bug_report.md",
        ".github/workflows/ci.yml",
        "scripts/build-budget.mjs",
        "scripts/build-budget.test.mjs",
        "scripts/fetch-binaries.py",
        "src-tauri/src/updater/mod.rs",
        "src/app/App.tsx",
      ]),
    ).toEqual([]);
  });

  it("blocks every internal document in docs/", () => {
    const internal = [
      "docs/AUDITORIA-SEGURANCA-2.0.0.md",
      "docs/AUDITORIA-TECNICA-V1.3.md",
      "docs/PLANO-2.0.0.md",
      "docs/ESPEC-2.0.0.md",
      "docs/PREVIA-10.md",
      "docs/PROMPT-MESTRE-BOLADAO.md",
      "docs/DESEMPENHO-2.0.0.md",
      "docs/QA-INSTALACAO-2.0.0.md",
      "docs/REVISAO-TEXTOS-2.0.0.md",
      "docs/NATAL-2.0.0.md",
      "docs/commit-2.0.0.txt",
      "docs/commit-2.1.0.txt",
      // Nothing new is public by default, nor something next to the screenshots.
      "docs/NOVO.md",
      "docs/arquitetura.svg",
      "docs/screenshots.md",
      "docs/CELULAR.md.bak",
    ];
    expect(blockedFiles(internal).map((b) => b.file)).toEqual(internal);
  });

  it("blocks the QA scripts, Python bytecode and scratch files", () => {
    const blocked = [
      "scripts/qa-preview.py",
      "scripts/qa-instalacao.ps1",
      "scripts/qa-profile-ipc.mjs",
      "scripts/prepare-speech-test.ps1",
      "scripts/__pycache__/qa-update.cpython-314.pyc",
      "src/x.pyc",
      "scratchpad/notas.md",
      "src-tauri/scratchpad/a.rs",
      "instalador/latest.json",
      "dist/Boladao.exe",
    ];
    const found = blockedFiles(blocked);
    expect(found.map((b) => b.file)).toEqual(blocked);
    expect(found.every((b) => b.reason.length > 0)).toBe(true);
  });

  it("compares by path segment, not by text", () => {
    // Windows separators from a hand-made list, and names that only look alike.
    expect(blockedFiles(["docs\\PLANO-2.0.0.md"]).length).toBe(1);
    expect(blockedFiles(["src/qa-helper.ts", "scripts/build-qa.mjs", "src/docs/PLANO.md"])).toEqual([]);
  });
});

describe("publish-check outside a git repository", () => {
  it("says so in one message instead of a stack trace", () => {
    const dir = mkdtempSync(join(tmpdir(), "boladao-publish-"));
    try {
      mkdirSync(join(dir, "scripts"));
      copyFileSync(join(dirname(fileURLToPath(import.meta.url)), "publish-check.mjs"), join(dir, "scripts", "publish-check.mjs"));
      // Git must not climb out of the temp folder into a repository above it.
      const env = { ...process.env, GIT_CEILING_DIRECTORIES: dirname(dir) };
      const run = spawnSync(process.execPath, [join(dir, "scripts", "publish-check.mjs")], { encoding: "utf8", env });
      expect(run.status).not.toBe(0);
      expect(run.stderr).toContain("repositório git");
      expect(run.stderr).not.toMatch(/^\s+at /m);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });
});
