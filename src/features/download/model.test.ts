import { describe, expect, it } from "vitest";
import { createDefaultDownloadSpec, type DownloadSpec, type PlaylistEntryPreview, type ProbeResult } from "../../lib/ipc";
import {
  activePreset,
  audioNote,
  recheckPreview,
  clipEdge,
  languageName,
  uploadDay,
  extrasCount,
  matchesPreset,
  selectedCount,
  workshopCount,
  batchNames,
  codecWarning,
  commitDelay,
  estimatedBytes,
  hasEdits,
  outputExtension,
  rangeIndices,
  renamedPath,
  sameRect,
  scheduleAt,
  submitErrorText,
  uniqueResolutions,
  visibleEntries,
} from "./model";

const video = (o: Partial<DownloadSpec> = {}): DownloadSpec => ({ ...createDefaultDownloadSpec("video", "M", "V"), ...o });
const audio = (o: Partial<DownloadSpec> = {}): DownloadSpec => ({ ...createDefaultDownloadSpec("audio", "M", "V"), ...o });
const res = (height: number, has_h264: boolean, bytes: number, vcodecs = has_h264 ? ["avc1"] : ["av01", "vp09"]) => ({
  height, fps: 30, label: height + "p", has_hdr: false, has_h264, vcodecs, estimated_total_bytes: bytes,
});
const probe = (o: Partial<ProbeResult> = {}) =>
  ({ video_resolutions: [res(2160, false, 2e9), res(1080, true, 5e8), res(720, true, 2e8)], best_audio_bytes: 17e6, best_audio_acodec: "opus", ...o }) as ProbeResult;
const entry = (index: number, o: Partial<PlaylistEntryPreview> = {}) =>
  ({ index, id: "v" + index, url: "u" + index, title: "T" + index, uploader: null, duration_s: 60, thumb_url: null, is_short: false, is_live: false, ...o }) as PlaylistEntryPreview;

describe("outputExtension", () => {
  it("keeps m4a for an AAC original and opus otherwise", () => {
    expect(outputExtension(audio({ audio_format: "original" }), "mp4a.40.2")).toBe("m4a");
    expect(outputExtension(audio({ audio_format: "original" }), "opus")).toBe("opus");
    expect(outputExtension(audio({ audio_format: "original" }), null)).toBe("opus");
  });
  it("maps ALAC to m4a and other audio formats to themselves", () => {
    expect(outputExtension(audio({ audio_format: "alac" }), null)).toBe("m4a");
    expect(outputExtension(audio({ audio_format: "flac" }), null)).toBe("flac");
  });
  it("follows the video profile", () => {
    expect(outputExtension(video({ video_profile: "compatible" }), null)).toBe("mp4");
    expect(outputExtension(video({ video_profile: "max_quality" }), null)).toBe("mkv");
    expect(outputExtension(video({ video_profile: "custom", custom_container: "webm" }), null)).toBe("webm");
  });
});

describe("codecWarning", () => {
  it("warns when the requested height has no H.264 and offers the next H.264 below", () => {
    expect(codecWarning(video({ max_height: null }), probe())).toEqual({ requestedH: 2160, lowerH264: 1080, codecs: "AV01/VP09" });
  });
  it("stays quiet when H.264 exists, outside the compatible profile or with a re-encode", () => {
    expect(codecWarning(video({ max_height: 1080 }), probe())).toBeNull();
    expect(codecWarning(video({ max_height: null, video_profile: "max_quality" }), probe())).toBeNull();
    const reencode = video({ max_height: null });
    reencode.workshop = { ...reencode.workshop, video_reencode: { codec: "h264", quality: "high", prefer_gpu: true } };
    expect(codecWarning(reencode, probe())).toBeNull();
    expect(codecWarning(audio(), probe())).toBeNull();
    expect(codecWarning(video(), null)).toBeNull();
  });
  it("has no lower option when nothing below is H.264", () => {
    expect(codecWarning(video({ max_height: null }), probe({ video_resolutions: [res(2160, false, 1)] }))?.lowerH264).toBeNull();
  });
});

