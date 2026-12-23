import { describe, expect, it } from "vitest";
import type { MobileStatus, PhoneSession } from "../lib/ipc";
import { pt } from "../i18n/pt";
import { en } from "../i18n/en";
import {
  chipLabel,
  chipSummary,
  chosenPhone,
  connectedPhones,
  isOnline,
  knownSession,
  NEW_WATCH,
  onlyPhone,
  pendingRequests,
  phoneBySession,
  preferredPhone,
  SESSION_GRACE,
  sessionNotices,
  stillLost,
  useMobile,
  type SessionWatch,
} from "./mobileStore";

const NAMES = ["Celular da Ana", "iPhone do Bruno", "Galaxy da Carla", "Moto do Davi"];
const phone = (i: number, extra: Partial<PhoneSession> = {}): PhoneSession => ({
  device: `s${i}`,
  name: NAMES[i],
  since: 1000 + i,
  away: false,
  count: 0,
  phone: `c${i}`,
  reviews: [],
  linkReview: null,
  exchange: { batches: [] },
  ...extra,
});
const URL = "http://192.168.0.10:51888";
const status = (n: number, extra: Partial<MobileStatus> = {}): MobileStatus => ({
  url: URL,
  limit: 4,
  phones: Array.from({ length: n }, (_, i) => phone(i)),
  ...(n < 4 ? { invite: { pin: "123456", matrix: null } } : {}),
  ...extra,
});

describe("connected phones", () => {
  it("lists them oldest first and finds each by its session", () => {
    const s = status(4);
    expect(connectedPhones(s).map((p) => p.name)).toEqual(NAMES);
    expect(phoneBySession(s, "s2")?.name).toBe("Galaxy da Carla");
    expect(isOnline(s, "s3")).toBe(true);
    expect(isOnline(s, "s9")).toBe(false);
    expect(isOnline(s, undefined)).toBe(false);
  });

  it("is the same empty list without a server, so a selector stays stable", () => {
    expect(connectedPhones({})).toBe(connectedPhones({ url: URL }));
    expect(connectedPhones({})).toHaveLength(0);
  });

  it("sends without asking only when one phone is connected", () => {
    expect(onlyPhone(status(0))).toBeUndefined();
    expect(onlyPhone(status(1))?.device).toBe("s0");
    expect(onlyPhone(status(2))).toBeUndefined();
    expect(onlyPhone(status(4))).toBeUndefined();
  });

  it("loses the destination of a phone that disconnected, and keeps the others", () => {
    const before = status(2);
    const after = status(2, { phones: [phone(1)] });
    expect(isOnline(before, "s0")).toBe(true);
    expect(isOnline(after, "s0")).toBe(false);
    expect(isOnline(after, "s1")).toBe(true);
  });

  it("starts an offer on the phone picked last, while it is connected; otherwise on the newest", () => {
    expect(preferredPhone(status(4), "s1")?.device).toBe("s1");
    expect(preferredPhone(status(2), "s3")?.device).toBe("s1");
    expect(preferredPhone(status(1), undefined)?.device).toBe("s0");
    expect(preferredPhone(status(0), "s1")).toBeUndefined();
  });

  it("counts the requests of each phone", () => {
    const busy = phone(0, {
      reviews: [{ id: "r" } as PhoneSession["reviews"][number]],
      linkReview: { id: "l", host: "youtube.com" },
      exchange: {
        batches: [
          { approved: false, files: [{ done: false, canceled: false }] },
          { approved: true, files: [{ done: false, canceled: false }] },
          { approved: false, files: [{ done: true, canceled: false }] },
        ] as unknown as PhoneSession["exchange"]["batches"],
      },
    });
    expect(pendingRequests(busy)).toBe(3);
  });
});

