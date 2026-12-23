import { afterEach, describe, expect, it, vi } from "vitest";
import React from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { Windowed } from "./Windowed";

type Row = { id: string; name: string };
const rows = (n: number): Row[] => Array.from({ length: n }, (_, i) => ({ id: "r" + i, name: "Item " + i }));

afterEach(() => vi.restoreAllMocks());

describe("Windowed", () => {
  it("keys every row by its stable key in the direct path (under 60 items)", () => {
    const element = Windowed({ items: rows(3), rowKey: (r) => r.id, estimate: 30, children: (r) => <p>{r.name}</p> });
    const children = (element as React.ReactElement<{ children: React.ReactElement[] }>).props.children;
    expect(children.map((c) => c.key)).toEqual(["r0", "r1", "r2"]);
  });

  it.each([3, 59, 60, 200])("renders %i rows without a missing-key warning", (n) => {
    const error = vi.spyOn(console, "error").mockImplementation(() => undefined);
    const html = renderToStaticMarkup(
      <Windowed items={rows(n)} rowKey={(r) => r.id} estimate={30}>
        {(r) => <p>{r.name}</p>}
      </Windowed>,
    );
    expect(html).toContain("Item 0");
    expect(error.mock.calls.filter((c) => String(c[0]).includes("key"))).toEqual([]);
  });

  it("keeps the gap between rows in a short list", () => {
    const list = (gap?: number) => renderToStaticMarkup(
      <Windowed items={rows(3)} rowKey={(r) => r.id} estimate={30} gap={gap}>
        {(r) => <p>{r.name}</p>}
      </Windowed>,
    );
    expect(list(8)).toContain("gap:8px");
    expect(list()).toBe("<p>Item 0</p><p>Item 1</p><p>Item 2</p>");
  });

  it("keys the virtualized rows by the same stable key", () => {
    const html = renderToStaticMarkup(
      <Windowed items={rows(80)} rowKey={(r) => r.id} estimate={30}>
        {(r) => <p>{r.name}</p>}
      </Windowed>,
    );
    expect(html).toContain('data-windowed="80"');
    expect(html).toContain('data-row="r0"');
    expect(html).toContain('data-row="r79"');
  });
});

describe("Windowed first render", () => {
  it("assumes no viewport height: it renders only the ends until the scroller is measured", () => {
    const html = renderToStaticMarkup(
      <Windowed items={rows(200)} rowKey={(r) => r.id} estimate={30}>
        {(r) => <p>{r.name}</p>}
      </Windowed>,
    );
    expect(html.match(/data-row=/g)).toHaveLength(2);
    expect(html).toContain('data-row="r0"');
    expect(html).toContain('data-row="r199"');
    expect(html).not.toContain('data-row="r10"');
  });
});

describe("Windowed min", () => {
  it("keeps the 60-item threshold by default and lets a list virtualize sooner", () => {
    const list = (min?: number) =>
      renderToStaticMarkup(
        <Windowed items={rows(20)} rowKey={(r) => r.id} estimate={30} min={min}>
          {(r) => <p>{r.name}</p>}
        </Windowed>,
      );
    expect(list()).not.toContain("data-windowed");
    expect(list(10)).toContain('data-windowed="20"');
  });
});
