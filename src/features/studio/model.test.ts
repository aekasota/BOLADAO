import { describe, it, expect } from "vitest";
import { sizeBytes, makePlans, full, droppedLinks, Asset } from "./model";
describe("Oficina", () => {
  it("reconhece o link que o GTK entrega como se fosse arquivo", () => {
    expect(droppedLinks(["https://www.youtube.com/watch?v=abc&list=PL1"])).toBe("https://www.youtube.com/watch?v=abc&list=PL1");
    expect(droppedLinks(["https://site.com/meu vídeo", "http://b.com/x"], true)).toBe("https://site.com/meu%20v%C3%ADdeo\nhttp://b.com/x");
    expect(droppedLinks(["/home/ana/https.mp4", "C:\\Vídeos\\a.mp4"])).toBeNull();
    expect(droppedLinks([])).toBeNull();
  });
  it("não codifica de novo o link que o Windows entrega pronto", () => {
    const link = "https://site.com/meu%20v%C3%ADdeo?v=a%3D%26b";
    expect(droppedLinks([link, "http://b.com/x"], false)).toBe(link + "\nhttp://b.com/x");
  });
  it("usa MB e GB decimais sem ambiguidades", () => {
    expect(sizeBytes("24,5", "MB")).toBe(24500000);
    expect(sizeBytes("1", "GB")).toBe(1000000000);
    for (const s of ["", "0", "1,2.3", "-1", "NaN", "Infinity"]) expect(sizeBytes(s, "MB")).toBeNull();
  });
  it("preserva exceções por trecho ao reordenar sem vazar tags para a união", () => {
    const base = full({ path: "música.mp3", duration: 4 } as Asset);
    const fields = { artist: "Grupo", title: "Geral", cover: "grupo.png" };
    const chosen = { ...base, tags: { title: "Faixa 🎧", cover: "solo.png" } };
    const batch = makePlans([chosen, base], ["mp3"], false, fields, null);
    expect(batch[0]).toMatchObject({ title: "Faixa 🎧", artist: "Grupo", cover: "solo.png" });
    expect(batch[1]).toMatchObject(fields);
    expect(makePlans([base, chosen], ["mp3"], false, fields, null)[1]).toMatchObject(chosen.tags);
    expect(makePlans([chosen, base], ["mp3"], true, fields, null)[0]).toMatchObject(fields);
  });
  it("mantém a ordem de cinco cortes e separa o limite do áudio", () => {
    const cuts = Array.from({ length: 5 }, (_, i) => ({
      ...full({ path: "filme.mov", duration: 10 } as Asset),
      start: i,
      end: i + 1,
    }));
    const recipes = { mp3: { amount: "", unit: "MB", opts: { outputName: "{n}-{format}" } } };
    const batch = makePlans(cuts, ["mp4", "mp3"], false, { mute: true }, 8000000, recipes);
    expect(batch).toHaveLength(10);
    expect(batch[9]).toMatchObject({ name: "05-mp3", mute: false, limit: null });
    expect(batch[8]).toMatchObject({ name: "filme", mute: true, limit: 8000000 });
    expect(makePlans(cuts, ["mp4"], true, {}, null)[0].parts.map((p) => p.start)).toEqual([0, 1, 2, 3, 4]);
  });
  it("um nome digitado é literal; só o modelo troca {n} e {format}", () => {
    const cut = { ...full({ path: "a.mp3", duration: 4 } as Asset), label: "100% {n} – ação {format}" };
    expect(makePlans([cut], ["mp3"], false, {}, null)[0].name).toBe("100% {n} – ação {format}");
    const recipes = { mp3: { amount: "", unit: "MB", opts: { outputName: "100% {n} – {format}" } } };
    expect(makePlans([cut], ["mp3"], false, {}, null, recipes)[0].name).toBe("100% 01 – mp3");
  });
  it("a união tem nome próprio, não o do primeiro trecho", () => {
    const a = full({ path: "C:\\v\\praia.mp4", duration: 9 } as Asset);
    const b = full({ path: "/v/serra.mov", duration: 9 } as Asset);
    const c = full({ path: "/v/rio.mkv", duration: 9 } as Asset);
    const first = { ...a, label: "praia 2", start: 3 };
    expect(makePlans([first, a], ["mp4"], true, {}, null)[0].name).toBe("praia");
    expect(makePlans([first, b], ["mp4"], true, {}, null)[0].name).toBe("praia + serra");
    expect(makePlans([first, b, c], ["mp4"], true, {}, null)[0].name).toBe("praia + serra + …");
    expect(makePlans([first, b], ["mp4"], true, { outputName: "Viagem {n}" }, null)[0].name).toBe("Viagem 01");
    expect(makePlans([first, b], ["mp4"], true, { outputName: "Viagem" }, null)[0]).not.toHaveProperty("outputName");
    // Separate outputs keep each cut's own name.
    expect(makePlans([first, b], ["mp4"], false, { outputName: "Viagem" }, null).map((p) => p.name)).toEqual([
      "praia 2",
      "serra",
    ]);
  });
});

