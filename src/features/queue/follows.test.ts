import { it, expect, vi } from "vitest";
import { scan, backfill, Follow, saveFollow, checkFollow, useFollows } from "./follows";
import type { PlaylistEntryPreview } from "../../lib/ipc";

const backend = vi.hoisted(() => ({ calls: [] as string[], refuse: new Set<string>(), items: [] as unknown[] }));
vi.mock("@tauri-apps/api/core", () => ({
  invoke: async (cmd: string) => {
    backend.calls.push(cmd);
    if (backend.refuse.has(cmd)) throw "disk full";
    return cmd === "follow_summaries" ? backend.items : null;
  },
}));

it("uma gravação recusada não bloqueia a próxima consulta e oferece repetir", async () => {
  const f = { id: "yt:list", url: "https://example.org/list", paused: false, pending: [], seen: [] } as unknown as Follow;
  backend.items = [f];
  useFollows.setState({ items: [f], loaded: true, busy: "", error: false });
  backend.refuse.add("patch_follow");
  await expect(saveFollow(f.id, { title: "Nova" })).rejects.toBe("disk full");
  const failure = useFollows.getState().error;
  expect(failure && failure.kind).toBe("save");
  backend.refuse.clear();
  backend.calls.length = 0;
  await checkFollow(f.id);
  expect(backend.calls).toContain("check_follow");
  expect(useFollows.getState().error).toBe(false);
  // The retry sends the same change again.
  backend.refuse.add("patch_follow");
  await saveFollow(f.id, { title: "Outra" }).catch(() => {});
  backend.refuse.clear();
  backend.calls.length = 0;
  const again = useFollows.getState().error;
  await (again && again.retry());
  expect(backend.calls).toContain("patch_follow");
  expect(useFollows.getState().error).toBe(false);
});
it("150 + 13 sem duplicar depois de reiniciar, renomear ou reordenar", () => {
  const items = Array.from(
    { length: 163 },
    (_, i) =>
      ({ id: String(i), url: "https://example.org/" + i, title: "Música " + i }) as PlaylistEntryPreview,
  );
  const f = {
    seen: items.slice(0, 150).map((x) => x.id),
    pending: [],
    include: "musica",
    interval: 60,
  } as unknown as Follow;
  const next = scan(f, items, 6000);
  expect(next.pending).toHaveLength(13);
  const after = scan(
    JSON.parse(JSON.stringify(next)),
    items.reverse().map((i) => ({ ...i, title: "Música nova" })),
    8000,
  );
  expect(after.pending).toEqual(next.pending);
  expect(() => scan(after, [], 9000)).toThrow();
  expect(scan({ ...after, pending: [] }, items, 9100).pending).toHaveLength(0);
});

it("backfill respects ownership, pending items and missing publication dates", () => {
  const rows = Array.from(
    { length: 5 },
    (_, n) =>
      ({
        id: String(n),
        title: "a",
        url: "https://example.org/" + n,
        published: n < 4 ? "2026-01-0" + (n + 1) : null,
      }) as PlaylistEntryPreview,
  );
  const f = { pending: [rows[2]], seen: rows.map((x) => x.id), interval: 60 } as Follow;
  expect(backfill(f, rows, [false, true, false, false, false], "2026-01-02").map((x) => x.id)).toEqual(["3"]);
  expect(backfill(f, rows, [false, true, false, false, false]).map((x) => x.id)).toEqual(["0", "3", "4"]);
  expect(f.pending).toHaveLength(1);
});

import { nextCheck } from "./follows";
it("schedules the next Friday in local time without running twice",()=>{
  const f={days:[5],at:540,interval:60};
  expect(nextCheck(f,+new Date(2026,11,18,8))).toBe(+new Date(2026,11,18,9));
  expect(nextCheck(f,+new Date(2026,11,18,9))).toBe(+new Date(2026,11,25,9));
});

it("applies the publication date to future checks too",()=>{
  const f={seen:[], pending:[],since:"2026-02-01",interval:60} as unknown as Follow;
  const items=["2025-12-01",null,"2026-02-01"].map((published,i)=>({published,id:String(i),url:"https://example.com/"+i,title:"Track"} as PlaylistEntryPreview));
  expect(scan(f,items,1).pending.map(x=>x.id)).toEqual(["2"]);
});
