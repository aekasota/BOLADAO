import { describe, expect, it } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { clockTime, isClockDraft, parseClock, stepClock } from "./clock";
import { TimeField } from "./TimeField";

const noop = () => {};

describe("clock text", () => {
  it("writes editor times with hundredths in the app language", () => {
    expect(clockTime(65.25, 2, ",")).toBe("1:05,25");
    expect(clockTime(65.25, 2, ".")).toBe("1:05.25");
    expect(clockTime(3932.5, 2, ",")).toBe("1:05:32,50");
    expect(clockTime(0, 2, ",")).toBe("0:00,00");
  });

  it("reads clocks, plain seconds and pasted times", () => {
    expect(parseClock("1:05,25")).toBe(65.25);
    expect(parseClock("1:05.25")).toBe(65.25);
    expect(parseClock("1:05:32")).toBe(3932);
    expect(parseClock("1:05:32,5")).toBe(3932.5);
    expect(parseClock("65,25")).toBe(65.25);
    expect(parseClock("65.25 s")).toBe(65.25);
    expect(parseClock("00:01:05.250")).toBe(65.25);
    expect(parseClock(" 7 ")).toBe(7);
    expect(parseClock("")).toBeNull();
    expect(parseClock("1:75")).toBeUndefined();
    expect(parseClock("1:05:60")).toBeUndefined();
    expect(parseClock("abc")).toBeUndefined();
    expect(parseClock("1,2,3")).toBeUndefined();
  });

  it("lets only time text be typed", () => {
    for (const ok of ["", "1", "1:", "1:0", "1:05,", "1:05,2", "1:05:3", "65.25 s"]) expect(isClockDraft(ok), ok).toBe(true);
    for (const bad of ["a", "1:05:32:1", "1:005", "1,2,3", "-1"]) expect(isClockDraft(bad), bad).toBe(false);
  });

  it("steps 0,01 s per arrow and 1 s with Shift, inside the limits", () => {
    expect(stepClock(65.25, 1, false)).toBe(65.26);
    expect(stepClock(65.25, -1, true)).toBe(64.25);
    expect(stepClock(0.005, -1, false)).toBe(0);
    expect(stepClock(9.995, 1, true, 0, 10)).toBe(10);
    expect(stepClock(0.1 + 0.2, 1, false)).toBe(0.31);
    expect(stepClock(null, 1, false, 2)).toBe(2);
    expect(stepClock(null, -1, false, 0, 30)).toBe(30);
  });
});

describe("TimeField", () => {
  it("is a spin button with the clock as its spoken value and the NumberField box", () => {
    const html = renderToStaticMarkup(
      <TimeField value={65.25} onChange={noop} min={0} max={120} label="Início" size="sm" />,
    );
    expect(html).toContain('class="ui-number ui-time"');
    expect(html).toContain('data-size="sm"');
    expect(html).toContain('role="spinbutton"');
    expect(html).toContain('aria-label="Início"');
    expect(html).toContain('aria-valuenow="65.25"');
    expect(html).toContain('aria-valuetext="1:05,25"');
    expect(html).toContain('value="1:05,25"');
    expect(html).toContain('spellCheck="false"');
    expect(html).not.toContain('type="number"');
  });

  it("shows an empty time as an empty field", () => {
    const html = renderToStaticMarkup(<TimeField value={null} onChange={noop} label="Fim" placeholder="Fim do vídeo" />);
    expect(html).toContain('value=""');
    expect(html).toContain('data-empty="true"');
    expect(html).toContain('placeholder="Fim do vídeo"');
    expect(html).not.toContain("aria-valuetext");
  });
});

describe("TimeField commit (blur or Enter)", () => {
  it("leaves the value alone when the text was not changed", async () => {
    const { commitTime } = await import("./TimeField");
    // 12.345678 s shows as "0:12,35"; leaving the field untouched must not round it.
    expect(commitTime("0:12,35", 12.345678, 0, Infinity, ",")).toBeUndefined();
    expect(commitTime("", null, 0, Infinity, ",")).toBeUndefined();
  });

  it("writes what the person typed, inside the limits", async () => {
    const { commitTime } = await import("./TimeField");
    expect(commitTime("0:12,30", 12.345678, 0, Infinity, ",")).toBe(12.3);
    expect(commitTime("2:00", 10, 0, 90, ",")).toBe(90);
    expect(commitTime("", 10, 0, 90, ",")).toBeNull();
    expect(commitTime("1:75", 10, 0, 90, ",")).toBeUndefined();
  });

  it("still writes when the untouched value falls outside the limits", async () => {
    const { commitTime } = await import("./TimeField");
    expect(commitTime("1:40,00", 100, 0, 90, ",")).toBe(90);
  });
});
