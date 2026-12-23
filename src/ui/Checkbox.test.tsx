import { describe, expect, it, vi } from "vitest";
import React from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { Checkbox, nextChecked } from "./Checkbox";

const noop = () => {};

describe("Checkbox", () => {
  it("toggles like the native control, a mixed box becoming checked", () => {
    expect(nextChecked(false)).toBe(true);
    expect(nextChecked(true)).toBe(false);
    expect(nextChecked("mixed")).toBe(true);
  });

  it("exposes the state to assistive technology", () => {
    const on = renderToStaticMarkup(<Checkbox checked onCheckedChange={noop} label="Todos" />);
    expect(on).toContain('role="checkbox"');
    expect(on).toContain('aria-checked="true"');
    expect(on).toContain(">Todos<");
    expect(renderToStaticMarkup(<Checkbox checked={false} onCheckedChange={noop} label="x" />)).toContain(
      'aria-checked="false"',
    );
    expect(renderToStaticMarkup(<Checkbox checked="mixed" onCheckedChange={noop} label="x" />)).toContain(
      'aria-checked="mixed"',
    );
  });

  it("names a box without visible text and honours disabled", () => {
    const html = renderToStaticMarkup(
      <Checkbox checked={false} onCheckedChange={noop} aria-label="Selecionar faixa" disabled />,
    );
    expect(html).toContain('aria-label="Selecionar faixa"');
    expect(html).toMatch(/<button[^>]* disabled=""/);
    expect(html).not.toContain("ui-check-label");
  });

  it("is a plain button, never a native input, with the same box in every state", () => {
    for (const checked of [true, false, "mixed"] as const) {
      const html = renderToStaticMarkup(<Checkbox checked={checked} onCheckedChange={noop} label="x" />);
      expect(html).not.toContain("<input");
      expect(html).toContain('type="button"');
      expect(html).toContain('class="ui-check-box"');
    }
  });

  it("reports the next value on click without letting the click reach the row", () => {
    const change = vi.fn();
    const stop = vi.fn();
    const element = Checkbox({ checked: "mixed", onCheckedChange: change, label: "x" }) as React.ReactElement<{
      onClick(e: { stopPropagation(): void }): void;
    }>;
    element.props.onClick({ stopPropagation: stop });
    expect(change).toHaveBeenCalledWith(true);
    expect(stop).toHaveBeenCalled();
  });
});
