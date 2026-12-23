import { describe, expect, it, vi, afterEach } from "vitest";
import {
  action,
  ApiError,
  type ApiCode,
  API_CODES,
  binary,
  bytes,
  clock,
  number,
  patient,
  problem,
  speed,
  codeOf,
  deviceKey,
  failure,
  jobFailure,
  locale,
  message,
  pair,
  progress,
  request,
  resolutions,
  uploadFailure,
  when,
  keep,
  cpuNotes,
  locked,
  sendText,
  collectionPage,
  latest,
  sampleClip,
  queuedNote,
  queuedFrom,
  awaitingApproval,
  type Receipt,
  startTheme,
  limited,
  insist,
  copyText,
  savesToFiles,
  Preview,
} from "./api";
import { mobileText } from "../i18n/mobile";

function memory(initial?: string) {
  const data = new Map<string, string>(initial ? [["boladao.device", initial]] : []);
  return {
    getItem: (k: string) => data.get(k) ?? null,
    setItem: (k: string, v: string) => void data.set(k, v),
    data,
  };
}
const reply = (status: number, body: unknown) => ({
  ok: status < 400,
  status,
  json: () => (body instanceof Error ? Promise.reject(body) : Promise.resolve(body)),
});

describe("phone client", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });
  it("keeps provider login and rate limits distinct from pairing failures", () => {
    expect(message(new ApiError(424, "provider_login"))).toBe(jobFailure("bot_check"));
    expect(message(new ApiError(424, "provider_login"))).not.toBe(message(new ApiError(401, "pairing_invalid")));
    expect(jobFailure("auth_required")).toBe("providerLogin");
    expect(jobFailure("http_429")).toBe("providerBusy");
    expect(message(new ApiError(503, "provider_busy"))).toBe(jobFailure("http_429"));
    expect(jobFailure("disk_full")).toBe("disk");
    expect(jobFailure()).toBe("failed");
  });
  it("bounds progress, rounding down so 100% means complete", () => {
    expect(progress(1.4)).toBe(100);
    expect(progress(0.999)).toBe(99);
    expect(progress(-1)).toBe(0);
    expect(progress(Number.NaN)).toBe(0);
  });
  it("prints sizes in base 1000 with the decimal separator of the app language", () => {
    const nb = (s: string) => s.replace(/ /g, "\u00a0");
    expect(bytes(10 * 1024 ** 3, "en")).toBe(nb("10.74 GB"));
    expect(bytes(25_000_000, "pt")).toBe(nb("25,0 MB"));
    expect(bytes(4_800_000, "es")).toBe(nb("4,8 MB"));
    expect(bytes(250_000_000, "pt")).toBe(nb("250 MB"));
    expect(bytes(1_000_000_000, "pt")).toBe(nb("1,00 GB"));
    expect(bytes(40_000, "en")).toBe(nb("40 KB"));
    expect(bytes(300, "pt")).toBe(nb("1 KB"));
    expect(bytes(0, "pt")).toBe(nb("0 KB"));
    expect(binary(8 * 1024 ** 3, "pt")).toBe(nb("8 GiB"));
    expect(binary(1.5 * 1024 ** 3, "es")).toBe(nb("1,5 GiB"));
    expect(binary(256 * 1024 ** 2, "en")).toBe(nb("256 MiB"));
    expect(speed(3_100_000, "pt")).toBe(nb("3,1 MB/s"));
    expect(speed(500_000, "en")).toBe(nb("500 KB/s"));
    expect(number(1.25, "pt")).toBe("1,25");
    expect(number(1.25, "en")).toBe("1.25");
  });
  it("prints durations with hours only from one hour on", () => {
    expect(clock(247)).toBe("4:07");
    expect(clock(3932)).toBe("1:05:32");
    expect(clock(59.9)).toBe("0:59");
    expect(clock(Number.NaN)).toBe("0:00");
  });
  it("keeps resolution options unique, with every height for MP4 too", () => {
    const preview = {
      resolutions: [{ height: 2160 }, { height: 720 }, { height: 720 }, { height: 480 }],
    } as Preview;
    // MP4 reaches every height now; the usual ones are always offered.
    expect(resolutions(preview)).toEqual([2160, 1080, 720, 480, 360]);
    expect(resolutions(undefined)).toEqual([1080, 720, 480, 360]);
  });
  it("never places the invitation in the URL", async () => {
    const fetch = vi.fn().mockResolvedValue({ ok: true, status: 204 });
    vi.stubGlobal("fetch", fetch);
    await request("/pair", { code: "012345" });
    expect(fetch).toHaveBeenCalledWith(
      "/api/v1/pair",
      expect.objectContaining({ body: '{"code":"012345"}', method: "POST" }),
    );
  });
});

