import { describe, expect, it } from "vitest";
import type { PhoneEvent } from "../../lib/ipc";
import {
  activityOf,
  allInFlight,
  collectPages,
  displayAddress,
  dayLabel,
  inFlight,
  inviteView,
  landing,
  listTime,
  mergeEvents,
  middle,
  newcomer,
  pairing,
  presence,
  sessionOf,
  shortPath,
  splitName,
  timeline,
  transfersOf,
  waitingOn,
} from "./model";
import { actionError, historyError, phoneText } from "./text";
import type { ConversationPage, MobileStatus, PhoneSession } from "../../lib/ipc";
import type { Batch } from "../../mobile/Exchange";

/** A connected phone: session `s-<id>`, conversation `<id>` (`phone: null` keeps it unidentified). */
function session(id: string, p: Partial<PhoneSession> = {}): PhoneSession {
  return {
    device: "s-" + id,
    name: "Celular " + id,
    since: 0,
    away: false,
    count: 0,
    phone: id,
    reviews: [],
    linkReview: null,
    exchange: { batches: [] },
    ...p,
  };
}
const transfer = (id: string, phone: string) => ({ id, device: "s-" + phone, sent: 0, total: 10, speed: 0 });
function batch(id: string, approved: boolean, done = false): Batch {
  return {
    request: { id, items: [{ name: "a.jpg", size: 10 }], formats: [], cuts: [] },
    approved,
    files: [{ id: id + "-f", offset: 0, done }],
  };
}
const review = (id: string) => ({
  id, title: "t", format: "mp4", platform: "YouTube", destination: "phone", priority: false, unknown: false, count: 1,
});

const labels = { today: "Hoje", yesterday: "Ontem" };
const now = new Date(2026, 11, 21, 15, 0).getTime();
const at = (d: number, h: number, m = 0) => new Date(2026, 11, d, h, m).getTime();
let seq = 0;
function ev(p: Partial<PhoneEvent>): PhoneEvent {
  seq++;
  return {
    id: "e" + String(seq).padStart(3, "0"),
    device: "d",
    at: at(21, 14),
    direction: "in",
    kind: "text",
    title: "oi",
    size: null,
    path: null,
    state: "sent",
    ref: null,
    ...p,
  };
}

describe("phone panel times", () => {
  it("shows the hour today, Ontem, the weekday within six days and then the date", () => {
    expect(listTime(at(21, 14, 5), "pt", now, "Ontem")).toBe("14:05");
    expect(listTime(at(20, 9), "pt", now, "Ontem")).toBe("Ontem");
    expect(listTime(at(17, 9), "pt", now, "Ontem")).toMatch(/^qui/);
    expect(listTime(at(17, 9), "en", now, "Yesterday")).toBe("Thu");
    expect(listTime(at(10, 9), "pt", now, "Ontem")).toBe("10 de dez.");
    expect(listTime(new Date(2025, 11, 21).getTime(), "en", now, "Yesterday")).toBe("Dec 21, 2025");
  });
  it("labels day separators", () => {
    expect(dayLabel(at(21, 1), "pt", now, labels)).toBe("Hoje");
    expect(dayLabel(at(20, 23), "pt", now, labels)).toBe("Ontem");
    expect(dayLabel(at(14, 9), "pt", now, labels)).toBe("seg., 14 de dez.");
    expect(dayLabel(at(14, 9), "en", now, labels)).toBe("Mon, Dec 14");
    expect(dayLabel(new Date(2025, 11, 21).getTime(), "pt", now, labels)).toBe("21 de dez. de 2025");
  });
});

