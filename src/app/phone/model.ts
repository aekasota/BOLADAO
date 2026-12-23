// Pure rules of the Phones panel: sessions, times, grouping and the timeline.
import type { ConversationPage, MobileStatus, PhoneEvent, PhoneSession } from "../../lib/ipc";
import { formatDate, formatTime, LOCALE, type Lang } from "../../i18n";

const DAY = 86400000;
const NEAR = 5 * 60000;

export type Presence = "online" | "away" | "offline";
export function presence(online: boolean, away?: boolean): Presence {
  return !online ? "offline" : away ? "away" : "online";
}

// ─── Sessions ────────────────────────────────────────────────────────────────────
// Up to `limit` phones are connected at once, each isolated as if it were the only one.
// A conversation reads everything live (presence, cards, transfers) from its own session.

type Live = Pick<MobileStatus, "phones" | "active">;

/** The live session of a conversation: the phone connected as `id` right now, if any. */
export function sessionOf(status: Pick<MobileStatus, "phones">, id?: string | null): PhoneSession | undefined {
  return id ? status.phones?.find((p) => p.phone === id) : undefined;
}
/** Transfers from this computer to the phone of `session`. */
export function transfersOf(status: Pick<MobileStatus, "active">, session?: PhoneSession) {
  return session ? (status.active ?? []).filter((a) => a.device === session.device) : [];
}
/** Batches from the phone that were approved and are still arriving. */
function receiving(session?: PhoneSession) {
  return session?.exchange?.batches.filter((b) => b.approved && b.files.some((f) => !f.done && !f.canceled)).length ?? 0;
}
/** Transfers that disconnecting this phone would interrupt. */
export function inFlight(status: Live, session?: PhoneSession) {
  return transfersOf(status, session).length + receiving(session);
}
/** Transfers that closing the connection (every phone) would interrupt. */
export function allInFlight(status: Live) {
  return (status.active?.length ?? 0) + (status.phones ?? []).reduce((n, p) => n + receiving(p), 0);
}

/** What a conversation row shows beside the name: the presence, or the transfer under way. */
export type Activity = Presence | "sending" | "receiving";
export function activityOf(status: Live, id: string): Activity {
  const session = sessionOf(status, id);
  if (!session) return "offline";
  if (session.away) return "away";
  if (transfersOf(status, session).length) return "sending";
  if (receiving(session)) return "receiving";
  return "online";
}

/** Something from this phone waits for the computer: a download request, a link or files. */
export function waitingOn(session?: PhoneSession) {
  return (
    !!session &&
    (session.reviews.length > 0 || !!session.linkReview || !!session.exchange?.batches.some((b) => !b.approved))
  );
}

/**
 * Where the panel opens without an explicit target: the oldest phone with something
 * waiting, on that item. Nothing waiting: the List.
 */
export function landing(status: Pick<MobileStatus, "phones">): { id?: string; ref?: string } {
  for (const p of status.phones ?? []) {
    if (!p.phone) continue;
    const ref =
      p.reviews[0]?.id ??
      p.linkReview?.id ??
      p.exchange?.batches.find((b) => !b.approved && b.files.some((f) => !f.done && !f.canceled))?.request.id;
    if (ref) return { id: p.phone, ref };
  }
  return {};
}

/**
 * The phone that paired since `before` (the session ids when Pairing opened): a session id
 * that was not there. Ids, not a count: one phone leaving while another joins keeps the count.
 */
export function newcomer(before: readonly string[], phones: PhoneSession[] | undefined) {
  return phones?.find((p) => !before.includes(p.device));
}

/**
 * Whether one more phone can pair:
 * - "closed": the connection is closed;
 * - "first": no phone yet, the List shows the invite;
 * - "open": at least one connected and room for another ("Connect another phone");
 * - "full": `limit` phones connected; the server shows no invite.
 */
export function pairing(status: Pick<MobileStatus, "url" | "phones" | "limit" | "invite">) {
  if (!status.url) return "closed" as const;
  const n = status.phones?.length ?? 0;
  if (!n) return "first" as const;
  const full = status.limit ? n >= status.limit : !status.invite;
  return full ? ("full" as const) : ("open" as const);
}