import { outputKey, history, commit, undo, redo, trackOf, markAt, MAX_PLANS, gifTooLong, UNDO_LIMIT } from "./model";
import type { Cut } from "./model";
it("a exceção de nome segue o trecho, não os tempos nem a posição", () => {
  const asset = { path: "a.mp4", duration: 10 } as Asset;
  const [one, two] = [full(asset), full(asset)];
  expect(one.id).not.toBe(two.id);
  const before = outputKey([one, two], false, ["mp4", "mp3"], 3);
  const moved = [two, { ...one, start: 1.01, end: 9.5 }];
  expect(outputKey(moved, false, ["mp4", "mp3"], 1)).toBe(before);
  expect(outputKey(moved, true, ["mp4", "mp3"], 1)).toBe(outputKey([one], true, ["mp4", "mp3"], 1));
  expect(outputKey(moved, false, ["mp4", "mp3"], 1)).not.toBe(outputKey(moved, false, ["mp4", "mp3"], 0));
});
it("mesclar herda a identidade do trecho que fica", () => {
  const asset = { path: "a", duration: 10 } as Asset;
  const [x, y] = [{ ...full(asset), start: 0, end: 4 }, { ...full(asset), start: 3, end: 6 }];
  expect(mergeOverlaps([x, y]).map((c) => c.id)).toEqual([x.id]);
});
it("adicionar arquivos entra no desfazer sem apagar edições feitas durante a análise", () => {
  const asset = { path: "a.mp4", duration: 10 } as Asset;
  const opened = commit(history<Cut[]>([], true), [full(asset)]);
  expect(opened.past).toHaveLength(0);
  const edited = commit(opened, [{ ...opened.present[0], start: 2 }]);
  // "Add" resolves later and appends to what is there now, not to the list from when it began.
  const added = commit(edited, (prev) => [...prev, full({ ...asset, path: "b.mp4" })]);
  expect(added.present.map((c) => [c.asset.path, c.start])).toEqual([["a.mp4", 2], ["b.mp4", 0]]);
  const back = undo(added);
  expect(back.present).toBe(edited.present);
  expect(redo(back).present).toBe(added.present);
  expect(undo(undo(back)).present).toBe(opened.present);
  expect(undo(opened)).toBe(opened);
  const merged = commit(added, mergeOverlaps);
  expect(undo(merged).present).toBe(added.present);
  let long = opened;
  for (let i = 0; i < 140; i++) long = commit(long, [{ ...opened.present[0], start: i / 100 }]);
  expect(long.past.length).toBe(UNDO_LIMIT);
});
it("GIF com no máximo 60 s depois da velocidade", () => {
  const long = { ...full({ path: "a.mp4", duration: 120, video: "h264" } as Asset), end: 90 };
  expect(gifTooLong(makePlans([long], ["gif"], false, { speed: 1 }, null))).toBe(true);
  expect(gifTooLong(makePlans([long], ["gif"], false, { speed: 2 }, null))).toBe(false);
  expect(gifTooLong(makePlans([long], ["mp4"], false, { speed: 1 }, null))).toBe(false);
  expect(gifTooLong(makePlans([{ ...long, end: 60 }], ["gif"], false, { speed: 1 }, null))).toBe(false);
});
it("envia o alvo de LUFS só quando a normalização está ligada", () => {
  const part = full({ path: "a.wav", duration: 5 } as Asset);
  expect(makePlans([part], ["mp3"], false, { normalize: true, loudness: -14 }, null)[0]).toMatchObject({ loudness: -14 });
  expect(makePlans([part], ["mp3"], false, { normalize: true, loudness: -23 }, null)[0]).toMatchObject({ loudness: -23 });
  // The backend default (−16) and a disabled normalization send no target at all.
  expect(makePlans([part], ["mp3"], false, { normalize: true, loudness: -16 }, null)[0]).not.toHaveProperty("loudness");
  expect(makePlans([part], ["mp3"], false, { normalize: false, loudness: -23 }, null)[0]).not.toHaveProperty("loudness");
});
it("limita a faixa de áudio e a folga de 0,01 s", () => {
  expect(trackOf(2, { audio: ["aac", "ac3"] })).toBe(0);
  expect(trackOf(1, { audio: ["aac", "ac3"] })).toBe(1);
  expect(trackOf(-1, { audio: ["aac"] })).toBe(0);
  const cut = { start: 2, end: 10 };
  expect(markAt(cut, "start", 9.995)).toBeNull();
  expect(markAt(cut, "start", 9.99)).toEqual({ start: 9.99 });
  expect(markAt(cut, "end", 2.005)).toBeNull();
  expect(markAt(cut, "end", 2.01)).toEqual({ end: 2.01 });
  expect(MAX_PLANS).toBe(256);
});

