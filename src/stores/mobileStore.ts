import { create } from "zustand";
import type { MobileStatus, PhoneSession } from "../lib/ipc";

/** Live status of the phone server (`mobile:status`), replaced whole on every update. */
export const useMobile = create<MobileStatus>(() => ({}));

const NONE: PhoneSession[] = [];

/** The connected phones, oldest first. The same array while the status stays the same (a stable selector). */
export function connectedPhones(status: MobileStatus): PhoneSession[] {
  return status.phones ?? NONE;
}

/** The live session `device`, while that phone is connected. */
export function phoneBySession(status: MobileStatus, device?: string | null): PhoneSession | undefined {
  return device ? status.phones?.find((p) => p.device === device) : undefined;
}

export function isOnline(status: MobileStatus, device?: string | null): boolean {
  return !!phoneBySession(status, device);
}

/** The phone a "Send to phone" goes to without asking: the only one connected. */
export function onlyPhone(status: MobileStatus): PhoneSession | undefined {
  const phones = connectedPhones(status);
  return phones.length === 1 ? phones[0] : undefined;
}

/** Requests waiting on the computer for this phone: download reviews, a link to check, uploads to accept. */
export function pendingRequests(phone: PhoneSession): number {
  return (
    (phone.reviews?.length ?? 0) +
    (phone.linkReview ? 1 : 0) +
    (phone.exchange?.batches ?? []).filter((b) => !b.approved && b.files.some((f) => !f.done && !f.canceled)).length
  );
}

let chosen: string | undefined;
/** The phone picked last (a destination, a send menu, the command palette), so the next choice starts on it. */
export function rememberPhone(device: string) {
  chosen = device;
}
/** The phone picked last, while it is connected: an explicit choice, never a guess. */
export function chosenPhone(status: MobileStatus, last: string | undefined = chosen): PhoneSession | undefined {
  return phoneBySession(status, last);
}
/** Where an offer to send starts: the phone picked last, while connected; otherwise the newest connection. */
export function preferredPhone(status: MobileStatus, last: string | undefined = chosen): PhoneSession | undefined {
  const phones = connectedPhones(status);
  return chosenPhone(status, last) ?? phones[phones.length - 1];
}

/** A session as the computer last saw it: its name and its conversation, once identified. */
export interface SessionInfo {
  name: string;
  phone: string | null;
}
const info = (p: PhoneSession): SessionInfo => ({ name: p.name, phone: p.phone ?? null });
// Every session seen in this window, kept after it ends: the notice that a destination went back
// to the computer still names its phone.
const seen = new Map<string, SessionInfo>();
useMobile.subscribe((s) => {
  for (const p of connectedPhones(s)) seen.set(p.device, info(p));
});
export function knownSession(device: string): SessionInfo | undefined {
  return seen.get(device);
}
/** A destination lost with its phone stays lost until a new session of the same conversation connects. */
export function stillLost(status: MobileStatus, lost?: SessionInfo): SessionInfo | undefined {
  return lost && !(lost.phone && connectedPhones(status).some((p) => p.phone === lost.phone)) ? lost : undefined;
}

export type ChipState = "closed" | "waiting" | "online" | "away" | "sending";
export interface ChipSummary {
  state: ChipState;
  phones: PhoneSession[];
  /** Connected phones that are away (page closed or in the background). */
  away: number;
  /** Connected phones receiving a file from the computer now. */
  receiving: number;
  requests: number;
  /** Pairing blocked after wrong codes, with no phone connected. */
  locked: boolean;
}

/** What the status-bar chip shows, for any number of phones. All away reads as away; one is enough to be online. */
export function chipSummary(status: MobileStatus): ChipSummary {
  const phones = connectedPhones(status);
  const active = status.active ?? [];
  const away = phones.filter((p) => p.away).length;
  const receiving = phones.filter((p) => active.some((a) => a.device === p.device)).length;
  const state: ChipState = active.length
    ? "sending"
    : !status.url
      ? "closed"
      : !phones.length
        ? "waiting"
        : away === phones.length
          ? "away"
          : "online";
  return {
    state,
    phones,
    away,
    receiving,
    requests: phones.reduce((n, p) => n + pendingRequests(p), 0),
    locked: !phones.length && !!status.invite?.locked,
  };
}

