import { describe, expect, it } from "vitest";
import type { LibraryEntry } from "../../lib/ipc";
import { isFresh, listState, mark, originParts, touchOpened, withLatest } from "./model";

const item = (id: string, o: Partial<LibraryEntry> = {}) =>
  ({ id, file_exists: true, created_at: "2026-12-22T10:00:00Z", channel_or_artist: "Canal", platform_name: "YouTube", ...o }) as LibraryEntry;
const list = [item("a"), item("b"), item("c", { file_exists: false }), item("d"), item("e")];

describe("mark", () => {
  it("toggles one item and moves the anchor to it", () => {
    const one = mark(new Set(), list, "", list[1], false);
    expect([...one.marked]).toEqual(["b"]);
    expect(one.anchor).toBe("b");
    expect([...mark(one.marked, list, "b", list[1], false).marked]).toEqual([]);
  });
  it("adds the available items between the anchor and the item with Shift, in either direction", () => {
    expect([...mark(new Set(["b"]), list, "b", list[4], true).marked].sort()).toEqual(["b", "d", "e"]);
    expect([...mark(new Set(), list, "e", list[0], true).marked].sort()).toEqual(["a", "b", "d", "e"]);
  });
  it("keeps the anchor on a range and toggles alone when there is no anchor", () => {
    expect(mark(new Set(["b"]), list, "b", list[4], true).anchor).toBe("b");
    expect([...mark(new Set(), list, "zz", list[3], true).marked]).toEqual(["d"]);
  });
  it("ignores an item whose file is missing", () => {
    const before = new Set(["a"]);
    expect(mark(before, list, "a", list[2], false).marked).toBe(before);
  });
  it("handles ten thousand items without scanning the selection per item", () => {
    const big = Array.from({ length: 10000 }, (_, i) => item("i" + i));
    // The best of five: a busy machine can stop any single run, but a scan per item (a hundred
    // million steps) is slow every time.
    let best = Infinity;
    for (let i = 0; i < 5; i++) {
      const t0 = performance.now();
      const all = mark(new Set(), big, "i0", big[9999], true);
      best = Math.min(best, performance.now() - t0);
      expect(all.marked.size).toBe(10000);
    }
    expect(best).toBeLessThan(50);
  });
});

describe("withLatest", () => {
  it("puts a new item on top, takes the finished analysis and keeps the pages already loaded", () => {
    const before = [item("c"), item("b"), item("a")];
    const analyzed = item("c", { channel_or_artist: "Canal" });
    const list = withLatest(before, [item("e"), item("d"), analyzed]);
    expect(list.map((e) => e.id)).toEqual(["e", "d", "c", "b", "a"]);
    expect(list[2]).toBe(analyzed);
    expect(list[4]).toBe(before[2]);
  });
});

describe("originParts", () => {
  it("drops empty values so no separator is left alone", () => {
    expect(originParts(item("a", { channel_or_artist: "", platform_name: "YouTube" }))).toEqual(["YouTube"]);
    expect(originParts(item("a", { channel_or_artist: "  ", platform_name: "" }))).toEqual([]);
  });
  it("does not repeat the platform when the channel already names it", () => {
    expect(originParts(item("a", { channel_or_artist: "SoundCloud", platform_name: "SoundCloud" }))).toEqual(["SoundCloud"]);
    expect(originParts(item("a", { channel_or_artist: "Tame Impala", platform_name: "YouTube" }))).toEqual(["Tame Impala", "YouTube"]);
  });
});

describe("isFresh", () => {
  const now = Date.parse("2026-12-22T12:00:00Z");
  it("marks items from the last 24 hours that were never opened", () => {
    expect(isFresh(item("a"), new Set(), now)).toBe(true);
    expect(isFresh(item("a"), new Set(["a"]), now)).toBe(false);
    expect(isFresh(item("a", { created_at: "2026-12-21T11:00:00Z" }), new Set(), now)).toBe(false);
  });
});

describe("touchOpened", () => {
  it("puts the item first, without repeats, and keeps 500 at most", () => {
    expect(touchOpened(["x", "a", "y"], "a")).toEqual(["a", "x", "y"]);
    const long = Array.from({ length: 600 }, (_, i) => "i" + i);
    expect(touchOpened(long, "new")).toHaveLength(500);
    expect(touchOpened(long, "new")[0]).toBe("new");
  });
});

describe("listState", () => {
  it("waits for the first answer before saying the Library is empty", () => {
    expect(listState({ loaded: false, error: "", count: 0, filtered: false })).toBe("loading");
  });
  it("tells an error, an empty Library and a search with no result apart", () => {
    expect(listState({ loaded: true, error: "unavailable", count: 0, filtered: false })).toBe("error");
    expect(listState({ loaded: true, error: "", count: 0, filtered: false })).toBe("empty");
    expect(listState({ loaded: true, error: "", count: 0, filtered: true })).toBe("none");
    expect(listState({ loaded: true, error: "", count: 3, filtered: true })).toBe("list");
  });
  it("keeps the loaded list visible when a later page fails", () => {
    expect(listState({ loaded: true, error: "unavailable", count: 3, filtered: false })).toBe("list");
  });
});