describe("estimatedBytes", () => {
  it("uses the best audio for audio and the first height at or below the cap for video", () => {
    expect(estimatedBytes(audio(), probe())).toBe(17e6);
    expect(estimatedBytes(video({ max_height: null }), probe())).toBe(2e9);
    expect(estimatedBytes(video({ max_height: 1440 }), probe())).toBe(5e8);
    expect(estimatedBytes(video({ max_height: 360 }), probe())).toBeNull();
    expect(estimatedBytes(video(), null)).toBeNull();
  });
});

describe("visibleEntries", () => {
  const list = [entry(1), entry(2, { is_short: true }), entry(3, { is_live: true })];
  it("hides Shorts and lives only when asked", () => {
    expect(visibleEntries(list, false, false).map((e) => e.index)).toEqual([1, 2, 3]);
    expect(visibleEntries(list, true, false).map((e) => e.index)).toEqual([1, 3]);
    expect(visibleEntries(list, true, true).map((e) => e.index)).toEqual([1]);
  });
});

describe("rangeIndices", () => {
  const list = [1, 2, 3, 4, 5, 7].map((i) => entry(i));
  it("selects the visible items inside the range, in either order", () => {
    expect([...rangeIndices(list, "2", "4", 7)]).toEqual([2, 3, 4]);
    expect([...rangeIndices(list, "5", "2", 7)]).toEqual([2, 3, 4, 5]);
  });
  it("opens the range to the start or the end when a side is empty", () => {
    expect([...rangeIndices(list, "", "3", 7)]).toEqual([1, 2, 3]);
    expect([...rangeIndices(list, "4", "", 7)]).toEqual([4, 5, 7]);
  });
});

describe("batchNames", () => {
  const items = [{ index: 1, title: "Intro" }, { index: 12, title: "Fim: parte/2" }];
  it("is undefined without a pattern", () => {
    expect(batchNames("  ", items, {})).toBeUndefined();
  });
  it("fills {n} with two digits and {title} with the title, made safe for the disk", () => {
    expect(batchNames("{n} - {title}", items, {})).toEqual(["01 - Intro", "12 - Fim_ parte_2"]);
  });
  it("uses the per-item exception and falls back to the index when the name is empty", () => {
    expect(batchNames("{n}", items, { 12: "Outro" })).toEqual(["01", "Outro"]);
    expect(batchNames("...", items, {})).toEqual(["1", "12"]);
  });
  it("keeps Windows' reserved names usable", () => {
    expect(batchNames("con", items, {})![0]).toBe("_con");
  });
  it("cuts a name at 120 characters", () => {
    expect(batchNames("x".repeat(130), items, {})![0]).toHaveLength(120);
  });
});

describe("audioNote", () => {
  it("names the note for each audio format family", () => {
    expect(audioNote(audio({ audio_format: "original" }))).toBe("original");
    expect(audioNote(audio({ audio_format: "mp3" }))).toBe("mp3");
    expect(audioNote(audio({ audio_format: "aiff" }))).toBe("wav");
    expect(audioNote(audio({ audio_format: "alac" }))).toBe("lossless");
    expect(audioNote(audio({ audio_format: "m4a" }))).toBeNull();
    expect(audioNote(video())).toBeNull();
  });
});

describe("uniqueResolutions", () => {
  it("keeps one chip per height, in probe order", () => {
    const list = [res(1080, true, 1), res(1080, false, 2), res(720, true, 3)];
    expect(uniqueResolutions(list).map((r) => [r.height, r.estimated_total_bytes])).toEqual([[1080, 2], [720, 3]]);
  });
});

describe("renamedPath", () => {
  it("swaps only the file stem and keeps the extension", () => {
    expect(renamedPath("C:\\V\\YouTube\\Canal\\Título [id].mp4", "Meu nome")).toBe("C:\\V\\YouTube\\Canal\\Meu nome.mp4");
    expect(renamedPath("/home/u/Vídeos/a.b.mkv", "x")).toBe("/home/u/Vídeos/x.mkv");
    expect(renamedPath("C:\\V\\a.mp4", "")).toBe("C:\\V\\a.mp4");
  });
});

describe("hasEdits", () => {
  it("is true only when a field or a list has content", () => {
    expect(hasEdits({ name: "", artist: "", clear_tags: [] })).toBe(false);
    expect(hasEdits({ name: "", artist: "", clear_tags: ["title"] })).toBe(true);
    expect(hasEdits({ name: "x", clear_tags: [] })).toBe(true);
  });
});