/** The chip texts of one language (`Messages["phones"]`). */
export interface ChipText {
  chipClosed: string;
  chipWaiting: string;
  chipSending: string;
  chipOne: (name: string) => string;
  chipOneAway: (name: string) => string;
  chipMany: (n: number) => string;
  chipAway: (n: number) => string;
  chipReceiving: (n: number) => string;
  chipRequests: (n: number) => string;
}

/** Tooltip and accessible name of the chip: one phone by its name, two or more by their number. */
export function chipLabel(s: ChipSummary, t: ChipText): string {
  const one = s.phones.length === 1 ? s.phones[0] : undefined;
  const base =
    s.state === "closed"
      ? t.chipClosed
      : s.state === "waiting"
        ? t.chipWaiting
        : one
          ? s.state === "sending"
            ? t.chipSending
            : s.state === "away"
              ? t.chipOneAway(one.name)
              : t.chipOne(one.name)
          : s.phones.length
            ? t.chipMany(s.phones.length) +
              (s.receiving ? t.chipReceiving(s.receiving) : "") +
              (s.away ? t.chipAway(s.away) : "")
            : t.chipSending;
  return base + (s.requests ? t.chipRequests(s.requests) : "");
}

/** How long a new session may go without its conversation before it is told by the name it came with. */
export const SESSION_GRACE = 1500;
/** What the connection notices already told, carried from one status to the next. */
export interface SessionWatch {
  /** A status with the server open was seen: the phones in it were already connected before. */
  ready: boolean;
  /** Sessions told as connected, with their last name and conversation. */
  told: Record<string, SessionInfo>;
  /** New sessions still without a conversation, since when (ms). */
  waiting: Record<string, number>;
  /** Told sessions that ended while a waiting one could be the same phone pairing again, since when. */
  leaving: Record<string, SessionInfo & { at: number }>;
}
export const NEW_WATCH: SessionWatch = { ready: false, told: {}, waiting: {}, leaving: {} };

/**
 * "Celular da Ana conectou" and "… desconectou", each once per session and with the conversation's
 * name. A new session is told once it is identified (the server may show it first with the name of
 * its browser), or after `SESSION_GRACE` if it never is. A conversation that goes on in a new
 * session (the same browser pairing again) says nothing, and an ended session waits while a new
 * one without a conversation could be it. A closed server and the first status seen say nothing.
 * `next`: in how many ms to look again with the same status, while something waits.
 */
export function sessionNotices(watch: SessionWatch, status: MobileStatus, now: number) {
  const connected: SessionInfo[] = [];
  const disconnected: SessionInfo[] = [];
  const live = connectedPhones(status);
  if (!status.url || !watch.ready)
    return {
      watch: status.url
        ? { ...NEW_WATCH, ready: true, told: Object.fromEntries(live.map((p) => [p.device, info(p)])) }
        : { ...NEW_WATCH, ready: watch.ready },
      connected,
      disconnected,
      next: undefined,
    };
  const told = { ...watch.told };
  const waiting: Record<string, number> = {};
  const leaving = { ...watch.leaving };
  const continues = (phone: string | null) => !!phone && live.some((p) => p.phone === phone);
  // Conversations already told as connected (live, just ended or ending): a new session of one goes on with it.
  const known = new Set([...Object.values(watch.told), ...Object.values(watch.leaving)].map((i) => i.phone));
  for (const [device, was] of Object.entries(watch.told)) {
    if (live.some((p) => p.device === device)) continue;
    delete told[device];
    if (!continues(was.phone)) leaving[device] = { ...was, at: now };
  }
  for (const p of live) {
    if (told[p.device]) told[p.device] = info(p);
    else if (p.phone) {
      told[p.device] = info(p);
      if (!known.has(p.phone)) connected.push(info(p));
    } else {
      const since = watch.waiting[p.device] ?? now;
      if (now - since < SESSION_GRACE) waiting[p.device] = since;
      else {
        told[p.device] = info(p);
        connected.push(info(p));
      }
    }
  }
  const unsure = Object.keys(waiting).length > 0;
  for (const [device, was] of Object.entries(leaving)) {
    if (continues(was.phone)) delete leaving[device];
    else if (!unsure || now - was.at >= SESSION_GRACE) {
      delete leaving[device];
      disconnected.push({ name: was.name, phone: was.phone });
    }
  }
  const due = [...Object.values(waiting), ...Object.values(leaving).map((l) => l.at)].map((t) => t + SESSION_GRACE - now);
  return {
    watch: { ready: true, told, waiting, leaving },
    connected,
    disconnected,
    next: due.length ? Math.max(0, Math.min(...due)) : undefined,
  };
}
