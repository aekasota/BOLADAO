import { describe, it, expect } from "vitest";
import { links, move, receiptKey, effectiveOptions, decimal, parseDecimal, sharedLink, outputs, PHONE_FORMATS, fileCount, formatName, MAX_FORMATS, pasteLinks } from "./order";
describe("messages", () => {
  it("offers link actions only when the whole message is one public link", () => {
    expect(sharedLink(" https://youtu.be/abc ")).toBe("https://youtu.be/abc");
    expect(sharedLink("olha https://youtu.be/abc")).toBe("");
    expect(sharedLink("https://user:pw@host/x")).toBe("");
    expect(sharedLink("file:///c:/x")).toBe("");
    expect(sharedLink("texto")).toBe("");
  });
});
describe("decimal fields follow the app language", () => {
  it("accepts comma or point and rejects anything else", () => {
    expect(parseDecimal("1,5")).toBe(1.5);
    expect(parseDecimal("1.25")).toBe(1.25);
    expect(parseDecimal(" 12 ")).toBe(12);
    expect(parseDecimal(",5")).toBe(0.5);
    for (const bad of ["", " ", "-1", "1,2,3", "1e3", "abc", "1,", "."])
      expect(parseDecimal(bad), JSON.stringify(bad)).toBeNaN();
  });
  it("prints a comma in Portuguese and Spanish and a point in English", () => {
    expect(decimal(1.5, "pt")).toBe("1,5");
    expect(decimal(1.5, "es")).toBe("1,5");
    expect(decimal(1.5, "en")).toBe("1.5");
    expect(decimal(2, "pt")).toBe("2");
    expect(decimal(1.256, "pt")).toBe("1,26");
    expect(decimal(12.3456, "en", 1)).toBe("12.3");
    expect(decimal(Number.NaN, "pt")).toBe("");
  });
  it("round-trips what it prints", () => {
    for (const lang of ["pt", "en", "es"])
      for (const n of [0, 0.1, 1.5, 59.99, 21600]) expect(parseDecimal(decimal(n, lang))).toBe(n);
  });
});
describe("mobile download intentions", () => {
  it("reuses the receipt only for identical attempts", () => {
    const first = receiptKey(undefined, "mp3");
    expect(receiptKey(first, "mp3")).toEqual(first);
    expect(receiptKey(first, "wav").id).not.toBe(first.id);
    expect(receiptKey(undefined, "mp3").id).not.toBe(first.id);
  });
  it("rejects non-web links and preserves position", () => {
    expect(links("https://test.com/a https://test.com/a file:///x")).toMatchObject({
      duplicates: 1,
      invalid: 2,
    });
    expect(links("https://user@host/path").invalid).toBe(0);
  });
  it("keeps only choices for the effective output set", () => {
    const source = { limit: 16e6, trim: true, bits: "s16", hz: 44100 };
    expect(effectiveOptions(source, "mp3", [])).toEqual({ trim: true });
    expect(effectiveOptions(source, "mp4", [])).toEqual({ limit: 16e6 });
    expect(effectiveOptions(source, "mp4", ["wav"])).toEqual(source);
  });
  it("omits labels and cut options for joined or empty selections", () => {
    expect(effectiveOptions({ cut_names: ["A"], precise: true, join: true }, "mp3", [])).toEqual({});
    expect(
      effectiveOptions(
        {
          cuts: [
            [1, 2],
            [3, 4],
          ],
          cut_names: ["A", "B"],
          join: true,
        },
        "mp3",
        [],
      ),
    ).not.toHaveProperty("cut_names");
  });
  it("joins a whole collection only without selection, cuts or batch names", () => {
    const joined = effectiveOptions(
      { concat: true, cuts: [[1, 2]], cut_names: ["A"], join: true, names: { 1: "x" }, number: true, trim: true },
      "mp3",
      [],
    );
    expect(joined).toEqual({ concat: true, trim: true });
    expect(effectiveOptions({ concat: false, trim: true }, "mp3", [])).toEqual({ trim: true });
  });
  it("does not mutate previous edits", () => {
    const old = [1, 2, 3];
    expect(move(old, 2, -1)).toEqual([1, 3, 2]);
    expect(move(old, 0, -1)).toBe(old);
    expect(old).toEqual([1, 2, 3]);
  });
});

describe("conversion formats", () => {
  it("offers the Workshop's 13 formats and no picture formats from audio", () => {
    expect(PHONE_FORMATS).toHaveLength(13);
    expect(outputs({}, { type: "video/mp4", name: "a.mp4" })).toEqual(PHONE_FORMATS);
    const audio = outputs({}, { type: "", name: "voz.m4a" });
    expect(audio).toContain("srt");
    expect(audio).not.toContain("gif");
    expect(audio).not.toContain("mp4");
    expect(outputs({ formats: ["mp3", "gif"] }, { type: "video/mp4", name: "a.mp4" })).toEqual(["mp3", "gif"]);
  });
});
describe("labels of the page", () => {
  it("counts files with the singular, the plural and its own zero", () => {
    expect(fileCount(0, "pt")).toBe("Nenhum arquivo");
    expect(fileCount(1, "pt")).toBe("1 arquivo");
    expect(fileCount(2, "pt")).toBe("2 arquivos");
    expect(fileCount(0, "en")).toBe("No files");
    expect(fileCount(1, "en")).toBe("1 file");
    expect(fileCount(12, "es")).toBe("12 archivos");
    expect(fileCount(0, "es")).toBe("Ningún archivo");
  });
  it("names every format in the app language, Custom included", () => {
    expect(formatName("custom_mp4", "pt")).toBe("MP4 · Personalizado");
    expect(formatName("custom_mkv", "es")).toBe("MKV · Personalizado");
    expect(formatName("custom_mp4", "en")).toBe("MP4 · Custom");
    expect(formatName("320", "pt")).toBe("MP3 320 kbps");
    expect(formatName("mp4", "pt")).toBe("MP4 · H.264");
    expect(formatName("gif", "pt")).toBe("GIF");
    expect(MAX_FORMATS).toBe(4);
  });
});
describe("pasting links on the phone", () => {
  it("takes the link out of a shared text, without the punctuation around it", () => {
    expect(pasteLinks("Olha esse vídeo! https://vm.tiktok.com/ZM123/ muito bom")).toBe("https://vm.tiktok.com/ZM123/");
    expect(pasteLinks("Veja (https://youtu.be/abc).")).toBe("https://youtu.be/abc");
    expect(pasteLinks("https://a.com/x_(live)")).toBe("https://a.com/x_(live)");
  });
  it("keeps links apart, whether pasted together or one after the other", () => {
    expect(pasteLinks("https://a.com/1\nhttps://a.com/2")).toBe("https://a.com/1 https://a.com/2");
    expect(pasteLinks("https://a.com/2", "https://a.com/1")).toBe("https://a.com/1 https://a.com/2");
    expect(pasteLinks("https://a.com/1", "", "https://a.com/2")).toBe("https://a.com/1 https://a.com/2");
    expect(pasteLinks("https://a.com/1", "https://")).toBe("https://a.com/1");
  });
  it("leaves a text without a link to the browser", () => {
    expect(pasteLinks("abc")).toBeUndefined();
    expect(pasteLinks("youtu.be/abc")).toBeUndefined();
  });
});