describe("server error codes", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });
  it("rejects with the code from the JSON body", async () => {
    vi.stubGlobal("fetch", vi.fn().mockResolvedValue(reply(410, { code: "upload_lost" })));
    const error = await request("/upload/x/complete", {}).catch((e: unknown) => e);
    expect(error).toBeInstanceOf(ApiError);
    expect(error).toMatchObject({ status: 410, code: "upload_lost" });
    expect(codeOf(error)).toBe("upload_lost");
  });
  it("survives a body that is not JSON or not a known code", async () => {
    vi.stubGlobal("fetch", vi.fn().mockResolvedValue(reply(500, new SyntaxError("html"))));
    const error = await request("/session").catch((e: unknown) => e);
    expect(codeOf(error)).toBeUndefined();
    expect(message(error)).toBe("error");
    expect(codeOf(await failure(reply(400, { code: 42 }) as unknown as Response))).toBeUndefined();
    expect(codeOf(await failure(reply(400, { code: "toString" }) as unknown as Response))).toBeUndefined();
    expect(message(new ApiError(400, "something_new" as ApiCode))).toBe("error");
  });
  it("translates by code, never by HTTP status", () => {
    expect(message(new ApiError(409, "pairing_invalid"))).toBe("pairingInvalid");
    expect(message(new ApiError(410, "device_taken"))).toBe("taken");
    expect(message(new ApiError(401, "session_expired"))).toBe("sessionExpired");
    expect(message(new ApiError(422, "analysis_expired"))).toBe("analysisExpired");
    for (const status of [401, 409, 410, 422, 424, 429, 502, 503, 507]) {
      expect(message(status)).toBe("error");
      expect(message(new ApiError(status))).toBe("error");
    }
  });
  it("gives every code its own text with an action in the three languages", () => {
    const seen = new Set<string>();
    for (const code of API_CODES) {
      const key = message(new ApiError(400, code));
      expect(key, code).not.toBe("error");
      seen.add(key);
      for (const lang of ["pt", "en", "es"]) {
        const text = mobileText(lang)(key);
        expect(text.length, code + " " + lang).toBeGreaterThan(12);
        expect(text.trim().endsWith("."), code + " " + lang).toBe(true);
      }
    }
    expect(seen.size).toBe(API_CODES.length);
    expect(mobileText("pt")(message(new ApiError(400, "device_taken")))).toContain("limite de celulares conectados");
    expect(mobileText("en")(message(new ApiError(400, "pairing_invalid")))).toContain("expired");
    expect(mobileText("es")(message(new ApiError(400, "busy")))).toContain("ocupado");
  });
  it("refuses a phone over the limit with a way out, no number and nothing about the other phones", () => {
    const taken = new ApiError(409, "device_taken");
    expect(action(taken)).toBe("retry");
    const text = (lang: string) => mobileText(lang)(message(taken));
    expect(text("pt")).toBe(
      "Este computador chegou ao limite de celulares conectados. Desconecte um celular no Boladão do computador e tente de novo.",
    );
    expect(text("en")).toBe(
      "This computer reached its limit of connected phones. Disconnect a phone in Boladão on the computer and try again.",
    );
    expect(text("es")).toBe(
      "Este equipo llegó al límite de teléfonos conectados. Desconecta un teléfono en Boladão en el equipo y vuelve a intentarlo.",
    );
    for (const lang of ["pt", "en", "es"]) {
      expect(text(lang), lang).not.toMatch(/\d/);
      expect(text(lang), lang).not.toMatch(/outro celular|another phone|otro teléfono|já está|already/i);
    }
  });
  it("explains a destination folder the computer can't write to, with Try again", async () => {
    vi.stubGlobal("fetch", vi.fn().mockResolvedValue(reply(403, { code: "folder_denied" })));
    const error = await request("/upload/x/complete", {}).catch((e: unknown) => e);
    expect(codeOf(error)).toBe("folder_denied");
    expect(message(error)).toBe("folderDenied");
    expect(action(error)).toBe("retry");
    expect(uploadFailure(error)).toEqual({ text: "folderDenied", restart: false });
    expect(mobileText("pt")("folderDenied")).toBe(
      "O computador não conseguiu gravar na pasta de destino. Peça para escolher outra.",
    );
    expect(mobileText("en")("folderDenied")).toBe(
      "The computer couldn't write to the destination folder. Ask to pick another one.",
    );
    expect(mobileText("es")("folderDenied")).toBe(
      "El equipo no pudo guardar en la carpeta de destino. Pide elegir otra.",
    );
  });
  it("names the action that fixes each error, as a label without a period", () => {
    expect(action(new ApiError(422, "unsupported_link"))).toBe("pasteOther");
    expect(action(new ApiError(422, "drm"))).toBe("pasteOther");
    expect(action(new ApiError(400, "invalid"))).toBe("reload");
    expect(action(new ApiError(429, "game_mode"))).toBe("cancelUpload");
    expect(action(new ApiError(401, "session_expired"))).toBe("connectAgain");
    expect(action(new ApiError(424, "provider_login"))).toBe("sendReview");
    expect(action(new TypeError("Failed to fetch"))).toBe("retry");
    for (const code of API_CODES)
      for (const lang of ["pt", "en", "es"]) {
        const label = mobileText(lang)(action(new ApiError(400, code)));
        expect(label.length, code).toBeGreaterThan(3);
        expect(label.endsWith("."), code).toBe(false);
      }
  });
  it("retries busy on its own after 2, 4 and 8 s, and nothing else", async () => {
    vi.useFakeTimers();
    try {
      const run = vi.fn().mockRejectedValue(new ApiError(429, "busy"));
      const waiting = vi.fn();
      const done = patient(run, waiting).catch((e: unknown) => e);
      await vi.advanceTimersByTimeAsync(1999);
      expect(run).toHaveBeenCalledTimes(1);
      await vi.advanceTimersByTimeAsync(14001);
      expect(codeOf(await done)).toBe("busy");
      expect(run).toHaveBeenCalledTimes(4);
      expect(waiting).toHaveBeenCalledTimes(3);
      const other = vi.fn().mockRejectedValue(new ApiError(507, "storage_full"));
      expect(codeOf(await patient(other).catch((e: unknown) => e))).toBe("storage_full");
      expect(other).toHaveBeenCalledTimes(1);
      const later = vi.fn().mockRejectedValueOnce(new ApiError(429, "busy")).mockResolvedValue("ok");
      const result = patient(later);
      await vi.advanceTimersByTimeAsync(2000);
      expect(await result).toBe("ok");
    } finally {
      vi.useRealTimers();
    }
  });
  it("builds the problem shown next to the control", () => {
    expect(problem(new ApiError(422, "drm"))).toEqual({ text: "drm", action: "pasteOther", code: "drm" });
    expect(problem(new TypeError("x"))).toEqual({ text: "noResponse", action: "retry", code: undefined });
  });
  it("reports a lost network apart from a refused request", () => {
    expect(message(new TypeError("Failed to fetch"))).toBe("noResponse");
    expect(message(new Error("offset"))).toBe("error");
  });
  it("uses the neutral Spanish of the glossary", () => {
    const es = mobileText("es");
    for (const key of API_CODES.map((c) => message(new ApiError(400, c))))
      expect(es(key)).not.toMatch(/móvil|ordenador|Vídeo/);
  });
  it("treats a lost upload as a failure to retry from the start, never as a cancel", () => {
    expect(uploadFailure(new ApiError(410, "upload_lost"))).toEqual({ text: "uploadLost", restart: true });
    expect(uploadFailure(new ApiError(409, "upload_mismatch"))).toEqual({
      text: "uploadMismatch",
      restart: false,
    });
    expect(uploadFailure(new ApiError(507, "storage_full")).text).toBe("storageFull");
    expect(uploadFailure(new Error("offset"))).toEqual({ text: "error", restart: false });
    expect(mobileText("pt")("uploadLost")).toMatch(/Tent/);
  });
});