describe("scheduleAt", () => {
  const now = Date.parse("2026-12-22T12:00:00");
  it("is undefined without a time or when downloading now", () => {
    expect(scheduleAt("", false, now)).toBeUndefined();
    expect(scheduleAt("2026-12-22T15:00", true, now)).toBeUndefined();
  });
  it("gives the epoch second of a future local time", () => {
    expect(scheduleAt("2026-12-22T15:00", false, now)).toBe(Math.floor(Date.parse("2026-12-22T15:00") / 1000));
  });
  it("refuses a past or invalid time", () => {
    expect(scheduleAt("2026-12-22T11:59", false, now)).toBe("past");
    expect(scheduleAt("amanhã", false, now)).toBe("past");
  });
});

describe("submitErrorText", () => {
  it("reads the refusal message from a string or an object, and names the offline phone", () => {
    expect(submitErrorText("Tamanho fora do limite.", "Celular desconectado")).toBe("Tamanho fora do limite.");
    expect(submitErrorText({ code: "conflict", message: "Escolha um só." }, "x")).toBe("Escolha um só.");
    expect(submitErrorText("offline", "Celular desconectado")).toBe("Celular desconectado");
  });
});

describe("commitDelay", () => {
  it("commits at once a paste, a drop, a clear and the first character", () => {
    expect(commitDelay("", "https://a.b/c", "insertFromPaste")).toBe(0);
    expect(commitDelay("x", "https://a.b/c", "insertFromDrop")).toBe(0);
    expect(commitDelay("https://a", "", "deleteContentBackward")).toBe(0);
    expect(commitDelay("", "h", "insertText")).toBe(0);
  });
  it("commits at once a change of more than one character (autocomplete, replacement)", () => {
    expect(commitDelay("https://a", "https://abc", "insertReplacementText")).toBe(0);
  });
  it("waits while the link is typed one key at a time", () => {
    expect(commitDelay("https://you", "https://yout", "insertText")).toBeGreaterThan(0);
    expect(commitDelay("https://yout", "https://you", "deleteContentBackward")).toBeGreaterThan(0);
  });
});

describe("sameRect", () => {
  it("compares the four sides", () => {
    expect(sameRect({ x: 1, y: 2, width: 3, height: 4 }, { x: 1, y: 2, width: 3, height: 4 })).toBe(true);
    expect(sameRect({ x: 1, y: 2, width: 3, height: 4 }, { x: 1, y: 2.5, width: 3, height: 4 })).toBe(false);
    expect(sameRect(null, { x: 0, y: 0, width: 0, height: 0 })).toBe(false);
  });
});

describe("extrasCount", () => {
  it("counts the extras that change the result, so a closed panel still shows them", () => {
    expect(extrasCount(video())).toBe(0);
    expect(extrasCount(video({ subtitle_mode: "embed", sponsorblock_action: "remove", section_start_s: 10 }))).toBe(3);
    expect(extrasCount(video({ split_chapters: true, concat_playlist: true }))).toBe(2);
  });
});

describe("workshopCount", () => {
  it("counts each Oficina step that is on", () => {
    expect(workshopCount(video())).toBe(0);
    const s = video();
    s.workshop = { ...s.workshop, loudnorm_lufs: -14, speed_factor: 1.25, target_bytes: 25e6, make_gif: { fps: 15, width: 480 }, whisper: { model: "base", language: "auto" } };
    expect(workshopCount(s)).toBe(5);
  });
  it("ignores trimming silence in a video, which the job never applies there", () => {
    const s = video();
    s.workshop = { ...s.workshop, trim_silence: true };
    expect(workshopCount(s)).toBe(0);
    const a = audio();
    a.workshop = { ...a.workshop, trim_silence: true };
    expect(workshopCount(a)).toBe(1);
  });
});