function startOfDay(ms: number) {
  const d = new Date(ms);
  return new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();
}
/** Whole calendar days between two instants, in local time. */
export function daysBetween(ms: number, now: number) {
  return Math.round((startOfDay(now) - startOfDay(ms)) / DAY);
}
const weekday = new Map<string, Intl.DateTimeFormat>();
function format(lang: Lang, options: Intl.DateTimeFormatOptions) {
  const key = lang + JSON.stringify(options);
  let f = weekday.get(key);
  if (!f) weekday.set(key, (f = new Intl.DateTimeFormat(LOCALE[lang], options)));
  return f;
}

/** Time of a conversation row: "14:05" today, "Ontem", the weekday up to six days, then the date. */
export function listTime(ms: number, lang: Lang, now: number, yesterday: string) {
  const days = daysBetween(ms, now);
  if (days <= 0) return formatTime(ms, lang);
  if (days === 1) return yesterday;
  if (days <= 6) return format(lang, { weekday: "short" }).format(ms);
  return formatDate(ms, lang, now);
}

/** Day separator: "Hoje", "Ontem", "seg., 14 de dez.", "21 de dez. de 2025". */
export function dayLabel(ms: number, lang: Lang, now: number, labels: { today: string; yesterday: string }) {
  const days = daysBetween(ms, now);
  if (days <= 0) return labels.today;
  if (days === 1) return labels.yesterday;
  if (new Date(ms).getFullYear() !== new Date(now).getFullYear()) return formatDate(ms, lang, now);
  return format(lang, { weekday: "short", day: "numeric", month: "short" }).format(ms);
}

export type Item =
  | { type: "day"; key: string; label: string }
  | { type: "unread"; key: string }
  | { type: "text"; key: string; event: PhoneEvent; tail: boolean; near: boolean }
  | { type: "card"; key: string; kind: PhoneEvent["kind"]; direction: PhoneEvent["direction"]; ref: string | null; events: PhoneEvent[]; near: boolean };

/** Pages arrive newest first; the timeline wants them oldest first, without repeats. */
export function mergeEvents(current: PhoneEvent[], incoming: PhoneEvent[]) {
  const byId = new Map(current.map((e) => [e.id, e]));
  for (const e of incoming) byId.set(e.id, e);
  return [...byId.values()].sort((a, b) => a.at - b.at || (a.id < b.id ? -1 : a.id > b.id ? 1 : 0));
}

const groupable = (e?: PhoneEvent) => !!e && e.kind !== "text" && e.ref !== null;
const sameCard = (a: PhoneEvent, b: PhoneEvent) =>
  a.kind === b.kind && a.direction === b.direction && a.ref !== null && a.ref === b.ref;
const newer = (a: PhoneEvent, b: PhoneEvent) => a.at > b.at || (a.at === b.at && a.id > b.id);
/**
 * Pages of a conversation, newest first, from `start`.
 * - With `until`, it goes on until that event is covered again, so a refresh renews every
 *   page on screen instead of only the newest.
 * - Then, while the oldest event loaded is a card, it completes that card (a batch of 200
 *   files is 200 events across pages) and stops as soon as the card ends. A different card
 *   that starts at the bottom is left out whole, with the cursor right after the last event
 *   kept (the server's "at:id"), so the oldest card on screen is never cut and no load walks
 *   through card after card.
 * - `limit` caps the pages of one call.
 */
export async function collectPages(
  fetch: (cursor?: string | null) => Promise<ConversationPage>,
  until?: PhoneEvent,
  limit = 40,
  start: string | null = null,
): Promise<ConversationPage> {
  let events: PhoneEvent[] = [];
  let next: string | null = start;
  let card: PhoneEvent | undefined;
  for (let n = 0; n < limit; n++) {
    const page = await fetch(next);
    events = events.concat(page.events);
    next = page.next;
    const oldest = events[events.length - 1];
    if (!next || !oldest) break;
    if (until && newer(oldest, until)) continue;
    if (!groupable(oldest)) break;
    if (card && !sameCard(card, oldest)) {
      let cut = events.length;
      while (cut > 0 && sameCard(oldest, events[cut - 1])) cut--;
      if (cut > 0) {
        events = events.slice(0, cut);
        const last = events[cut - 1];
        next = `${last.at}:${last.id}`;
      }
      break;
    }
    card = oldest;
  }
  return { events, next };
}

/**
 * The conversation as rows: day separators, the "Unread" divider before the oldest
 * unread item from the phone, text bubbles and cards. Consecutive events with the same
 * kind, direction and ref make one card (a batch of files, for instance).
 */