describe("phone panel timeline", () => {
  it("merges pages oldest first without repeats, keeping the newest state", () => {
    const a = ev({ at: 1, state: "pending" });
    const b = ev({ at: 2 });
    const merged = mergeEvents([b], [{ ...a, state: "received" }, b]);
    expect(merged.map((e) => e.id)).toEqual([a.id, b.id]);
    expect(merged[0].state).toBe("received");
  });
  it("groups a batch into one card and keeps texts apart", () => {
    const batch = "b1";
    const items = timeline(
      [
        ev({ kind: "file", ref: batch, at: at(21, 10) }),
        ev({ kind: "file", ref: batch, at: at(21, 10) }),
        ev({ kind: "text", at: at(21, 10, 1) }),
        ev({ kind: "text", at: at(21, 10, 2) }),
      ],
      0,
      "pt",
      now,
      labels,
    );
    expect(items.map((i) => i.type)).toEqual(["day", "card", "text", "text"]);
    const card = items[1];
    expect(card.type === "card" && card.events.length).toBe(2);
  });
  it("adds a separator per day and tails only the last bubble of a group", () => {
    const items = timeline(
      [
        ev({ at: at(20, 22) }),
        ev({ at: at(21, 9) }),
        ev({ at: at(21, 9, 1) }),
        ev({ at: at(21, 9, 2), direction: "out" }),
        ev({ at: at(21, 9, 30), direction: "out" }),
      ],
      0,
      "pt",
      now,
      labels,
    );
    const shape = items.map((i) =>
      i.type === "day" ? i.label : i.type === "text" ? `${i.event.direction}${i.near ? "~" : ""}${i.tail ? "!" : ""}` : i.type,
    );
    expect(shape).toEqual(["Ontem", "in!", "Hoje", "in", "in~!", "out!", "out!"]);
  });
  it("puts the unread divider before the oldest unread item from the phone", () => {
    const items = timeline(
      [ev({ at: at(21, 9) }), ev({ at: at(21, 9, 1), direction: "out" }), ev({ at: at(21, 9, 2) }), ev({ at: at(21, 9, 3) })],
      2,
      "pt",
      now,
      labels,
    );
    const types = items.map((i) => i.type);
    expect(types).toEqual(["day", "text", "text", "unread", "text", "text"]);
  });
});

describe("phone panel helpers", () => {
  it("names the presence without relying on color", () => {
    expect(presence(true, false)).toBe("online");
    expect(presence(true, true)).toBe("away");
    expect(presence(false, true)).toBe("offline");
  });
  it("cuts long names in the middle and keeps the extension", () => {
    expect(middle("curto.mp3")).toBe("curto.mp3");
    const cut = middle("um nome de arquivo muito comprido demais para caber.flac", 24);
    expect(cut.length).toBe(24);
    expect(cut.endsWith(".flac")).toBe(true);
    expect(cut).toContain("…");
  });
  it("shows the last two folders of a path", () => {
    expect(shortPath("C:\\Users\\leo\\Downloads\\Boladao - Recebidos")).toBe("Downloads › Boladao - Recebidos");
    expect(shortPath("/home/leo/Downloads/")).toBe("leo › Downloads");
  });
});

describe("several phones at once", () => {
  const ana = session("ana");
  const bia = session("bia", { away: true });
  const caio = session("caio", { exchange: { batches: [batch("up", true)] } });
  const live: MobileStatus = {
    url: "http://x",
    limit: 4,
    phones: [ana, bia, caio],
    active: [transfer("t1", "ana"), transfer("t2", "ana"), transfer("t3", "bia")],
  };

  it("finds each conversation's own session, never the first one", () => {
    expect(sessionOf(live, "bia")).toBe(bia);
    expect(sessionOf(live, "caio")).toBe(caio);
    expect(sessionOf(live, "zé")).toBeUndefined();
    expect(sessionOf(live, undefined)).toBeUndefined();
    // A session not yet tied to a conversation answers to none.
    expect(sessionOf({ phones: [session("x", { phone: null })] }, "x")).toBeUndefined();
    expect(sessionOf({}, "ana")).toBeUndefined();
  });

  it("gives each conversation its own presence and transfer", () => {
    expect(activityOf(live, "ana")).toBe("sending");
    // Away wins over its paused transfer.
    expect(activityOf(live, "bia")).toBe("away");
    expect(activityOf(live, "caio")).toBe("receiving");
    expect(activityOf(live, "zé")).toBe("offline");
    expect(activityOf({ phones: [ana] }, "ana")).toBe("online");
  });

  it("keeps transfers apart by session", () => {
    expect(transfersOf(live, ana).map((a) => a.id)).toEqual(["t1", "t2"]);
    expect(transfersOf(live, bia).map((a) => a.id)).toEqual(["t3"]);
    expect(transfersOf(live, caio)).toEqual([]);
    expect(transfersOf(live, undefined)).toEqual([]);
    // Disconnecting one phone interrupts only its own; closing the connection, all of them.
    expect(inFlight(live, ana)).toBe(2);
    expect(inFlight(live, caio)).toBe(1);
    expect(inFlight(live, undefined)).toBe(0);
    expect(allInFlight(live)).toBe(4);
    // A finished or a pending batch is not in flight.
    const idle = session("d", { exchange: { batches: [batch("a", true, true), batch("b", false)] } });
    expect(inFlight({ phones: [idle] }, idle)).toBe(0);
  });

  it("marks only the phones with something waiting", () => {
    expect(waitingOn(ana)).toBe(false);
    expect(waitingOn(caio)).toBe(false);
    expect(waitingOn(session("r", { reviews: [review("r1")] }))).toBe(true);
    expect(waitingOn(session("l", { linkReview: { id: "l1", host: "x" } }))).toBe(true);
    expect(waitingOn(session("f", { exchange: { batches: [batch("b", false)] } }))).toBe(true);
    expect(waitingOn(undefined)).toBe(false);
  });

  it("lands on the oldest phone with something waiting", () => {
    expect(landing(live)).toEqual({});
    expect(landing({})).toEqual({});
    const phones = [
      ana,
      session("u", { phone: null, reviews: [review("lost")] }),
      session("l", { linkReview: { id: "l1", host: "x" } }),
      session("r", { reviews: [review("r1")] }),
    ];
    expect(landing({ phones })).toEqual({ id: "l", ref: "l1" });
    expect(landing({ phones: [session("f", { exchange: { batches: [batch("b", false)] } })] })).toEqual({ id: "f", ref: "b" });
  });

  it("spots the phone that paired by its session id, not by the count", () => {
    const before = [ana.device, bia.device];
    expect(newcomer(before, [ana, bia])).toBeUndefined();
    // One left: nobody new.
    expect(newcomer(before, [ana])).toBeUndefined();
    expect(newcomer(before, undefined)).toBeUndefined();
    // One left and another joined: the count is the same, the newcomer is found.
    expect(newcomer(before, [ana, caio])).toBe(caio);
    expect(newcomer([], [ana])).toBe(ana);
  });

  it("offers another phone only while there is room", () => {
    const invite = { pin: "123456", matrix: null };
    expect(pairing({})).toBe("closed");
    expect(pairing({ url: "http://x", limit: 4, phones: [], invite })).toBe("first");
    expect(pairing({ url: "http://x", limit: 4, invite })).toBe("first");
    expect(pairing({ url: "http://x", limit: 4, phones: [ana], invite })).toBe("open");
    expect(pairing({ url: "http://x", limit: 4, phones: [ana, bia, caio], invite })).toBe("open");
    const four = [ana, bia, caio, session("d")];
    expect(pairing({ url: "http://x", limit: 4, phones: four })).toBe("full");
    // Without `limit`, the missing invite tells.
    expect(pairing({ url: "http://x", phones: [ana], invite })).toBe("open");
    expect(pairing({ url: "http://x", phones: four })).toBe("full");
  });
});

