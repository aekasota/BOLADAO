import { describe, expect, it } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { AddressMenu } from "./AddressMenu";

const noop = () => {};
const props = {
  addresses: ["192.168.100.100", "172.27.96.1"],
  value: "192.168.100.100",
  onChange: noop,
  disabled: false,
  label: "Trocar de rede",
};

describe("network picker of the Phones panel", () => {
  // The connection strip has 298 px in the compact panel: state, picker and "Abrir conexão"
  // only fit with the picker as a 28 px icon (QA geometry: 344/376/351 px > 320 with the field).
  it("in the connection strip it is an icon that still names the network", () => {
    const html = renderToStaticMarkup(<AddressMenu {...props} compact />);
    expect(html).toContain("phone-icon-28");
    expect(html).toContain('aria-label="Trocar de rede · 192.168.100.100"');
    expect(html).not.toContain(">192.168.100.100<");
  });

  it("in the empty state it is the field with the whole address", () => {
    const html = renderToStaticMarkup(<AddressMenu {...props} />);
    expect(html).toContain("phone-address");
    expect(html).not.toContain("phone-icon-28");
    expect(html).toContain(">192.168.100.100<");
    expect(html).toContain('aria-label="Trocar de rede · 192.168.100.100"');
  });
});