describe("phone identity", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });
  it("creates one 128-bit key and reuses it", () => {
    const store = memory();
    const key = deviceKey(store);
    expect(key).toMatch(/^[0-9a-f]{32}$/);
    expect(deviceKey(store)).toBe(key);
    expect(store.data.get("boladao.device")).toBe(key);
    expect(deviceKey(memory())).not.toBe(key);
  });
  it("replaces a malformed key and survives blocked storage", () => {
    const store = memory("not-a-key");
    expect(deviceKey(store)).toMatch(/^[0-9a-f]{32}$/);
    const blocked = {
      getItem: () => {
        throw new Error("private mode");
      },
      setItem: () => {
        throw new Error("private mode");
      },
    };
    const first = deviceKey(blocked);
    expect(first).toMatch(/^[0-9a-f]{32}$/);
    expect(deviceKey(blocked)).toBe(first);
  });
  it("sends the key with the pairing code in the body", async () => {
    const fetch = vi.fn().mockResolvedValue({ ok: true, status: 204 });
    vi.stubGlobal("fetch", fetch);
    const store = memory("0123456789abcdef0123456789abcdef");
    await pair("012345", store);
    const [url, init] = fetch.mock.calls[0];
    expect(url).toBe("/api/v1/pair");
    expect(JSON.parse(init.body)).toEqual({ code: "012345", device_key: "0123456789abcdef0123456789abcdef" });
  });
});