describe("invite card", () => {
  it("survives a locked invite without PIN or QR (wrong codes from the network)", () => {
    const locked = { pin: null, matrix: null, locked: true };
    expect(() => inviteView(locked)).not.toThrow();
    expect(inviteView(locked)).toEqual({ state: "locked", pin: "", matrix: null });
    expect(inviteView({ pin: null, matrix: null })).toEqual({ state: "loading", pin: "", matrix: null });
    expect(inviteView(undefined).state).toBe("loading");
    expect(inviteView({ pin: "482913", matrix: ["101"] })).toEqual({ state: "ready", pin: "482 913", matrix: ["101"] });
  });
});

/** A fake `phone_conversation`: newest first, 50 per page, cursor "at:id" like the server. */
function pages(all: PhoneEvent[]) {
  const sorted = [...all].sort((a, b) => b.at - a.at || (a.id < b.id ? 1 : -1));
  const calls: (string | null)[] = [];
  const fetch = async (cursor?: string | null): Promise<ConversationPage> => {
    calls.push(cursor ?? null);
    const start = cursor ? sorted.findIndex((e) => `${e.at}:${e.id}` === cursor) + 1 : 0;
    const events = sorted.slice(start, start + 50);
    const more = start + 50 < sorted.length;
    return { events, next: more ? `${events[events.length - 1].at}:${events[events.length - 1].id}` : null };
  };
  return { fetch, calls };
}
describe("conversation pages", () => {
  const batch = (n: number, ref: string, from: number) =>
    Array.from({ length: n }, (_, i) =>
      ev({ id: `${ref}-${String(i).padStart(3, "0")}`, kind: "file", ref, at: from, state: "received", size: 1000 }),
    );
  it("loads every event of a batch that spans more than one page", async () => {
    const older = Array.from({ length: 30 }, (_, i) => ev({ id: "t" + i, at: at(21, 8, i) }));
    const big = batch(120, "b120", at(21, 10));
    const newer = [ev({ id: "z1", at: at(21, 11) })];
    const { fetch } = pages([...older, ...big, ...newer]);
    const { events, next } = await collectPages(fetch);
    const items = timeline(mergeEvents([], events), 0, "pt", now, labels);
    const card = items.find((i) => i.type === "card");
    expect(card?.type === "card" && card.events.length).toBe(120);
    // It stops once the group is complete: the older texts stay for "load more".
    expect(next).not.toBeNull();
  });
  it("refreshes every page already on screen, not only the newest", async () => {
    const big = batch(120, "b", at(21, 10));
    const { fetch, calls } = pages(big);
    const first = await collectPages(fetch);
    const oldest = first.events[first.events.length - 1];
    calls.length = 0;
    const again = await collectPages(fetch, oldest);
    expect(again.events).toHaveLength(120);
    expect(calls.length).toBe(3);
  });
  it("stops at the start of the history and caps runaway loading", async () => {
    const { fetch } = pages(batch(10, "small", at(21, 9)));
    expect((await collectPages(fetch)).next).toBeNull();
    const huge = pages(batch(5000, "huge", at(21, 9)));
    const capped = await collectPages(huge.fetch, undefined, 4);
    expect(capped.events).toHaveLength(200);
  });
});

