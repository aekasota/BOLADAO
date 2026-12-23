import { Asset, Cut, full } from "./model";

// This identifier is only for matching selections, never for granting file access.
// A fresh inspection and a new playback lease are required on every open.
export function sources(parts: Cut[]) {
  const unique = new Map<string, Asset>();
  for (const part of parts) unique.set(part.asset.path, part.asset);
  return [...unique.values()].sort((a, b) => (a.path < b.path ? -1 : a.path > b.path ? 1 : 0));
}
export async function draftId(assets: Asset[]) {
  const raw = JSON.stringify(assets.map((a) => [a.path, a.modified, a.size, a.duration]));
  const hash = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(raw));
  return Array.from(new Uint8Array(hash), (b) => b.toString(16).padStart(2, "0")).join("");
}
export function marks(parts: Cut[], assets: Asset[]) {
  return parts.map(({ asset, start, end }) => [
    assets.findIndex((a) => a.path === asset.path),
    Math.round(start * 1e6),
    Math.round(end * 1e6),
  ]);
}
export function applyMarks(input: unknown, assets: Asset[]): Cut[] | null {
  if (!Array.isArray(input) || !input.length || input.length > 64) return null;
  const result: Cut[] = [];
  for (const row of input) {
    if (!Array.isArray(row) || row.length !== 3 || !row.every(Number.isSafeInteger)) return null;
    const [key, from, to] = row;
    const asset = assets[key];
    if (!asset || from < 0 || from >= to || to > Math.round(asset.duration * 1e6)) return null;
    result.push({ ...full(asset), start: from / 1e6, end: Math.min(to / 1e6, asset.duration) });
  }
  return result;
}
const key = "boladao.cut-marks.1";
type Row = { id: string; at: number; cuts: number[][] };
export function readDrafts(): Row[] {
  let list: unknown;
  try {
    list = JSON.parse(localStorage.getItem(key) || "[]");
  } catch {
    return [];
  }
  return Array.isArray(list)
    ? list
        .filter(
          (x) =>
            x &&
            typeof x.id === "string" &&
            /^[a-f0-9]{64}$/.test(x.id) &&
            Number.isSafeInteger(x.at) &&
            Array.isArray(x.cuts),
        )
        .slice(0, 24)
    : [];
}
/** Link editor drafts, one key per source, capped like the file marks. */
export const LINK_DRAFTS = 24;
const linkPrefix = "boladao.link.1.";
const linkIndex = linkPrefix + "index";
type Drafts = Pick<Storage, "getItem" | "setItem" | "removeItem" | "key" | "length">;
/** Saves (or, without rows, forgets) a link draft and drops the oldest past the cap. */
export function keepLinkDraft(storage: Drafts, key: string, rows?: unknown[]) {
  let order: string[] = [];
  try {
    const saved = JSON.parse(storage.getItem(linkIndex) || "[]");
    if (Array.isArray(saved)) order = saved.filter((k) => typeof k === "string" && k.startsWith(linkPrefix));
  } catch {
    /* A broken index is rebuilt from the keys. */
  }
  // Drafts saved before the index existed count as the oldest.
  for (let i = 0; i < storage.length; i++) {
    const k = storage.key(i);
    if (k && k !== linkIndex && k.startsWith(linkPrefix) && !order.includes(k)) order.push(k);
  }
  order = order.filter((k) => k !== key && k !== linkIndex);
  if (rows) {
    storage.setItem(key, JSON.stringify(rows));
    order.unshift(key);
  } else storage.removeItem(key);
  for (const old of order.slice(LINK_DRAFTS)) storage.removeItem(old);
  storage.setItem(linkIndex, JSON.stringify(order.slice(0, LINK_DRAFTS)));
}
export function writeDraft(id: string, cuts?: number[][]) {
  const list = readDrafts().filter((x) => x.id !== id);
  if (cuts) list.unshift({ id, at: Date.now(), cuts });
  localStorage.setItem(key, JSON.stringify(list.slice(0, 24)));
}