describe("dates follow the app language", () => {
  it("maps the app language to a locale", () => {
    expect(locale("pt")).toBe("pt-BR");
    expect(locale("en")).toBe("en-US");
    expect(locale("es")).toBe("es-ES");
    expect(locale("fr")).toBe("pt-BR");
  });
  it("formats schedule times with the month spelled out and a 24-hour clock", () => {
    const at = new Date(2026, 11, 24, 15, 30).getTime() / 1000;
    const now = new Date(2026, 11, 21).getTime();
    expect(when(at, "pt", now)).toBe("24 de dez. às 15:30");
    expect(when(at, "en", now)).toBe("Dec 24 at 15:30");
    expect(when(at, "es", now)).toBe("24 dic a las 15:30");
    expect(when(at, "pt", new Date(2025, 0, 1).getTime())).toContain("2026");
  });
});

describe("live status from the computer (SSE)", () => {
  it("keeps every unchanged branch by reference, so idle sections skip the render", () => {
    const before = {
      lang: "pt",
      receipts: [{ id: "r1", pending: true }],
      exchange: { messages: [{ id: "m1", text: "oi" }], batches: [] as { id: string }[] },
      active: [{ id: "a1", sent: 10 }],
    };
    const after = keep(before, JSON.parse(JSON.stringify({ ...before, active: [{ id: "a1", sent: 20 }] })));
    expect(after).not.toBe(before);
    expect(after.receipts).toBe(before.receipts);
    expect(after.exchange).toBe(before.exchange);
    expect(after.exchange.messages).toBe(before.exchange.messages);
    expect(after.active).not.toBe(before.active);
    expect(after.active[0].sent).toBe(20);
    expect(keep(before, JSON.parse(JSON.stringify(before)))).toBe(before);
  });
  it("takes the new value when keys, lengths or types change", () => {
    expect(keep({ a: 1 }, { a: 1, b: 2 })).toEqual({ a: 1, b: 2 });
    expect(keep({ a: 1, b: 2 }, { a: 1 })).toEqual({ a: 1 });
    const list = keep([1, 2], [1, 2, 3]);
    expect(list).toEqual([1, 2, 3]);
    expect(keep({ a: [1] }, { a: { 0: 1 } })).toEqual({ a: { 0: 1 } });
    expect(keep(undefined, { a: 1 })).toEqual({ a: 1 });
    expect(keep({ a: null }, { a: null })).toEqual({ a: null });
  });
});

describe("theme before the computer answers", () => {
  it("follows the last theme of this browser, else the system light or dark", () => {
    expect(startTheme("cobalto", false)).toBe("cobalto");
    expect(startTheme(null, true)).toBe("papel");
    expect(startTheme(null, false)).toBe("sangue");
    expect(startTheme("rosa", true)).toBe("papel");
  });
});

describe("pairing locked", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });
  it("explains the lock and offers Try again, by code and never by status", async () => {
    vi.stubGlobal("fetch", vi.fn().mockResolvedValue(reply(423, { code: "pairing_locked" })));
    const error = await pair("123456", memory()).catch((e: unknown) => e);
    expect(codeOf(error)).toBe("pairing_locked");
    expect(message(error)).toBe("pairingLocked");
    expect(action(error)).toBe("retry");
    expect(locked(error)).toBe(true);
    expect(locked(new ApiError(423))).toBe(false);
    expect(locked(new ApiError(401, "pairing_invalid"))).toBe(false);
    expect(mobileText("pt")("pairingLocked")).toBe(
      "O código foi bloqueado por excesso de tentativas. Gere um código novo no computador.",
    );
    expect(mobileText("en")("pairingLocked")).toBe(
      "The code was blocked after too many attempts. Create a new code on the computer.",
    );
    expect(mobileText("es")("pairingLocked")).toBe(
      "El código se bloqueó por demasiados intentos. Genera un código nuevo en el equipo.",
    );
  });
});

