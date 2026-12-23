import { describe, expect, it } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { StableLabel, stableOptions } from "./StableLabel";

describe("StableLabel", () => {
  it("lays out every option once and never drops the current value", () => {
    expect(stableOptions(["Selecionar", "Cancelar"], "Cancelar")).toEqual(["Selecionar", "Cancelar"]);
    expect(stableOptions(["Aplicar", "Aplicar", "Desativar"], "Aplicar")).toEqual(["Aplicar", "Desativar"]);
    expect(stableOptions(["Aplicar"], "Desativar")).toEqual(["Aplicar", "Desativar"]);
  });

  it("keeps every option in the same cell so the widest one sets the width", () => {
    const html = renderToStaticMarkup(<StableLabel options={["Selecionar", "Cancelar"]} value="Cancelar" />);
    expect(html).toBe(
      '<span class="ui-stable"><span aria-hidden="true">Selecionar</span><span>Cancelar</span></span>',
    );
  });

  it("renders the same boxes whichever option is current", () => {
    const options = ["Selecionar", "Cancelar"];
    const a = renderToStaticMarkup(<StableLabel options={options} value="Selecionar" />);
    const b = renderToStaticMarkup(<StableLabel options={options} value="Cancelar" />);
    const strip = (s: string) => s.replace(/ aria-hidden="true"/g, "");
    expect(strip(a)).toBe(strip(b));
    expect(a.match(/aria-hidden/g)).toHaveLength(1);
  });
});
