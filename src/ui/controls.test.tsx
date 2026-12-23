import { describe, expect, it } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { Progress } from "./Progress";
import { Disclosure } from "./Disclosure";
import { SelectableCard } from "./SelectableCard";
import { Segmented } from "./Primitives";
import { Tooltip } from "./Tooltip";
import { rateText, timeText } from "./Transport";

describe("own controls", () => {
  it("Progress is a progressbar, never <progress>, and floors the percentage", () => {
    const html = renderToStaticMarkup(<Progress value={0.429} label="Recebendo" />);
    expect(html).not.toContain("<progress");
    expect(html).toContain('role="progressbar"');
    expect(html).toContain('aria-valuenow="42"');
    expect(html).toContain('data-state="determinate"');
    expect(html).toContain("transform:translateX(42.9%)");
    expect(html).not.toContain("width:42.9%");
    const busy = renderToStaticMarkup(<Progress value={null} label="Verificando" />);
    expect(busy).toContain('data-state="indeterminate"');
    expect(busy).not.toContain("aria-valuenow");
    expect(renderToStaticMarkup(<Progress value={0.5} label="x" paused />)).toContain('data-paused="true"');
  });

  it("Disclosure is a button with aria-expanded, never <details>, and keeps closed content mounted", () => {
    const closed = renderToStaticMarkup(<Disclosure summary="Opções">conteúdo</Disclosure>);
    expect(closed).not.toContain("<details");
    expect(closed).not.toContain("<summary");
    expect(closed).toContain('aria-expanded="false"');
    expect(closed).toContain('data-state="closed"');
    expect(closed).toMatch(/hidden=""[^>]*>conteúdo</);
    const open = renderToStaticMarkup(
      <Disclosure summary="Opções" defaultOpen>
        conteúdo
      </Disclosure>,
    );
    expect(open).toContain('aria-expanded="true"');
    expect(open).not.toMatch(/hidden=""/);
    expect(renderToStaticMarkup(<Disclosure summary="x" open={false} defaultOpen>y</Disclosure>)).toContain(
      'aria-expanded="false"',
    );
  });

  it("SelectableCard shows selection without changing its box", () => {
    const off = renderToStaticMarkup(<SelectableCard selected={false} onSelect={() => {}} label="Papel">P</SelectableCard>);
    const on = renderToStaticMarkup(<SelectableCard selected onSelect={() => {}} label="Papel">P</SelectableCard>);
    expect(on).toContain('aria-pressed="true"');
    expect(off.replace('aria-pressed="false"', "")).toBe(on.replace('aria-pressed="true"', ""));
  });

  it("Segmented turned off keeps its box and takes no choice", () => {
    const options = [
      { value: "display", label: "Do monitor" },
      { value: "60", label: "60 por segundo" },
    ];
    const props = { id: "fps", value: "display", onChange: () => {}, options, label: "Quadros do fundo" };
    const on = renderToStaticMarkup(<Segmented {...props} />);
    const off = renderToStaticMarkup(<Segmented {...props} disabled />);
    expect(on).not.toContain("disabled");
    // Settings hugs the options through this class; a long option grows instead of overflowing.
    expect(on).toContain('class="ui-seg"');
    expect(on).toContain("min-height:28px");
    expect(off).toContain('aria-disabled="true"');
    expect(off.match(/<button[^>]* disabled=""/g)).toHaveLength(2);
    // Only the opacity and the cursor change: same sizes, same selection mark.
    const box = (html: string) =>
      html.replace(/ aria-disabled="true"| disabled=""|opacity:[^;"]+;?|cursor:[^;"]+;?/g, "");
    expect(box(off)).toBe(box(on));
  });

  it("Tooltip never uses title= and leaves the child alone without content", () => {
    const tip = renderToStaticMarkup(
      <Tooltip content="Reproduzir">
        <button type="button">▶</button>
      </Tooltip>,
    );
    expect(tip).not.toContain("title=");
    expect(tip).not.toContain("data-state");
    expect(tip).toContain('<button type="button"');
    expect(
      renderToStaticMarkup(
        <Tooltip content="">
          <button type="button">x</button>
        </Tooltip>,
      ),
    ).toBe('<button type="button">x</button>');
  });

  it("the player writes durations and rates like the spec", () => {
    expect(timeText(247)).toBe("4:07");
    expect(timeText(3932)).toBe("1:05:32");
    expect(timeText(Number.NaN)).toBe("0:00");
    expect(rateText(1.25, ",")).toBe("1,25×");
    expect(rateText(0.75, ".")).toBe("0.75×");
    expect(rateText(2, ",")).toBe("2×");
  });
});

describe("Bubble", () => {
  it("reserves the time on the last line and marks side, tail and failure", async () => {
    const { Bubble } = await import("./Bubble");
    const html = renderToStaticMarkup(
      <Bubble side="out" time="14:05" dateTime="2026-12-21T14:05" tail>
        {"Oi\nTudo bem?"}
      </Bubble>,
    );
    expect(html).toContain('data-side="out"');
    expect(html).toContain('data-tail="true"');
    expect(html).toContain('<span class="ui-bubble-spacer" aria-hidden="true">14:05</span>');
    expect(html).toContain('<time class="ui-bubble-time" dateTime="2026-12-21T14:05">14:05</time>');
    expect(html).toContain("Oi\nTudo bem?");
    const failed = renderToStaticMarkup(
      <Bubble side="in" time="09:00" failed>
        x
      </Bubble>,
    );
    expect(failed).toContain('data-failed="true"');
    expect(failed).not.toContain("data-tail");
  });
});

describe("OutputSummary", () => {
  it("titles its section like the neighbours: icon, label and count", async () => {
    const { OutputSummary } = await import("./OutputSummary");
    const html = renderToStaticMarkup(
      <OutputSummary w={(p) => p} outputs={[{ name: "a.mp4", format: "MP4", extras: [], mute: false }]} />,
    );
    expect(html).toContain('class="ui-disclosure output-summary"');
    expect(html).toContain('<span class="ui-section-count">· 1</span>');
    expect(html).toMatch(/<svg[^>]*aria-hidden="true"/);
  });
});