describe("text messages to the computer", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
    vi.useRealTimers();
  });
  it("retries busy (the pace of 1 per second) on its own and then sends", async () => {
    vi.useFakeTimers();
    const fetch = vi
      .fn()
      .mockResolvedValueOnce(reply(429, { code: "busy" }))
      .mockResolvedValueOnce({ ok: true, status: 204, json: () => Promise.resolve(undefined) });
    vi.stubGlobal("fetch", fetch);
    const waiting = vi.fn();
    const sent = sendText("oi", waiting);
    await vi.advanceTimersByTimeAsync(2000);
    await sent;
    expect(fetch).toHaveBeenCalledTimes(2);
    expect(waiting).toHaveBeenCalledTimes(1);
    expect(JSON.parse(fetch.mock.calls[0][1].body)).toBe("oi");
  });
  it("stops at quota (1,000 per connection) without repeating, with the limit text", async () => {
    const fetch = vi.fn().mockResolvedValue(reply(429, { code: "quota" }));
    vi.stubGlobal("fetch", fetch);
    const error = await sendText("oi").catch((e: unknown) => e);
    expect(fetch).toHaveBeenCalledTimes(1);
    expect(codeOf(error)).toBe("quota");
    expect(message(error)).toBe("quota");
  });
});

describe("analysis requests that wait for the shared queue", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
    vi.useRealTimers();
  });
  const ok = (body: unknown) => ({ ok: true, status: 200, json: () => Promise.resolve(body) });
  it("retries busy on the next page of a list, like /probe, and then loads it", async () => {
    vi.useFakeTimers();
    const page = { cursor: "c2", entries: [{ index: 3, title: "x", short: false, live: false }] };
    const fetch = vi
      .fn()
      .mockResolvedValueOnce(reply(429, { code: "busy" }))
      .mockResolvedValueOnce(reply(429, { code: "busy" }))
      .mockResolvedValueOnce(ok(page));
    vi.stubGlobal("fetch", fetch);
    const waiting = vi.fn();
    const loaded = collectionPage("p1", "c1", waiting);
    await vi.advanceTimersByTimeAsync(1999);
    expect(fetch).toHaveBeenCalledTimes(1);
    await vi.advanceTimersByTimeAsync(4001);
    expect(await loaded).toEqual(page);
    expect(fetch).toHaveBeenCalledTimes(3);
    expect(waiting).toHaveBeenCalledTimes(2);
    expect(fetch.mock.calls[0][0]).toBe("/api/v1/collection");
    expect(JSON.parse(fetch.mock.calls[2][1].body)).toEqual({ probe: "p1", cursor: "c1" });
  });
  it("retries busy on a sample and then plays it", async () => {
    vi.useFakeTimers();
    const clip = { id: "s1", start: 12, audio: false };
    const fetch = vi.fn().mockResolvedValueOnce(reply(429, { code: "busy" })).mockResolvedValueOnce(ok(clip));
    vi.stubGlobal("fetch", fetch);
    const played = sampleClip("p1", 12);
    await vi.advanceTimersByTimeAsync(2000);
    expect(await played).toEqual(clip);
    expect(fetch).toHaveBeenCalledTimes(2);
    expect(fetch.mock.calls[1][0]).toBe("/api/v1/sample");
    expect(JSON.parse(fetch.mock.calls[1][1].body)).toEqual({ probe: "p1", start: 12 });
  });
  it("gives up after 2, 4 and 8 s with busy, so the page names the busy computer", async () => {
    vi.useFakeTimers();
    const fetch = vi.fn().mockResolvedValue(reply(429, { code: "busy" }));
    vi.stubGlobal("fetch", fetch);
    const page = collectionPage("p1", "c1").catch((e: unknown) => e);
    const clip = sampleClip("p1", 0).catch((e: unknown) => e);
    await vi.advanceTimersByTimeAsync(14000);
    for (const error of [await page, await clip]) {
      expect(codeOf(error)).toBe("busy");
      expect(message(error)).toBe("busy");
    }
    expect(fetch).toHaveBeenCalledTimes(8);
  });
  it("keeps only the last request: each check turns false at the next call", () => {
    const fresh = latest();
    const first = fresh();
    expect(first()).toBe(true);
    const second = fresh();
    expect(first()).toBe(false);
    expect(second()).toBe(true);
    // Separate guards never share a count.
    expect(latest()()()).toBe(true);
    expect(second()).toBe(true);
  });
  it("ignores an older sample that arrives after a newer one, even after busy retries", async () => {
    vi.useFakeTimers();
    const older = { id: "old", start: 5, audio: false };
    const newer = { id: "new", start: 9, audio: false };
    let release: (value: unknown) => void = () => {};
    const fetch = vi
      .fn()
      .mockResolvedValueOnce(reply(429, { code: "busy" }))
      .mockImplementationOnce(() => new Promise((resolve) => (release = resolve)))
      .mockResolvedValueOnce(ok(newer));
    vi.stubGlobal("fetch", fetch);
    const fresh = latest();
    const shown: string[] = [];
    const show = async (start: number) => {
      const mine = fresh();
      const clip = await sampleClip("p1", start);
      if (mine()) shown.push(clip.id);
    };
    const first = show(5);
    await vi.advanceTimersByTimeAsync(2000);
    expect(fetch).toHaveBeenCalledTimes(2);
    await show(9);
    release(ok(older));
    await first;
    expect(shown).toEqual(["new"]);
  });
  it("never repeats any other failure", async () => {
    const fetch = vi.fn().mockResolvedValue(reply(422, { code: "analysis_expired" }));
    vi.stubGlobal("fetch", fetch);
    expect(codeOf(await collectionPage("p1", "c1").catch((e: unknown) => e))).toBe("analysis_expired");
    expect(codeOf(await sampleClip("p1", 0).catch((e: unknown) => e))).toBe("analysis_expired");
    expect(fetch).toHaveBeenCalledTimes(2);
  });
});