describe("status-bar chip", () => {
  const label = (s: MobileStatus, t = pt.phones) => chipLabel(chipSummary(s), t);

  it("names the only phone, as before", () => {
    expect(chipSummary(status(1)).state).toBe("online");
    expect(label(status(1))).toBe("Celulares · Celular da Ana conectado");
    expect(label(status(1, { phones: [phone(0, { away: true })] }))).toBe("Celulares · Celular da Ana ausente");
    const sending = status(1, { active: [{ id: "f", device: "s0", sent: 1, total: 2, speed: 1 }] });
    expect(chipSummary(sending).state).toBe("sending");
    expect(label(sending)).toBe("Celulares · Enviando arquivo");
  });

  it("counts two or more, with the away and the receiving ones", () => {
    expect(label(status(2))).toBe("Celulares · 2 conectados");
    expect(label(status(4), en.phones)).toBe("Phones · 4 connected");
    const mixed = status(4, {
      phones: [phone(0), phone(1, { away: true }), phone(2), phone(3, { away: true })],
      active: [
        { id: "f1", device: "s0", sent: 1, total: 2, speed: 1 },
        { id: "f2", device: "s0", sent: 1, total: 2, speed: 1 },
        { id: "f3", device: "s2", sent: 1, total: 2, speed: 1 },
      ],
    });
    expect(chipSummary(mixed)).toMatchObject({ state: "sending", away: 2, receiving: 2 });
    expect(label(mixed)).toBe("Celulares · 4 conectados · 2 recebendo · 2 ausentes");
  });

  it("reads as away only when every phone is away", () => {
    expect(chipSummary(status(2, { phones: [phone(0, { away: true }), phone(1)] })).state).toBe("online");
    const all = status(2, { phones: [phone(0, { away: true }), phone(1, { away: true })] });
    expect(chipSummary(all).state).toBe("away");
    expect(label(all)).toBe("Celulares · 2 conectados · 2 ausentes");
  });

  it("adds the requests of every phone", () => {
    const s = status(2, {
      phones: [phone(0, { linkReview: { id: "l", host: "x" } }), phone(1, { linkReview: { id: "m", host: "y" } })],
    });
    expect(label(s)).toBe("Celulares · 2 conectados · 2 pedidos");
  });

  it("waits, closes and shows the lock only without phones", () => {
    expect(label(status(0))).toBe("Celulares · Aguardando celular");
    expect(label({})).toBe("Celulares · Conexão fechada");
    expect(chipSummary(status(0, { invite: { pin: null, matrix: null, locked: true } })).locked).toBe(true);
    expect(chipSummary(status(1, { invite: { pin: null, matrix: null, locked: true } })).locked).toBe(false);
  });
});

