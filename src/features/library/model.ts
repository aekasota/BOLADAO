// Pure rules of the Library list, kept apart from the component so they are tested on their own.
import type { LibraryEntry } from "../../lib/ipc";

type Mark = { marked: Set<string>; anchor: string };

/**
 * Click or Space toggles one item and makes it the anchor; Shift adds every available item
 * between the anchor and this one. Missing files are never selected.
 */
export function mark(marked: Set<string>, entries: LibraryEntry[], anchor: string, item: LibraryEntry, range: boolean): Mark {
  if (!item.file_exists) return { marked, anchor };
  const first = range ? entries.findIndex((e) => e.id === anchor) : -1;
  if (first >= 0) {
    const last = entries.indexOf(item);
    const next = new Set(marked);
    for (const e of entries.slice(Math.min(first, last), Math.max(first, last) + 1)) if (e.file_exists) next.add(e.id);
    return { marked: next, anchor };
  }
  const next = new Set(marked);
  if (next.has(item.id)) next.delete(item.id);
  else next.add(item.id);
  return { marked: next, anchor: item.id };
}

/** The list after `page`, its first page read again: what is new comes on top and the rest stays, however far it was scrolled. */
export function withLatest(entries: LibraryEntry[], page: LibraryEntry[]): LibraryEntry[] {
  const latest = new Map(page.map((e) => [e.id, e]));
  const kept = entries.map((e) => {
    const now = latest.get(e.id);
    latest.delete(e.id);
    return now ?? e;
  });
  return [...latest.values(), ...kept];
}

/** Channel and platform, only when present and without saying the same name twice. */
export function originParts(entry: LibraryEntry): string[] {
  const channel = entry.channel_or_artist?.trim() ?? "";
  const platform = entry.platform_name?.trim() ?? "";
  const parts = channel ? [channel] : [];
  if (platform && platform.toLocaleLowerCase() !== channel.toLocaleLowerCase()) parts.push(platform);
  return parts;
}

const DAY = 86_400_000;
export function isFresh(entry: LibraryEntry, opened: Set<string>, now = Date.now()): boolean {
  return !opened.has(entry.id) && now - Date.parse(entry.created_at) < DAY;
}

/** The list of opened items, most recent first, as kept in localStorage. */
export function touchOpened(list: string[], id: string): string[] {
  return [id, ...list.filter((x) => x !== id)].slice(0, 500);
}

export type ListState = "loading" | "error" | "empty" | "none" | "list";
export function listState(s: { loaded: boolean; error: string; count: number; filtered: boolean }): ListState {
  if (s.count > 0) return "list";
  if (!s.loaded) return "loading";
  if (s.error) return "error";
  return s.filtered ? "none" : "empty";
}
