import { describe, expect, it } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { Chip } from "./Primitives";
import { Slider } from "./Slider";
import { DateField } from "./DateField";

const noop = () => {};
const pt = (p: string) => p;

describe("accessibility of the shared controls (visual audit 2.0.0)", () => {
  it("a selection chip tells its state", () => {
    expect(renderToStaticMarkup(<Chip active>MP4</Chip>)).toContain('aria-pressed="true"');
    expect(renderToStaticMarkup(<Chip active={false}>MP3</Chip>)).toContain('aria-pressed="false"');
    expect(renderToStaticMarkup(<Chip>Ação</Chip>)).not.toContain("aria-pressed");
  });

  it("every slider thumb has a name", () => {
    const one = renderToStaticMarkup(<Slider value={[40]} min={0} max={100} onValueChange={noop} ariaLabel="Intensidade" />);
    expect(one).toContain('aria-label="Intensidade"');
    const range = renderToStaticMarkup(
      <Slider value={[2, 8]} min={0} max={10} onValueChange={noop} ariaLabel="Trecho" thumbLabels={["Início", "Fim"]} />,
    );
    expect(range).toContain('aria-label="Início"');
    expect(range).toContain('aria-label="Fim"');
  });

  it("an empty date field shows the format and the reader hears label and value", () => {
    const empty = renderToStaticMarkup(<DateField w={pt} kind="time" value="" set={noop} label="De" />);
    expect(empty).toContain('aria-label="De, vazio"');
    expect(empty).toContain('data-empty="true"');
    expect(empty).toContain(">hh:mm</span>");
    const filled = renderToStaticMarkup(<DateField w={pt} kind="time" value="23:00" set={noop} label="De" />);
    expect(filled).toContain('aria-label="De, 23:00"');
    expect(filled).not.toContain("data-empty");
    const day = renderToStaticMarkup(<DateField w={pt} kind="date" value="" set={noop} label="Data" />);
    expect(day).toContain(">dd/mm/aaaa</span>");
  });
});

describe("detail pass", () => {
  it("NumberField is a 36/12 form field unless the row is dense", async () => {
    const { NumberField } = await import("./NumberField");
    expect(renderToStaticMarkup(<NumberField value={1} onChange={noop} label="x" />)).not.toContain("data-size");
    expect(renderToStaticMarkup(<NumberField value={1} onChange={noop} label="x" size="sm" />)).toContain(
      'data-size="sm"',
    );
  });

  it("PathPreview is styled by its class, with a static variant without hover", async () => {
    const { PathPreview } = await import("./Primitives");
    const html = renderToStaticMarkup(<PathPreview path="C:/Vídeos" onClick={noop} />);
    expect(html).toContain('class="ui-path"');
    expect(html).not.toContain("padding:7px");
    expect(renderToStaticMarkup(<PathPreview path="C:/Vídeos" />)).toContain('data-static=""');
  });
});