describe("download requests that go straight into the queue", () => {
  it("says Added to the queue at once, with no note to wait, unless the computer reviews it", () => {
    const direct = { id: "j1", ids: ["j1", "j2"], follow: false, skipped: 0 };
    expect(queuedNote(direct, "pt")).toBe("Adicionado à fila.");
    expect(queuedNote(direct, "en")).toBe("Added to the queue.");
    expect(queuedNote(direct, "es")).toBe("Añadido a la cola.");
    // A computer from before skipped had ids only.
    expect(queuedNote({ ids: ["j1"] }, "pt")).toBe("Adicionado à fila.");
    for (const lang of ["pt", "en", "es"]) expect(queuedNote({ review: true }, lang)).toBe("");
  });
  it("counts the items left out because they were already downloaded", () => {
    expect(queuedNote({ ids: ["j1"], skipped: 1 }, "pt")).toBe("Adicionado à fila. 1 já estava baixado ou na fila.");
    expect(queuedNote({ ids: ["j1"], skipped: 3 }, "pt")).toBe("Adicionado à fila. 3 já estavam baixados ou na fila.");
    expect(queuedNote({ ids: ["j1"], skipped: 3 }, "en")).toBe("Added to the queue. 3 were already downloaded or queued.");
    expect(queuedNote({ ids: ["j1"], skipped: 1 }, "es")).toBe("Añadido a la cola. 1 ya estaba descargado o en la cola.");
    expect(queuedNote({ ids: ["j1"], skipped: 3 }, "es")).toBe("Añadido a la cola. 3 ya estaban descargados o en la cola.");
  });
  it("says everything was already downloaded when nothing new went into the queue", () => {
    const all = { id: null, ids: [], follow: false, skipped: 4 };
    expect(queuedNote(all, "pt")).toBe("Tudo já estava baixado ou na fila.");
    expect(queuedNote(all, "en")).toBe("Everything was already downloaded or queued.");
    expect(queuedNote(all, "es")).toBe("Todo ya estaba descargado o en la cola.");
    expect(queuedNote({ ids: [], skipped: 1 }, "pt")).toBe("Já estava baixado ou na fila.");
    expect(queuedNote({ ids: [], skipped: 1 }, "en")).toBe("Already downloaded or queued.");
    expect(queuedNote({ ids: [], skipped: 1 }, "es")).toBe("Ya estaba descargado o en la cola.");
  });
  it("names a follow created on the computer, not a queue entry", () => {
    const follow = { id: null, ids: [], follow: true, skipped: 0 };
    expect(queuedNote(follow, "pt")).toBe("Acompanhamento criado no computador.");
    expect(queuedNote(follow, "en")).toBe("Now followed on the computer.");
    expect(queuedNote(follow, "es")).toBe("Seguimiento creado en el equipo.");
  });
  it("reads a receipt the same way when the answer to the request was lost", () => {
    const all: Receipt = { id: "r1", pending: false, declined: false, jobs: [], skipped: 2 };
    expect(queuedNote(queuedFrom(all), "pt")).toBe("Tudo já estava baixado ou na fila.");
    const queued: Receipt = { id: "r2", pending: false, declined: false, jobs: ["j1"], skipped: 1 };
    expect(queuedNote(queuedFrom(queued), "en")).toBe("Added to the queue. 1 was already downloaded or queued.");
    expect(queuedNote(queuedFrom({ id: "r3", pending: true, declined: false, jobs: null }), "pt")).toBe("");
    const library: Receipt = { id: "r4", pending: false, declined: false, jobs: [], skipped: 0, sent: 2 };
    expect(queuedNote(queuedFrom(library), "pt")).toBe("2 enviados da Biblioteca do computador.");
  });
  it("names what the computer's Library sent to the phone at once, without downloading again", () => {
    const one = { id: null, ids: [], follow: false, skipped: 0, sent: 1 };
    expect(queuedNote(one, "pt")).toBe("Enviado da Biblioteca do computador.");
    expect(queuedNote(one, "en")).toBe("Sent from the computer's Library.");
    expect(queuedNote(one, "es")).toBe("Enviado desde la Biblioteca del equipo.");
    const three = { ids: [], skipped: 0, sent: 3 };
    expect(queuedNote(three, "pt")).toBe("3 enviados da Biblioteca do computador.");
    expect(queuedNote(three, "en")).toBe("3 sent from the computer's Library.");
    expect(queuedNote(three, "es")).toBe("3 enviados desde la Biblioteca del equipo.");
  });
  it("joins the queue, the Library and the items left out in one short note", () => {
    expect(queuedNote({ ids: ["j1"], skipped: 0, sent: 2 }, "pt")).toBe(
      "Adicionado à fila. 2 enviados da Biblioteca do computador.",
    );
    expect(queuedNote({ ids: ["j1"], skipped: 0, sent: 1 }, "en")).toBe(
      "Added to the queue. 1 sent from the computer's Library.",
    );
    expect(queuedNote({ ids: ["j1"], skipped: 1, sent: 2 }, "es")).toBe(
      "Añadido a la cola. 2 enviados desde la Biblioteca del equipo. 1 ya estaba descargado o en la cola.",
    );
    // Nothing new in the queue: each part keeps its count.
    expect(queuedNote({ ids: [], skipped: 1, sent: 1 }, "pt")).toBe(
      "1 enviado da Biblioteca do computador. 1 já estava baixado ou na fila.",
    );
    expect(queuedNote({ ids: [], skipped: 3, sent: 2 }, "en")).toBe(
      "2 sent from the computer's Library. 3 were already downloaded or queued.",
    );
  });
  it("shows Waiting for approval only for requests the computer really has to approve", () => {
    const direct: Receipt[] = [
      { id: "r1", pending: false, declined: false, jobs: ["j1"], skipped: 0 },
      { id: "r2", pending: false, declined: false, jobs: [], skipped: 3 },
      { id: "r3", pending: false, declined: false, follow: true, jobs: [] },
    ];
    expect(awaitingApproval(direct)).toBe(0);
    expect(awaitingApproval(undefined)).toBe(0);
    expect(awaitingApproval([...direct, { id: "r4", pending: true, declined: false, jobs: null }])).toBe(1);
  });
});