import { hasOverlaps, mergeOverlaps } from "./model";
it("mescla apenas interseções da mesma fonte preservando a ordem escolhida", () => {
  const asset = { path: "a", duration: 10 } as Asset;
  const parts = [
    [6, 8],
    [0, 2],
    [4, 7],
    [3, 5],
  ].map(([start, end]) => ({ ...full(asset), start, end }));
  expect(hasOverlaps(parts)).toBe(true);
  expect(mergeOverlaps(parts).map((c) => [c.start, c.end])).toEqual([
    [3, 8],
    [0, 2],
  ]);
  expect(hasOverlaps([parts[0], { ...parts[0], asset: { ...asset, path: "b" } }])).toBe(false);
});

it("mantém receitas independentes mesmo ao reordenar saídas",()=>{
 const part=full({path:"vídeo.mp4",duration:5} as Asset);
 const recipes={mp4:{amount:"12,5",unit:"MB",opts:{mute:true,outputName:"{format}-{n}",fps:25}}};
 const result=makePlans([part],["mp3","mp4"],false,{bitrate:192},null,recipes);
 expect(result[0]).toMatchObject({bitrate:192,name:"vídeo",limit:null});
 expect(result[1]).toMatchObject({fps:25,mute:true,name:"mp4-01",limit:12500000});
 expect(result[1]).not.toHaveProperty("outputName");
});

import {
  uniqueLabel,
  insertAfter,
  relink,
  forkRecipe,
  planSeconds,
  clock,
  gifTrim,
  appendCuts,
  MAX_CUTS,
  blocker,
  mapHistory,
} from "./model";