describe("desktop action errors", () => {
  it("maps each error code to its text, the session ones to the phone leaving", () => {
    expect(actionError("storage_full")).toBe("storage_full");
    expect(actionError("folder_denied")).toBe("folder_denied");
    expect(actionError("folder_missing")).toBe("folder_missing");
    expect(actionError("quota")).toBe("quota");
    expect(actionError("receipt_conflict")).toBe("receipt_conflict");
    expect(actionError("upload_lost")).toBe("upload_lost");
    expect(actionError("offline")).toBe("phoneGone");
    expect(actionError("session_expired")).toBe("phoneGone");
    expect(actionError("invalid")).toBe("unknownError");
    expect(actionError(new Error("x"))).toBe("unknownError");
    expect(phoneText("es")(actionError("session_expired"))).toContain("teléfono");
  });
});

describe("file names", () => {
  it("keeps the extension apart so it always shows", () => {
    expect(splitName("IMG_20261221_festa_de_fim_de_ano.jpg")).toEqual(["IMG_20261221_festa_de_fim_de_ano", ".jpg"]);
    expect(splitName("relatorio.final.pdf")).toEqual(["relatorio.final", ".pdf"]);
    expect(splitName("README")).toEqual(["README", ""]);
    expect(splitName(".bashrc")).toEqual([".bashrc", ""]);
    expect(splitName("arquivo.extensaolonga")).toEqual(["arquivo.extensaolonga", ""]);
  });
});

describe("invite address", () => {
  it("drops the scheme, keeps the port whole and may break only before it", () => {
    expect(displayAddress("http://192.168.0.10:51234")).toBe("192.168.0.10\u200b:51234");
    expect(displayAddress("http://10.0.0.5:8080/")).toBe("10.0.0.5\u200b:8080");
    expect(displayAddress("http://192.168.0.10")).toBe("192.168.0.10");
    expect(displayAddress("http://192.168.0.10:51234").replace("\u200b", "")).toContain(":51234");
  });
});

describe("page collection stops at the card it completes", () => {
  const card = (n: number, ref: string, from: number) =>
    Array.from({ length: n }, (_, i) =>
      ev({ id: `${ref}-${String(i).padStart(3, "0")}`, kind: "file", ref, at: from, state: "received" }),
    );
  it("leaves the next card whole for the next load instead of walking through it", async () => {
    const texts = Array.from({ length: 5 }, (_, i) => ev({ id: "x" + i, at: at(21, 8, i) }));
    const { fetch, calls } = pages([...texts, ...card(30, "A", at(21, 9)), ...card(70, "B", at(21, 10))]);
    const first = await collectPages(fetch);
    expect(first.events.every((e) => e.ref === "B")).toBe(true);
    expect(first.events).toHaveLength(70);
    expect(calls).toHaveLength(2);
    const older = await collectPages(fetch, undefined, 40, first.next);
    expect(older.events.filter((e) => e.ref === "A")).toHaveLength(30);
    expect(older.next).toBeNull();
  });
  it("loads two pages for ten cards of 60, not all of them", async () => {
    const all = Array.from({ length: 10 }, (_, k) => card(60, "C" + k, at(21, 1 + k))).flat();
    const { fetch, calls } = pages(all);
    const first = await collectPages(fetch);
    expect(first.events).toHaveLength(60);
    expect(new Set(first.events.map((e) => e.ref))).toEqual(new Set(["C9"]));
    expect(calls).toHaveLength(2);
  });
});

describe("history errors outside the shared vocabulary", () => {
  it("names a phone that no longer exists and a bad request", () => {
    expect(historyError("missing")).toBe("conversationGone");
    expect(historyError("invalid")).toBe("badRequest");
    expect(historyError("unavailable")).toBeUndefined();
    expect(phoneText("pt")("conversationGone")).toBe("A conversa não existe mais.");
    expect(phoneText("pt")("badRequest")).toBe("Pedido inválido.");
  });
});