export function timeline(
  events: PhoneEvent[],
  unread: number,
  lang: Lang,
  now: number,
  labels: { today: string; yesterday: string },
): Item[] {
  type Row = Extract<Item, { type: "text" | "card" }>;
  const rows: Row[] = [];
  for (const e of events) {
    const last = rows[rows.length - 1];
    if (
      e.kind !== "text" &&
      last?.type === "card" &&
      last.kind === e.kind &&
      last.direction === e.direction &&
      e.ref !== null &&
      last.ref === e.ref
    ) {
      last.events.push(e);
      continue;
    }
    rows.push(
      e.kind === "text"
        ? { type: "text", key: e.id, event: e, tail: true, near: false }
        : { type: "card", key: e.id, kind: e.kind, direction: e.direction, ref: e.ref, events: [e], near: false },
    );
  }
  const at = (r: Row) => (r.type === "text" ? r.event.at : r.events[0].at);
  const end = (r: Row) => (r.type === "text" ? r.event.at : r.events[r.events.length - 1].at);
  const side = (r: Row) => (r.type === "text" ? r.event.direction : r.direction);
  // The oldest of the last `unread` events from the phone.
  let unreadFrom = -1;
  if (unread > 0) {
    let left = unread;
    for (let i = rows.length - 1; i >= 0 && left > 0; i--) {
      const r = rows[i];
      const incoming = (r.type === "text" ? [r.event] : r.events).filter((e) => e.direction === "in").length;
      if (incoming) {
        left -= incoming;
        unreadFrom = i;
      }
    }
  }
  const items: Item[] = [];
  let day = Number.NaN;
  for (let i = 0; i < rows.length; i++) {
    const r = rows[i];
    const today = startOfDay(at(r));
    const newDay = today !== day;
    if (newDay) {
      day = today;
      items.push({ type: "day", key: "day:" + today, label: dayLabel(at(r), lang, now, labels) });
    }
    if (i === unreadFrom) items.push({ type: "unread", key: "unread" });
    const prev = rows[i - 1];
    r.near = !newDay && i !== unreadFrom && !!prev && side(prev) === side(r) && at(r) - end(prev) < NEAR;
    const next = rows[i + 1];
    if (r.type === "text")
      r.tail = !(
        next?.type === "text" &&
        next.event.direction === r.event.direction &&
        next.event.at - r.event.at < NEAR &&
        startOfDay(next.event.at) === today &&
        i + 1 !== unreadFrom
      );
    items.push(r);
  }
  return items;
}

/** Base and extension of a file name; an extension longer than 7 characters is not one. */
export function splitName(name: string): [string, string] {
  const dot = name.lastIndexOf(".");
  const ext = dot > 0 && name.length - dot <= 8 ? name.slice(dot) : "";
  return [name.slice(0, name.length - ext.length), ext];
}
/** File name cut in the middle, keeping the extension: "relatório-fin…l.pdf" (plain-text uses). */
export function middle(name: string, max = 34) {
  if (name.length <= max) return name;
  const dot = name.lastIndexOf(".");
  const ext = dot > 0 && name.length - dot <= 8 ? name.slice(dot) : "";
  const keep = max - ext.length - 1;
  const head = Math.ceil(keep * 0.6);
  return name.slice(0, head) + "…" + name.slice(name.length - ext.length - (keep - head), name.length - ext.length) + ext;
}

/**
 * The invite address as shown: no scheme, the port always whole. A zero-width
 * space before ":port" is the only place it may break; copying uses the full url.
 */
export function displayAddress(url: string) {
  const bare = url.replace(/^[a-z]+:\/\//i, "").replace(/\/+$/, "");
  return bare.replace(/:(\d+)$/, "\u200b:$1");
}
/** The last two folders of a path: "Downloads › Boladao - Recebidos". */
export function shortPath(path: string) {
  return path.split(/[\\/]/).filter(Boolean).slice(-2).join(" › ");
}

/**
 * What the invite card shows. A locked invite (too many wrong codes) has no PIN
 * and no QR: reading them must never throw, or the whole window goes blank.
 */
export function inviteView(invite?: { pin: string | null; matrix: string[] | null; locked?: boolean } | null) {
  if (invite?.locked) return { state: "locked" as const, pin: "", matrix: null };
  return {
    state: invite?.pin ? ("ready" as const) : ("loading" as const),
    pin: invite?.pin ? invite.pin.replace(/(...)/, "$1 ") : "",
    matrix: invite?.matrix ?? null,
  };
}