describe("histórico do editor", () => {
  it("o estado vazio de abertura nunca vira passo de desfazer", () => {
    const h = commit(history({ n: 0 }, true), { n: 1 });
    expect(h.past).toEqual([]);
    expect(h.present).toEqual({ n: 1 });
    expect(commit(h, { n: 2 }).past).toEqual([{ n: 1 }]);
  });
  it("digitar no mesmo campo junta as teclas em um passo; outro campo abre outro passo", () => {
    let h = history({ name: "" });
    for (const name of ["V", "Vi", "Via", "Viag"]) h = commit(h, { name }, "label:1");
    expect(h.past).toEqual([{ name: "" }]);
    h = commit(h, { name: "Viag 2" }, "label:2");
    expect(h.past.map((x) => x.name)).toEqual(["", "Viag"]);
    // Depois de desfazer, a próxima tecla começa um passo novo, mesmo no mesmo campo.
    h = undo(h);
    h = commit(h, { name: "ViagX" }, "label:1");
    expect(h.past.map((x) => x.name)).toEqual(["", "Viag"]);
    // Uma ação sem grupo nunca se junta à anterior.
    h = commit(commit(h, { name: "a" }), { name: "b" });
    expect(h.past.map((x) => x.name)).toEqual(["", "Viag", "ViagX", "a"]);
  });
  it("aplica uma troca a todos os estados guardados", () => {
    const h = undo(commit(commit(history(1), 2), 3));
    const m = mapHistory(h, (n) => n * 10);
    expect([m.past, m.present, m.future]).toEqual([[10], 20, [30]]);
  });
});

describe("trechos", () => {
  const asset = { path: "C:\\v\\praia.mp4", duration: 40 } as Asset;
  it("um trecho novo ou duplicado ganha o próximo número livre do nome", () => {
    const a = { ...full(asset), label: "praia" };
    const b = { ...full(asset), label: "praia 2" };
    expect(uniqueLabel([a], "praia")).toBe("praia 2");
    expect(uniqueLabel([a, b], "praia 2")).toBe("praia 3");
    expect(uniqueLabel([a, b, { ...a, label: "praia 4" }], "praia")).toBe("praia 3");
    expect(uniqueLabel([], "Show ao vivo 2026")).toBe("Show ao vivo 2026 2");
  });
  it("insere logo depois do trecho atual", () => {
    const [a, b, c] = [1, 2, 3].map((n) => ({ ...full(asset), label: String(n) }));
    expect(insertAfter([a, b], 0, c).map((x) => x.label)).toEqual(["1", "3", "2"]);
    expect(insertAfter([a, b], 1, c).map((x) => x.label)).toEqual(["1", "2", "3"]);
  });
  it("abre no máximo 64 trechos e conta os que ficaram de fora", () => {
    const many = Array.from({ length: 62 }, () => full(asset));
    const { parts, dropped } = appendCuts(many, [full(asset), full(asset), full(asset), full(asset)]);
    expect(MAX_CUTS).toBe(64);
    expect(parts).toHaveLength(64);
    expect(dropped).toBe(2);
  });
  it("religa um arquivo que mudou: tempos dentro da duração nova e o trecho inteiro acompanha", () => {
    const whole = full(asset);
    const late = { ...full(asset), start: 35, end: 39 };
    const other = full({ ...asset, path: "b.mp4" });
    const fresh = { ...asset, duration: 30, token: "novo" };
    const [w, l, o] = relink([whole, late, other], fresh);
    expect([w.start, w.end, w.asset.token, w.id]).toEqual([0, 30, "novo", whole.id]);
    expect(l.end).toBe(30);
    expect(l.end - l.start).toBeGreaterThanOrEqual(0.01);
    expect(l.start).toBeLessThan(30);
    expect(o).toBe(other);
  });
  it("encurta para 60 s só os trechos do GIF que passam do limite, depois da velocidade", () => {
    const long = { ...full({ ...asset, duration: 200 }), start: 10, end: 150 };
    const short = { ...full(asset), start: 0, end: 20 };
    const [a, b] = gifTrim([long, short], 2);
    expect(a.end).toBe(130);
    expect(b).toBe(short);
  });
});

