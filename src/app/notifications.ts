import type { Job } from "../lib/ipc";

export const kinds = [
  "download",
  "convert",
  "failure",
  "request",
  "received",
  "connected",
  "disconnected",
  "newItems",
  "space",
  "update",
] as const;
export type Kind = (typeof kinds)[number];
export interface Notice {
  kind: Kind;
  at: number;
  ref?: string;
  read: boolean;
  n: number;
  /** The phone, for phone notices: "Celular da Ana conectou". */
  name?: string;
}
export const maxAge = 30 * 86400000;
export function restore(raw: string | null, now = Date.now()): Notice[] {
  try {
    const list = JSON.parse(raw || "[]");
    if (!Array.isArray(list)) return [];
    return list
      .filter(
        (x) =>
          x &&
          kinds.includes(x.kind) &&
          Number.isSafeInteger(x.at) &&
          x.at > now - maxAge &&
          x.at <= now + 60000,
      )
      .slice(0, 200)
      .map((x) => ({
        kind: x.kind,
        at: x.at,
        read: x.read === true,
        n: Number.isSafeInteger(x.n) && x.n > 0 ? x.n : 1,
        ref: typeof x.ref === "string" && /^[a-f\d-]{36}$/i.test(x.ref) ? x.ref : undefined,
        ...(typeof x.name === "string" && x.name.trim() ? { name: x.name.trim().slice(0, 80) } : {}),
      }));
  } catch {
    return [];
  }
}
export function addNotice(list: Notice[], entry: Notice) {
  if (
    entry.kind === "newItems" &&
    entry.ref &&
    list.some((v) => v.kind === "newItems" && v.ref === entry.ref)
  )
    return list;
  const group = entry.kind === "download" || entry.kind === "convert";
  const at = group
    ? list.findIndex((x) => x.kind === entry.kind && !x.read && Math.abs(entry.at - x.at) < 15000)
    : -1;
  const next = at < 0 ? entry : { ...entry, n: list[at].n + entry.n };
  const history = list.filter((x, i) => i !== at && x.at > entry.at - maxAge);
  if (group && entry.ref) {
    for (const [index, x] of history.entries()) {
      if (x.kind === "failure" && x.ref === entry.ref && !x.read) history[index] = { ...x, read: true };
    }
  }
  return [next, ...history].slice(0, 200);
}
export function shouldShowNews(last: string | null, current: string, seen: string | null) {
  if (!last || seen === current) return false;
  const parse = (s: string) => s.split(".").map(Number);
  const l = parse(last),
    r = parse(current);
  if (![l, r].every((a) => a.length === 3 && a.every(Number.isSafeInteger))) return false;
  const i = r.findIndex((n, i) => n !== l[i]);
  return i >= 0 && r[i] > l[i];
}

/** `app_versions`: the backend records the last version that ran, 1.3.0 included. */
export interface AppVersions {
  current: string;
  previous: string | null;
  first_run: boolean;
}
/**
 * The news screen is due after an upgrade, or when an earlier run marked it as pending and it was
 * never opened. A new profile has nothing to compare and sees no news. `news` is the version the
 * screen talks about: a release that only fixes things keeps the old one and does not reopen it.
 */
export function newsDue(v: AppVersions, seen: string | null, pending: string | null, news = v.current) {
  if (seen === news) return false;
  if (pending === news) return true;
  return !v.first_run && shouldShowNews(v.previous, news, seen);
}

/** After this wait, active jobs or a phone session no longer hold the news back. */
export const NEWS_WAIT = 5 * 60000;
/** After this, the app stops trying for this run; the mark in the command chip stays. */
export const NEWS_GIVE_UP = 30 * 60000;
export function newsMoment(
  now: { hidden: boolean; dialog: boolean; busy: boolean },
  waited: number,
): "show" | "wait" | "stop" {
  if (waited >= NEWS_GIVE_UP) return "stop";
  if (now.hidden || now.dialog) return "wait";
  return now.busy && waited < NEWS_WAIT ? "wait" : "show";
}

type JobRow = Pick<Job, "id" | "state" | "attempts" | "finished_at" | "created_at" | "local">;
/**
 * Turns queue changes into notices. On the very first sync of a profile (`fresh`, for example the
 * first run after updating from 1.3.0), the queue that already finished is history: it is listed,
 * but as read, so the bell does not light up for old work.
 */
export function importJobs(
  jobs: JobRow[],
  seen: Map<string, string>,
  initial: boolean,
  fresh: boolean,
  now = Date.now(),
) {
  const state = new Map<string, string>(),
    entries: Notice[] = [];
  for (const j of jobs) {
    const status = j.state + ":" + j.attempts;
    state.set(j.id, status);
    if ((j.state !== "done" && j.state !== "failed") || seen.get(j.id) === status) continue;
    if (initial && !fresh && !seen.has(j.id)) continue;
    const at = initial ? Date.parse(j.finished_at || j.created_at) : now;
    if (!Number.isFinite(at) || at < now - maxAge) continue;
    entries.push({
      kind: j.state === "failed" ? "failure" : j.local ? "convert" : "download",
      at,
      ref: j.id,
      n: 1,
      read: initial,
    });
  }
  return { state, entries };
}
