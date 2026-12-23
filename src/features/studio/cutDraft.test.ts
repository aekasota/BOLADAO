import { it, expect, vi } from "vitest";
import { Asset, full, MAX_CUTS } from "./model";
import { applyMarks, draftId, marks, sources, keepLinkDraft, LINK_DRAFTS, readDrafts, writeDraft } from "./cutDraft";

function memory() {
  const data = new Map<string, string>();
  return {
    data,
    get length() {
      return data.size;
    },
    key: (i: number) => [...data.keys()][i] ?? null,
    getItem: (k: string) => data.get(k) ?? null,
    setItem: (k: string, v: string) => void data.set(k, v),
    removeItem: (k: string) => void data.delete(k),
  };
}
it("guarda no máximo 24 rascunhos de link e descarta os mais antigos", () => {
  const store = memory();
  store.setItem("boladao.link.1.legacy", "[]");
  store.setItem("boladao.other", "keep");
  for (let i = 0; i < 30; i++) keepLinkDraft(store, "boladao.link.1." + i, [[0, 10000, "a"]]);
  const drafts = [...store.data.keys()].filter((k) => k.startsWith("boladao.link.1.") && !k.endsWith("index"));
  expect(LINK_DRAFTS).toBe(24);
  expect(drafts).toHaveLength(24);
  expect(drafts).not.toContain("boladao.link.1.legacy");
  expect(drafts).not.toContain("boladao.link.1.5");
  expect(drafts).toContain("boladao.link.1.6");
  expect(store.getItem("boladao.other")).toBe("keep");
  // Saving an old draft again makes it the newest.
  keepLinkDraft(store, "boladao.link.1.6", [[0, 20000, "b"]]);
  keepLinkDraft(store, "boladao.link.1.new", [[0, 20000, "c"]]);
  expect(store.getItem("boladao.link.1.6")).toBe(JSON.stringify([[0, 20000, "b"]]));
  expect(store.getItem("boladao.link.1.7")).toBeNull();
  keepLinkDraft(store, "boladao.link.1.6");
  expect(store.getItem("boladao.link.1.6")).toBeNull();
});
it("guarda no máximo 24 conjuntos de marcações, o mais novo primeiro", () => {
  vi.stubGlobal("localStorage", memory());
  const id = (n: number) => n.toString(16).padStart(64, "0");
  for (let n = 0; n < 30; n++) writeDraft(id(n), [[0, 0, 10000]]);
  let list = readDrafts();
  expect(list).toHaveLength(24);
  expect(list[0].id).toBe(id(29));
  expect(list.map((x) => x.id)).not.toContain(id(5));
  // Saving an old set again makes it the newest; forgetting removes only that one.
  writeDraft(id(6), [[0, 0, 20000]]);
  list = readDrafts();
  expect(list[0]).toMatchObject({ id: id(6), cuts: [[0, 0, 20000]] });
  expect(list).toHaveLength(24);
  writeDraft(id(6));
  expect(readDrafts().map((x) => x.id)).not.toContain(id(6));
  vi.unstubAllGlobals();
});
it("as marcações aceitam o mesmo teto de trechos da Oficina", () => {
  const one = { path: "a.mp4", duration: 4 } as Asset;
  expect(applyMarks(Array(MAX_CUTS).fill([0, 0, 100]), [one])).toHaveLength(MAX_CUTS);
  expect(applyMarks(Array(MAX_CUTS + 1).fill([0, 0, 100]), [one])).toBeNull();
});
const asset = { path: "private/video.mp4", duration: 4, size: 12, modified: 10, token: "secret" } as Asset;
it("restaura só os tempos e a ordem, com as permissões da nova sessão", async () => {
  const b = { ...asset, path: "private/b.mp4" };
  const cuts = [{ ...full(asset), start: 1.242345, end: 3 }, full(b), full(asset)];
  const assets = sources(cuts);
  const data = marks(cuts, assets);
  const fresh = sources([full(b), full({ ...asset, token: "new" })]);
  expect(await draftId(fresh)).toBe(await draftId(assets));
  expect(await draftId(fresh)).not.toBe(await draftId([b, { ...asset, modified: 11 }]));
  expect(JSON.stringify(data)).not.toMatch(/private|secret/);
  expect(applyMarks(data, fresh)?.map((x) => [x.start, x.asset.token])).toEqual([
    [1.242345, "new"],
    [0, "secret"],
    [0, "new"],
  ]);
});
it("descarta marcas fora da duração, invertidas ou de uma origem desconhecida", () => {
  for (const input of [
    [],
    [[1, 0, 100]],
    [[0, 0, 4000001]],
    [[0, 5, 3]],
    [[0, 0, NaN]],
    [[0, -1, 10]],
    Array(65).fill([0, 0, 100]),
  ]) {
    expect(applyMarks(input, [asset])).toBeNull();
  }
});