describe("saídas", () => {
  it("um ajuste próprio de formato não herda o nome da união", () => {
    const parts = ["a.mp4", "b.mp4"].map((path) => full({ path, duration: 5 } as Asset));
    const shared = { opts: { outputName: "Viagem" }, amount: "", unit: "MB" };
    const recipes = { mp4: forkRecipe(shared) };
    expect(recipes.mp4.opts.outputName).toBe("");
    expect(shared.opts.outputName).toBe("Viagem");
    expect(makePlans(parts, ["mp4"], false, shared.opts, null, recipes).map((p) => p.name)).toEqual(["a", "b"]);
    expect(makePlans(parts, ["mp4"], true, shared.opts, null, recipes)[0].name).toBe("Viagem");
  });
  it("mede a duração de cada saída depois da velocidade", () => {
    const parts = [{ ...full({ path: "a", duration: 9 } as Asset), start: 1, end: 5 }];
    expect(planSeconds({ speed: 2, parts })).toBe(2);
    expect(planSeconds({ parts: [...parts, ...parts] })).toBe(8);
  });
  it("diz por que não dá para enfileirar, na ordem em que a pessoa resolve", () => {
    const ok = { formats: 1, plans: 2, invalidCut: -1, invalidSize: false, gif: false, warning: "", root: "C:\\v" };
    expect(blocker(ok)).toBeNull();
    expect(blocker({ ...ok, formats: 0, plans: 0 })).toEqual({ code: "formats" });
    expect(blocker({ ...ok, invalidCut: 3 })).toEqual({ code: "cut", index: 3 });
    expect(blocker({ ...ok, plans: 300 })).toEqual({ code: "plans" });
    expect(blocker({ ...ok, gif: true })).toEqual({ code: "gif" });
    expect(blocker({ ...ok, invalidSize: true })).toEqual({ code: "size" });
    expect(blocker({ ...ok, warning: "Confira" })).toEqual({ code: "warning" });
    expect(blocker({ ...ok, root: "" })).toEqual({ code: "folder" });
    expect(blocker({ ...ok, past: true })).toEqual({ code: "time" });
  });
});

import { outputLine } from "./model";
describe("linha de cada saída (describe_plans)", () => {
  const video = {
    name: "Clipe.mp4",
    note: "Converter imagem e som",
    seconds: 10,
    limit: 25000000,
    kbps: 18640,
    codec: "hevc",
    height: 720,
    fps: 30,
    estimate_bytes: null,
  };
  const S = "\u00a0";
  it("monta a linha com as unidades e o separador do idioma", () => {
    expect(outputLine(video, "pt")).toBe(`Converter imagem e som · 0:10,00 · HEVC · ≤${S}720p · 30${S}fps · ≈${S}18.640${S}kbps · ≤${S}25,0${S}MB`);
    expect(outputLine(video, "en")).toBe(`Converter imagem e som · 0:10.00 · HEVC · ≤${S}720p · 30${S}fps · ≈${S}18,640${S}kbps · ≤${S}25.0${S}MB`);
  });
  it("mostra a estimativa do áudio e omite o que não existe", () => {
    const audio = { ...video, note: "Converter áudio", seconds: 3725.4, limit: null, kbps: null, codec: null, height: null, fps: null, estimate_bytes: 1234567 };
    expect(outputLine(audio, "es")).toBe(`Converter áudio · 1:02:05,40 · ≈${S}1,2${S}MB`);
    expect(outputLine({ ...audio, estimate_bytes: null }, "pt")).toBe("Converter áudio · 1:02:05,40");
  });
  it("usa os nomes dos codecs da interface e base 1000 em KB, MB e GB", () => {
    const base = { ...video, kbps: null, height: null, fps: null };
    expect(outputLine({ ...base, codec: "h264", limit: 1.5e9 }, "pt")).toBe(`Converter imagem e som · 0:10,00 · H.264 · ≤${S}1,50${S}GB`);
    expect(outputLine({ ...base, codec: "av1", limit: 700000 }, "pt")).toBe(`Converter imagem e som · 0:10,00 · AV1 · ≤${S}700${S}KB`);
    expect(outputLine({ ...base, codec: null, limit: 150e6 }, "pt")).toBe(`Converter imagem e som · 0:10,00 · ≤${S}150${S}MB`);
  });
});

