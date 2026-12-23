import { describe, expect, it } from "vitest";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { checkBudget, DESKTOP_ENTRY_MAX_KB, DESKTOP_JS_MAX_KB, MOBILE_JS_MAX_KB } from "./build-budget.mjs";

/** A vite output folder: index.html loading `entry`, plus the given assets and their sizes. */
function output(root, name, { entry, assets }) {
  const dir = join(root, name);
  mkdirSync(join(dir, "assets"), { recursive: true });
  if (entry) {
    writeFileSync(
      join(dir, "index.html"),
      `<!doctype html><html><head><script type="module" crossorigin src="/assets/${entry}"></script></head></html>`,
    );
  }
  for (const [file, bytes] of Object.entries(assets)) writeFileSync(join(dir, "assets", file), "x".repeat(bytes));
  return dir;
}

function withBuilds(desktop, mobile, test) {
  const root = mkdtempSync(join(tmpdir(), "boladao-budget-"));
  try {
    return test(output(root, "build-web", desktop), output(root, "build-mobile", mobile));
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
}

describe("checkBudget", () => {
  it("passes builds under both ceilings", () => {
    withBuilds(
      // A lazy chunk bigger than the entry does not count against the entry's ceiling.
      { entry: "index-a1.js", assets: { "index-a1.js": DESKTOP_ENTRY_MAX_KB * 1000 - 10_000, "Studio-b2.js": 480_000, "index-c3.css": 900_000 } },
      { entry: "index-d4.js", assets: { "index-d4.js": 300_000, "Choices-e5.js": 120_000 } },
      (web, mobile) => expect(checkBudget(web, mobile).problems).toEqual([]),
    );
  });

  it("fails when the desktop entry chunk passes its ceiling", () => {
    withBuilds(
      { entry: "index-a1.js", assets: { "index-a1.js": DESKTOP_ENTRY_MAX_KB * 1000 + 1, "index-z9.js": 10 } },
      { entry: "index-d4.js", assets: { "index-d4.js": 1_000 } },
      (web, mobile) => {
        const problems = checkBudget(web, mobile).problems.join("\n");
        expect(problems).toContain("index-a1.js");
        expect(problems).toContain(`${DESKTOP_ENTRY_MAX_KB} kB`);
      },
    );
  });

  it("fails when a lazy desktop chunk passes the ceiling of any desktop JS", () => {
    withBuilds(
      { entry: "index-a1.js", assets: { "index-a1.js": 1_000, "Studio-b2.js": DESKTOP_JS_MAX_KB * 1000 + 1 } },
      { entry: "index-d4.js", assets: { "index-d4.js": 1_000 } },
      (web, mobile) => {
        const problems = checkBudget(web, mobile).problems.join("\n");
        expect(problems).toContain("Studio-b2.js");
        expect(problems).toContain(`${DESKTOP_JS_MAX_KB} kB`);
      },
    );
  });

  it("fails when any JS of the phone page passes its ceiling", () => {
    withBuilds(
      { entry: "index-a1.js", assets: { "index-a1.js": 1_000 } },
      { entry: "index-d4.js", assets: { "index-d4.js": 1_000, "Choices-e5.js": MOBILE_JS_MAX_KB * 1000 + 1 } },
      (web, mobile) => expect(checkBudget(web, mobile).problems.join("\n")).toContain("Choices-e5.js"),
    );
  });

  it("fails without a build to measure, instead of passing in silence", () => {
    withBuilds(
      { entry: null, assets: {} },
      { entry: null, assets: {} },
      (web, mobile) => {
        expect(checkBudget(web, mobile).problems.length).toBe(2);
        expect(checkBudget(join(web, "nao-existe"), join(mobile, "nao-existe")).problems.length).toBe(2);
      },
    );
  });
});