describe("matchesPreset", () => {
  it("is true when the choices equal the preset, whatever the folder", () => {
    const preset = video({ max_height: 1080, output_root: "C:\\Preset" });
    expect(matchesPreset(video({ max_height: 1080, output_root: "D:\\Atual" }), preset)).toBe(true);
  });
  it("is false as soon as one choice differs", () => {
    expect(matchesPreset(video({ max_height: 720 }), video({ max_height: 1080 }))).toBe(false);
    expect(matchesPreset(audio(), video())).toBe(false);
  });
  it("does not depend on the order of the fields (the preset comes from Rust)", () => {
    const preset = video();
    const reordered = Object.fromEntries(Object.entries(preset).reverse()) as DownloadSpec;
    reordered.workshop = Object.fromEntries(Object.entries(preset.workshop).reverse()) as DownloadSpec["workshop"];
    expect(matchesPreset(reordered, preset)).toBe(true);
  });
  it("treats a missing optional field as null", () => {
    const preset = video();
    preset.workshop = { ...preset.workshop, target_bytes: null };
    const spec = video();
    delete spec.workshop.target_bytes;
    expect(matchesPreset(spec, preset)).toBe(true);
  });
});

describe("selectedCount", () => {
  it("counts only the selected items that are still visible", () => {
    const list = [entry(1), entry(2), entry(3)];
    expect(selectedCount(new Set([1, 3, 9]), list)).toBe(2);
  });
});

describe("uploadDay", () => {
  it("reads the platform date as a local day", () => {
    const ms = uploadDay("2024-11-08")!;
    expect([new Date(ms).getFullYear(), new Date(ms).getMonth(), new Date(ms).getDate()]).toEqual([2024, 10, 8]);
  });
  it("accepts the compact form and refuses anything else", () => {
    expect(new Date(uploadDay("20241108")!).getDate()).toBe(8);
    expect(uploadDay("")).toBeNull();
    expect(uploadDay(null)).toBeNull();
    expect(uploadDay("ontem")).toBeNull();
  });
});

describe("languageName", () => {
  it("names an audio track language in the app language, with a capital letter", () => {
    expect(languageName("en", "pt-BR")).toBe("Inglês");
    expect(languageName("pt-BR", "pt-BR")).toBe("Português (Brasil)");
    expect(languageName("es", "en-US")).toBe("Spanish");
  });
  it("keeps the code when it is not a language tag", () => {
    expect(languageName("!!", "pt-BR")).toBe("!!");
  });
});

describe("activePreset", () => {
  const preset = (id: string, spec: DownloadSpec) => ({ id, spec });
  it("lights at most one preset: the first that matches when two share the same choices", () => {
    const list = [preset("a", audio()), preset("compat", video({ max_height: 1080 })), preset("reels", video({ max_height: 1080 }))];
    expect(activePreset(video({ max_height: 1080 }), list)).toBe("compat");
  });
  it("is null when the choices match no preset", () => {
    expect(activePreset(video({ max_height: 480 }), [preset("a", audio())])).toBeNull();
  });
});

describe("clipEdge", () => {
  it("moves one edge of the clip and keeps the whole media as null at the ends", () => {
    expect(clipEdge(null, null, 300, "start", 12.5)).toEqual({ section_start_s: 12.5, section_end_s: null });
    expect(clipEdge(12.5, null, 300, "end", 60)).toEqual({ section_start_s: 12.5, section_end_s: 60 });
    expect(clipEdge(12.5, 60, 300, "start", 0)).toEqual({ section_start_s: null, section_end_s: 60 });
    expect(clipEdge(null, 60, 300, "end", 300)).toEqual({ section_start_s: null, section_end_s: null });
  });
  it("refuses an empty, inverted or out-of-range clip and an unchanged or cleared value", () => {
    expect(clipEdge(null, 60, 300, "start", 60)).toBeNull();
    expect(clipEdge(30, 60, 300, "end", 20)).toBeNull();
    expect(clipEdge(null, null, 300, "end", 301)).toBeNull();
    expect(clipEdge(30, 60, 300, "start", 30.001)).toBeNull();
    expect(clipEdge(30, 60, 300, "start", null)).toBeNull();
  });
});

describe("recheckPreview", () => {
  it("asks again only when the GPU test has finished and the summary still says 'checking'", () => {
    expect(recheckPreview(true, "checking")).toBe(true);
    expect(recheckPreview(false, "checking")).toBe(false);
    expect(recheckPreview(true, "size_limit")).toBe(false);
    expect(recheckPreview(true, null)).toBe(false);
    expect(recheckPreview(true, undefined)).toBe(false);
  });
});