import { encoderName, cpuReasonText } from "./model";
describe("encoder de cada saída (política única do backend)", () => {
  const S = "\u00a0";
  const row = {
    name: "Clipe.mp4",
    note: "Converter imagem e som",
    seconds: 10,
    limit: null,
    kbps: null,
    codec: null,
    height: null,
    fps: null,
    estimate_bytes: null,
    encoder: "hevc_nvenc",
    cpu_reason: null,
  };
  it("dá nome legível ao encoder", () => {
    expect(["h264_nvenc", "hevc_nvenc", "av1_nvenc"].map(encoderName)).toEqual(["NVENC", "NVENC", "NVENC"]);
    expect(["libx264", "libx265", "libsvtav1", "libvpx-vp9"].map(encoderName)).toEqual(["x264", "x265", "SVT-AV1", "VP9"]);
    expect(["h264_qsv", "hevc_amf", "h264_videotoolbox", "h264_vaapi"].map(encoderName)).toEqual(["Quick Sync", "AMF", "VideoToolbox", "VA-API"]);
    expect(encoderName("algo_novo")).toBe("algo_novo");
  });
  it("põe o encoder ao lado do codec e deduz o codec do encoder quando ele é automático", () => {
    expect(outputLine(row, "pt")).toBe("Converter imagem e som · 0:10,00 · HEVC · NVENC");
    expect(outputLine({ ...row, encoder: "libx264", limit: 25e6 }, "pt")).toBe(`Converter imagem e som · 0:10,00 · H.264 · x264 · ≤${S}25,0${S}MB`);
    expect(outputLine({ ...row, codec: "av1", encoder: "libsvtav1" }, "en")).toBe("Converter imagem e som · 0:10.00 · AV1 · SVT-AV1");
  });
  it("explica por que a saída vai para a CPU, nos três idiomas", () => {
    expect(cpuReasonText("size_limit", "pt")).toBe("Na CPU: o limite de tamanho exige duas passadas.");
    expect(cpuReasonText("gpu_off", "pt")).toBe("Na CPU: a GPU está desligada para este arquivo.");
    expect(cpuReasonText("no_hardware", "pt")).toBe("Na CPU: esta GPU não tem encoder para este formato.");
    expect(cpuReasonText("size_limit", "en")).toMatch(/^On the CPU: /);
    expect(cpuReasonText("gpu_off", "es")).toMatch(/^En la CPU: /);
    expect(cpuReasonText(null, "pt")).toBe("");
    expect(["pt", "en", "es"].map((l) => cpuReasonText("checking", l as "pt"))).toEqual([
      "Na CPU: a verificação da GPU não terminou a tempo.",
      "On the CPU: the GPU check didn't finish in time.",
      "En la CPU: la comprobación de la GPU no terminó a tiempo.",
    ]);
  });
});

import { studioError } from "./model";
describe("erros da Oficina", () => {
  it("lê o objeto do backend com código, mensagem e caminho", () => {
    const e = { code: "source_changed", message: "O arquivo mudou.", path: "C:\\v\\praia.mp4" };
    expect(studioError(e)).toEqual(e);
    expect(studioError({ code: "busy", message: "Aguarde." })).toEqual({ code: "busy", message: "Aguarde." });
    expect(studioError({ code: "gpu_encoder_failed", message: "O encoder falhou." }).code).toBe("gpu_encoder_failed");
  });
  it("aceita a mensagem antiga em texto como inválida, sem perder o texto", () => {
    expect(studioError("Confira o arquivo.")).toEqual({ code: "invalid", message: "Confira o arquivo." });
    expect(studioError(new Error("falhou"))).toEqual({ code: "invalid", message: "falhou" });
  });
  it("nunca mostra [object Object]: código desconhecido vira inválido e lixo vira mensagem vazia", () => {
    expect(studioError({ code: "novo_codigo", message: "Algo." })).toEqual({ code: "invalid", message: "Algo." });
    for (const junk of [null, undefined, 42, {}, { code: 1 }, { message: 2 }]) {
      const e = studioError(junk);
      expect(e.code).toBe("invalid");
      expect(e.message).not.toMatch(/object/);
    }
  });
});