describe("failed downloads seen from the phone", () => {
  it("names a GPU failure, a closed protected connection and DRM, in the three languages", () => {
    expect(jobFailure("gpu_encoder_failed")).toBe("gpuFailed");
    expect(jobFailure("proxy_unavailable")).toBe("proxyUnavailable");
    expect(jobFailure("drm")).toBe("drm");
    expect(jobFailure("something_else")).toBe("failed");
    expect(mobileText("pt")("gpuFailed")).toBe("A GPU do computador falhou ao converter este arquivo.");
    expect(mobileText("en")("gpuFailed")).toBe("The computer's GPU failed to convert this file.");
    expect(mobileText("es")("gpuFailed")).toBe("La GPU del equipo falló al convertir este archivo.");
    for (const lang of ["pt", "en", "es"]) {
      const text = mobileText(lang)("proxyUnavailable");
      expect(text.endsWith("."), lang).toBe(true);
      expect(text, lang).toMatch(/Boladão/);
    }
    expect(mobileText("es")("proxyUnavailable")).toContain("teléfono");
    expect(mobileText("es")("proxyUnavailable")).toContain("equipo");
  });
});

describe("conversion on the computer's CPU", () => {
  it("shows the desktop line once per reason, only when an output goes to the CPU", () => {
    expect(cpuNotes(undefined, "pt")).toEqual([]);
    expect(cpuNotes([{ encoder: "h264_nvenc", cpu_reason: null }], "pt")).toEqual([]);
    expect(
      cpuNotes(
        [
          { encoder: "libx264", cpu_reason: "size_limit" },
          { encoder: "libx264", cpu_reason: "size_limit" },
        ],
        "pt",
      ),
    ).toEqual(["Na CPU: o limite de tamanho exige duas passadas."]);
    expect(cpuNotes([{ cpu_reason: "size_limit" }], "en")).toEqual(["On the CPU: the size limit needs two passes."]);
    // A reason the page doesn't know yet still says where it runs, without breaking.
    expect(cpuNotes([{ cpu_reason: "precise_cut" }], "es")).toEqual(["En la CPU."]);
  });
});
describe("a phone over plain HTTP, on a Wi-Fi that comes and goes", () => {
  afterEach(() => {
    vi.useRealTimers();
    vi.unstubAllGlobals();
  });
  it("gives up on a computer that never answers and says so", async () => {
    vi.useFakeTimers();
    const hang = (signal: AbortSignal) =>
      new Promise<never>((_, no) => signal.addEventListener("abort", () => no(new DOMException("aborted", "AbortError"))));
    const waiting = limited(10000, hang).catch((e) => e);
    await vi.advanceTimersByTimeAsync(9999);
    expect(vi.getTimerCount()).toBe(1);
    await vi.advanceTimersByTimeAsync(1);
    expect(message(await waiting)).toBe("noResponse");
    expect(vi.getTimerCount()).toBe(0);
  });
  it("stops with the caller and leaves no timer behind", async () => {
    vi.useFakeTimers();
    const outer = new AbortController();
    outer.abort();
    expect(await limited(10000, async (signal) => signal.aborted, outer.signal)).toBe(true);
    expect(vi.getTimerCount()).toBe(0);
  });
  it("waits minutes, not Safari's 60 s, for the answers that may take that long", async () => {
    const sent: { url: string; timeout: number; headers: Record<string, string>; body?: string; aborted: boolean }[] = [];
    let end: (x: FakeXhr) => void = (x) => x.onload();
    class FakeXhr {
      timeout = 0;
      status = 200;
      responseText = '"zip-1"';
      headers: Record<string, string> = {};
      url = "";
      onload = () => {};
      onerror = () => {};
      onabort = () => {};
      open(_: string, url: string) {
        this.url = url;
      }
      setRequestHeader(key: string, value: string) {
        this.headers[key] = value;
      }
      send(body?: string) {
        sent.push({ url: this.url, timeout: this.timeout, headers: this.headers, body, aborted: false });
        setTimeout(() => end(this));
      }
      abort() {
        sent[sent.length - 1].aborted = true;
        this.onabort();
      }
    }
    const quick = vi.fn(async () => reply(200, {}));
    vi.stubGlobal("XMLHttpRequest", FakeXhr);
    vi.stubGlobal("fetch", quick);
    expect(await request("/zip", {})).toBe("zip-1");
    expect(sent[0]).toMatchObject({ url: "/api/v1/zip", timeout: 610000, headers: { "X-Boladao": "1" }, body: "{}" });
    for (const path of ["/probe", "/collection", "/sample", "/upload/7/complete"]) await request(path, {});
    expect(sent).toHaveLength(5);
    expect(quick).not.toHaveBeenCalled();
    await request("/session");
    await request("/downloads", {});
    expect(quick).toHaveBeenCalledTimes(2);
    // The codes, a lost network and a cancel read the same as with fetch.
    end = (x) => {
      x.status = 429;
      x.responseText = '{"code":"busy"}';
      x.onload();
    };
    expect(codeOf(await request("/probe", {}).catch((e) => e))).toBe("busy");
    end = (x) => x.onerror();
    expect(message(await request("/probe", {}).catch((e) => e))).toBe("noResponse");
    end = () => {};
    const stop = new AbortController();
    const canceled = request("/probe", {}, "POST", stop.signal).catch((e: Error) => e) as Promise<Error>;
    stop.abort();
    expect((await canceled).name).toBe("AbortError");
    expect(sent[sent.length - 1].aborted).toBe(true);
  });
  it("asks for a part of the page again until it comes", async () => {
    let calls = 0;
    const part = () => (++calls < 3 ? Promise.reject(new TypeError("Load failed")) : Promise.resolve("ok"));
    expect(await insist(part, 0)).toBe("ok");
    expect(calls).toBe(3);
  });
  it("copies without navigator.clipboard, and says when it could not", async () => {
    const area = { style: {} as CSSStyleDeclaration, focus: vi.fn(), setSelectionRange: vi.fn(), remove: vi.fn(), value: "" };
    const button = { focus: vi.fn() };
    const execCommand = vi.fn(() => true);
    vi.stubGlobal("navigator", {});
    vi.stubGlobal("document", { activeElement: button, createElement: () => area, body: { append: vi.fn() }, execCommand });
    expect(await copyText("olá")).toBe(true);
    expect(area.value).toBe("olá");
    expect(area.setSelectionRange).toHaveBeenCalledWith(0, 3);
    expect(area.remove).toHaveBeenCalled();
    expect(button.focus).toHaveBeenCalled();
    execCommand.mockReturnValue(false);
    expect(await copyText("olá")).toBe(false);
  });
  it("knows where the file goes on an iPhone and on an iPad that says it is a Mac", () => {
    expect(savesToFiles("Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X)", 5)).toBe(true);
    expect(savesToFiles("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7)", 5)).toBe(true);
    expect(savesToFiles("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7)", 0)).toBe(false);
    expect(savesToFiles("Mozilla/5.0 (Linux; Android 16; Pixel 9)", 5)).toBe(false);
  });
});
