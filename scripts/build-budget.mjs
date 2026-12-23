// Size ceilings of the shipped JavaScript, checked after the frontend build (npm run build).
// The desktop entry chunk is what loads before the first screen, and no other desktop chunk may
// pass DESKTOP_JS_MAX_KB; the phone page loads over Wi-Fi, so none of its scripts may grow past
// its ceiling.
// Usage: node scripts/build-budget.mjs [desktop build, default build-web] [phone build, default build-mobile]
import { existsSync, readdirSync, readFileSync, statSync } from "node:fs";
import { basename, dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

// 400 kB since patches P13, P14 and P16 (it was 440 kB before them).
export const DESKTOP_ENTRY_MAX_KB = 400;
/** Any desktop script, lazy chunks included. */
export const DESKTOP_JS_MAX_KB = 500;
export const MOBILE_JS_MAX_KB = 310;
// The same kB as Vite's build report: 1000 bytes, before compression.
const KB = 1000;

/** The script index.html loads as the module entry, as a path inside `dir`. */
function entryScript(dir) {
  const html = join(dir, "index.html");
  if (!existsSync(html)) return null;
  const src = readFileSync(html, "utf8").match(/<script\b[^>]*\btype="module"[^>]*\bsrc="([^"]+\.js)"/)?.[1];
  return src ? join(dir, src.replace(/^\.?\//, "")) : null;
}

function jsFiles(dir) {
  if (!existsSync(dir)) return [];
  return readdirSync(dir, { withFileTypes: true }).flatMap((e) => {
    const path = join(dir, e.name);
    if (e.isDirectory()) return jsFiles(path);
    return e.name.endsWith(".js") ? [path] : [];
  });
}

const kb = (bytes) => `${(bytes / KB).toFixed(1)} kB`;

/** Sizes measured and the ceilings passed (empty `problems` when the build is within budget). */
export function checkBudget(
  desktopDir,
  mobileDir,
  desktopMaxKb = DESKTOP_ENTRY_MAX_KB,
  mobileMaxKb = MOBILE_JS_MAX_KB,
  desktopAnyMaxKb = DESKTOP_JS_MAX_KB,
) {
  const lines = [];
  const problems = [];

  const entry = entryScript(desktopDir);
  if (!entry || !existsSync(entry)) {
    problems.push(`${desktopDir}: o index.html não aponta para um chunk inicial (rode o build do front antes)`);
  } else {
    const bytes = statSync(entry).size;
    lines.push(`desktop, chunk inicial ${basename(entry)}: ${kb(bytes)} (teto ${desktopMaxKb} kB)`);
    if (bytes > desktopMaxKb * KB) {
      problems.push(`${basename(entry)} tem ${kb(bytes)}, acima do teto de ${desktopMaxKb} kB do chunk inicial do desktop`);
    }
  }

  const desktopScripts = jsFiles(desktopDir).map((file) => ({ file, bytes: statSync(file).size }));
  if (desktopScripts.length) {
    const largest = desktopScripts.reduce((a, b) => (b.bytes > a.bytes ? b : a));
    lines.push(`desktop, maior JS ${basename(largest.file)}: ${kb(largest.bytes)} (teto ${desktopAnyMaxKb} kB)`);
    for (const { file, bytes } of desktopScripts) {
      if (bytes > desktopAnyMaxKb * KB) {
        problems.push(`${basename(file)} tem ${kb(bytes)}, acima do teto de ${desktopAnyMaxKb} kB dos JS do desktop`);
      }
    }
  }

  const scripts = jsFiles(mobileDir).map((file) => ({ file, bytes: statSync(file).size }));
  if (!scripts.length) {
    problems.push(`${mobileDir}: nenhum JS da página do celular (rode o build do front antes)`);
  } else {
    const largest = scripts.reduce((a, b) => (b.bytes > a.bytes ? b : a));
    lines.push(`celular, maior JS ${basename(largest.file)}: ${kb(largest.bytes)} (teto ${mobileMaxKb} kB)`);
    for (const { file, bytes } of scripts) {
      if (bytes > mobileMaxKb * KB) {
        problems.push(`${basename(file)} tem ${kb(bytes)}, acima do teto de ${mobileMaxKb} kB dos JS do celular`);
      }
    }
  }
  return { lines, problems };
}

if (process.argv[1] && fileURLToPath(import.meta.url) === resolve(process.argv[1])) {
  const root = join(dirname(fileURLToPath(import.meta.url)), "..");
  const [desktop = join(root, "build-web"), mobile = join(root, "build-mobile")] = process.argv.slice(2);
  const { lines, problems } = checkBudget(resolve(desktop), resolve(mobile));
  for (const line of lines) console.log(line);
  if (problems.length) {
    console.error(`Teto de tamanho estourado:\n  ${problems.join("\n  ")}`);
    process.exit(1);
  }
  console.log("Tamanhos dentro do teto.");
}