import { timeEdited } from "./model";
it("sair de um campo de tempo sem mudar o texto não reescreve o tempo mais preciso do trecho", () => {
  // The field shows centiseconds; a mark set by I can have microseconds.
  expect(timeEdited(12.345678, 12.35)).toBe(false);
  expect(timeEdited(12.345678, 12.34)).toBe(true);
  expect(timeEdited(12.345678, 13.35)).toBe(true);
  expect(timeEdited(0, 0.01)).toBe(true);
});

import { sameEdit } from "./model";
describe("fechar só pede confirmação com mudança líquida", () => {
  const asset = { path: "C:\\v\\praia.mp4", duration: 40, token: "a" } as Asset;
  const opened = { parts: [full(asset)], formats: ["mp4"], join: false, at: "", names: {} as Record<string, string> };
  it("ligar e desligar MP3 volta ao estado aberto", () => {
    let h = history(opened);
    h = commit(h, (d) => ({ ...d, formats: [...d.formats, "mp3"] }));
    h = commit(h, (d) => ({ ...d, formats: d.formats.filter((f) => f !== "mp3") }));
    expect(h.past.length).toBe(2);
    expect(sameEdit(opened, h.present)).toBe(true);
  });
  it("mudar o Fim de um trecho é uma mudança", () => {
    const edited = { ...opened, parts: [{ ...opened.parts[0], end: 30 }] };
    expect(sameEdit(opened, edited)).toBe(false);
    expect(sameEdit(opened, { ...opened, names: { k: "Viagem" } })).toBe(false);
    expect(sameEdit(opened, { ...opened, parts: [...opened.parts, full(asset)] })).toBe(false);
  });
  it("recarregar o mesmo arquivo (autorização nova) não conta como edição", () => {
    const reloaded = { ...opened, parts: [{ ...opened.parts[0], asset: { ...asset, token: "b" } }] };
    expect(sameEdit(opened, reloaded)).toBe(true);
  });
});

import { mediaClock } from "./model";
import { clockTime } from "../../ui/clock";
it("o relógio da reprodução avisa só quem assina, e só quando o tempo muda", () => {
  const c = mediaClock();
  let calls = 0;
  const stop = c.subscribe(() => calls++);
  c.set(1.5);
  c.set(1.5);
  expect([c.get(), calls]).toEqual([1.5, 1]);
  stop();
  c.set(2);
  expect([c.get(), calls]).toEqual([2, 1]);
});

it("tempo de edição com centésimos no separador do idioma e horas só a partir de 1 h", () => {
  expect(clock(65.25, "pt")).toBe("1:05,25");
  expect(clock(65.25, "en")).toBe("1:05.25");
  expect(clock(3725.4, "es")).toBe("1:02:05,40");
  expect(clock(0, "pt")).toBe("0:00,00");
  expect(clock(59.999, "pt")).toBe("1:00,00");
  // Hundredths at most, like the fields and the ruler (src/ui/clock.ts); milliseconds never show.
  expect(clock(7.16, "pt", 1)).toBe("0:07,2");
  expect(clock(1083.25, "pt")).toBe(clockTime(1083.25, 2, ","));
  expect(clock(1083.25, "en", 0)).toBe("18:03");
});

it("envia apenas as legendas das origens e formatos presentes na saída",()=>{
  const parts=["a.mp4","b.mp4"].map(path=>full({path,duration:5} as Asset));
  const opts={subtitles:{"a.mp4":"a.srt","b.mp4":"b.srt","old":"old.srt"}};
  const plans=makePlans(parts,["mp4","mp3"],false,opts,null);
  expect(plans.map(p=>p.subtitles)).toEqual([{"a.mp4":"a.srt"},{},{"b.mp4":"b.srt"},{}]);
  expect(makePlans(parts,["mkv"],true,opts,null)[0].subtitles).toEqual({"a.mp4":"a.srt","b.mp4":"b.srt"});
});