describe("connection notices", () => {
  // Runs the statuses in order, `ms` apart, plus the rechecks `next` asks for; returns what was told.
  const run = (steps: { status: MobileStatus; at: number }[]) => {
    let watch: SessionWatch = NEW_WATCH;
    const told: string[] = [];
    const apply = (status: MobileStatus, now: number) => {
      const r = sessionNotices(watch, status, now);
      watch = r.watch;
      told.push(...r.connected.map((p) => "+" + p.name), ...r.disconnected.map((p) => "-" + p.name));
      return r.next;
    };
    steps.forEach((step, i) => {
      let next = apply(step.status, step.at);
      const until = steps[i + 1]?.at ?? Infinity;
      while (next !== undefined && step.at + next < until) next = apply(step.status, step.at + next);
    });
    return told;
  };
  const browser = (i: number, extra: Partial<PhoneSession> = {}) => phone(i, { phone: null, name: "iPhone", ...extra });

  it("tells each session that starts or ends once, the first status and a closed server say nothing", () => {
    expect(run([{ status: status(1), at: 0 }, { status: status(2), at: 100 }, { status: status(2), at: 200 }])).toEqual([
      "+iPhone do Bruno",
    ]);
    expect(run([{ status: status(4), at: 0 }, { status: status(4, { phones: [phone(0), phone(2), phone(3)] }), at: 100 }])).toEqual([
      "-iPhone do Bruno",
    ]);
    expect(run([{ status: status(3), at: 0 }, { status: {}, at: 100 }])).toEqual([]);
  });

  it("waits for the conversation's name before telling a new session", () => {
    const told = run([
      { status: status(1), at: 0 },
      { status: status(2, { phones: [phone(0), browser(1)] }), at: 100 },
      { status: status(2), at: 400 },
    ]);
    expect(told).toEqual(["+iPhone do Bruno"]);
  });

  it("tells a session that never identifies by its browser's name after the grace period", () => {
    const told = run([{ status: status(1), at: 0 }, { status: status(2, { phones: [phone(0), browser(1)] }), at: 100 }]);
    expect(told).toEqual(["+iPhone"]);
    const watch = sessionNotices(NEW_WATCH, status(1), 0).watch;
    expect(sessionNotices(watch, status(2, { phones: [phone(0), browser(1)] }), 100).next).toBe(SESSION_GRACE);
  });

  it("says nothing when the same browser pairs again, whatever the order of the statuses", () => {
    const again = (extra: Partial<PhoneSession> = {}) => ({ ...phone(0), device: "s0-new", ...extra });
    // The new session shows up without its conversation, then the old one ends as it identifies.
    expect(
      run([
        { status: status(1), at: 0 },
        { status: status(2, { phones: [phone(0), again({ phone: null, name: "iPhone" })] }), at: 100 },
        { status: status(1, { phones: [again()] }), at: 600 },
      ]),
    ).toEqual([]);
    // The old one ends first, while the new one has no conversation yet.
    expect(
      run([
        { status: status(1), at: 0 },
        { status: status(1, { phones: [again({ phone: null, name: "iPhone" })] }), at: 100 },
        { status: status(1, { phones: [again()] }), at: 900 },
      ]),
    ).toEqual([]);
    // Both at once.
    expect(run([{ status: status(1), at: 0 }, { status: status(1, { phones: [again()] }), at: 100 }])).toEqual([]);
  });

  it("tells the end once a waiting session turns out to be another phone", () => {
    const told = run([
      { status: status(2), at: 0 },
      { status: status(2, { phones: [phone(1), browser(2)] }), at: 100 },
      { status: status(2, { phones: [phone(1), phone(2)] }), at: 500 },
    ]);
    expect(told).toEqual(["+Galaxy da Carla", "-Celular da Ana"]);
  });

  it("names a second Android by its conversation, not by its browser", () => {
    const told = run([
      { status: status(1), at: 0 },
      { status: status(2, { phones: [phone(0), browser(1, { name: "Android · Chrome" })] }), at: 100 },
      { status: status(2), at: 300 },
    ]);
    expect(told).toEqual(["+iPhone do Bruno"]);
  });
});

describe("destination lost with its phone", () => {
  it("keeps the name of a session after it ends", () => {
    useMobile.setState(status(3), true);
    useMobile.setState(status(1), true);
    expect(knownSession("s2")).toEqual({ name: "Galaxy da Carla", phone: "c2" });
    expect(knownSession("nunca")).toBeUndefined();
  });

  it("stops warning once the same phone is connected again", () => {
    const lost = { name: "iPhone do Bruno", phone: "c1" };
    expect(stillLost(status(1), lost)).toBe(lost);
    expect(stillLost(status(2, { phones: [phone(0), { ...phone(1), device: "s1-new" }] }), lost)).toBeUndefined();
    expect(stillLost(status(4), { name: "Celular", phone: null })).toEqual({ name: "Celular", phone: null });
    expect(stillLost(status(4), undefined)).toBeUndefined();
  });

  it("sends from the palette only to a phone picked explicitly", () => {
    expect(chosenPhone(status(4), "s2")?.device).toBe("s2");
    expect(chosenPhone(status(2), "s3")).toBeUndefined();
    expect(chosenPhone(status(2), undefined)).toBeUndefined();
  });
});
