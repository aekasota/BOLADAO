/**
 * A path that fits its box, cut in the middle: the start, the last folder and the file name stay
 * ("C:\Users\Teste\…\Nils Frahm\Says.mp4"). Folders go first, then the last folder; only then is
 * the name itself cut, keeping its end and extension. `fits` measures a candidate with the real
 * font.
 */
export function middlePath(path: string, fits: (text: string) => boolean): string {
  if (fits(path)) return path;
  const sep = path.includes("\\") ? "\\" : "/";
  const root = /^[\\/]*/.exec(path)![0];
  const segs = path.slice(root.length).split(/[\\/]/);
  const n = segs.length;
  // A network path keeps its server and share ("\\nas\share").
  const minHead = root.length >= 2 ? 2 : 1;
  for (const tail of [2, 1]) {
    for (let head = n - tail - 1; head >= minHead; head--) {
      const text = root + segs.slice(0, head).join(sep) + sep + "…" + sep + segs.slice(n - tail).join(sep);
      if (fits(text)) return text;
    }
  }
  const name = segs[n - 1] ?? path;
  if (n > 1 && fits("…" + sep + name)) return "…" + sep + name;
  return middleName(name, fits);
}

/** The name alone, cut in the middle, its extension always kept. */
function middleName(name: string, fits: (text: string) => boolean): string {
  const ext = /\.[^.]{1,8}$/.exec(name)?.[0] ?? "";
  const cut = (keep: number) => {
    const end = Math.min(name.length, Math.max(ext.length + 2, Math.floor(keep / 2)));
    const start = Math.max(0, keep - end);
    return name.slice(0, start) + "…" + name.slice(name.length - end);
  };
  if (fits(name)) return name;
  let lo = 0,
    hi = name.length - 1;
  while (lo < hi) {
    const mid = Math.ceil((lo + hi) / 2);
    if (fits(cut(mid))) lo = mid;
    else hi = mid - 1;
  }
  return fits(cut(lo)) ? cut(lo) : "…" + ext;
}
