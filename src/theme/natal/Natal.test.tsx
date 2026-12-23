import { afterEach, describe, expect, it, vi } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { Natal } from "./Natal";
import { Greeting } from "./StatusGreeting";
import { GREETING } from "./greeting";

afterEach(() => {
  vi.useRealTimers();
});

const christmasEve = () => {
  vi.useFakeTimers();
  vi.setSystemTime(new Date(2026, 11, 24, 20, 0, 0));
};

describe("<Natal>", () => {
  it("draws one canvas behind the interface that never takes the pointer or the screen reader", () => {
    christmasEve();
    const html = renderToStaticMarkup(<Natal enabled reduceMotion={false} paused={false} />);
    expect(html.match(/<canvas/g)).toHaveLength(1);
    expect(html).toContain('class="natal-world"');
    expect(html).toContain('aria-hidden="true"');
  });

  it("keeps the canvas with reduced motion and while paused: a still picture", () => {
    christmasEve();
    expect(renderToStaticMarkup(<Natal enabled reduceMotion paused={false} />)).toContain("natal-world");
    expect(renderToStaticMarkup(<Natal enabled reduceMotion={false} paused />)).toContain("natal-world");
  });

  it("draws nothing when off or from 3 January on", () => {
    christmasEve();
    expect(renderToStaticMarkup(<Natal enabled={false} reduceMotion={false} paused={false} />)).toBe("");
    vi.setSystemTime(new Date(2027, 0, 3, 0, 0, 0));
    expect(renderToStaticMarkup(<Natal enabled reduceMotion={false} paused={false} />)).toBe("");
  });
});

describe("<Greeting>", () => {
  it("is an image named with the greeting, drawn as paths, never as text or a tooltip", () => {
    christmasEve();
    const html = renderToStaticMarkup(<Greeting enabled reduceMotion={false} />);
    expect(html).toContain('role="img"');
    // The language comes from the app; any of the three, with its own lettering.
    const g = Object.values(GREETING).find((x) => html.includes(`aria-label="${x.label}"`));
    expect(g).toBeDefined();
    expect(html).toContain(`viewBox="0 0 ${g!.width} 21"`);
    expect(html).not.toContain("<title");
    expect(html.match(/<path/g)?.length).toBe(g!.strokes.length);
  });

  it("is gone when off or from 3 January on", () => {
    christmasEve();
    expect(renderToStaticMarkup(<Greeting enabled={false} reduceMotion={false} />)).toBe("");
    vi.setSystemTime(new Date(2027, 0, 3, 0, 0, 0));
    expect(renderToStaticMarkup(<Greeting enabled reduceMotion />)).toBe("");
  });
});
