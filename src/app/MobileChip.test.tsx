import { describe, expect, it, vi } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import type { MobileStatus, PhoneSession } from "../lib/ipc";

// A server render reads a store's initial state; this one reads the status each test sets.
const live = vi.hoisted(() => ({ status: {} as MobileStatus }));
vi.mock("../stores/mobileStore", async (actual) => {
  const store = await actual<typeof import("../stores/mobileStore")>();
  const useMobile = Object.assign(
    <T,>(select?: (s: MobileStatus) => T) => (select ? select(live.status) : live.status),
    { getState: () => live.status, setState: () => {}, subscribe: () => () => {} },
  );
  return { ...store, useMobile };
});
const { Destination, MobileChip, ShareButton } = await import("./MobileChip");

// The language of the test runner (Node) is English.
const NAMES = ["Celular da Ana", "iPhone do Bruno", "Galaxy da Carla", "Moto do Davi"];
const phone = (i: number): PhoneSession => ({
  device: `s${i}`,
  name: NAMES[i],
  since: i,
  away: false,
  count: 0,
  phone: `c${i}`,
  reviews: [],
  linkReview: null,
  exchange: { batches: [] },
});
const connect = (n: number) => {
  live.status = { url: "http://192.168.0.10:51888", limit: 4, phones: Array.from({ length: n }, (_, i) => phone(i)) };
};
const noop = () => {};

describe("status-bar chip", () => {
  it("names the only phone and shows one phone", () => {
    connect(1);
    const html = renderToStaticMarkup(<MobileChip />);
    expect(html).toContain('aria-label="Phones · Celular da Ana connected"');
    expect(html).toContain("lucide-smartphone");
  });

  it("counts three and shows two phones, in the same icon chip", () => {
    connect(3);
    const html = renderToStaticMarkup(<MobileChip />);
    expect(html).toContain('aria-label="Phones · 3 connected"');
    expect(html).not.toContain("lucide-smartphone");
    expect(html).toContain("status-chip status-chip-icon");
  });
});

describe("Send to phone: destination", () => {
  it("with one phone stays the two buttons of before", () => {
    connect(1);
    const html = renderToStaticMarkup(<Destination set={noop} />);
    expect(html).not.toContain("aria-haspopup");
    expect(html).toContain("Phone</button>");
    expect(html).not.toContain("disabled");
  });

  it("with two or more opens the list and names the chosen phone in a stable width", () => {
    connect(4);
    const html = renderToStaticMarkup(<Destination value={{ device: "s2", temporary: false }} set={noop} />);
    expect(html).toContain('aria-haspopup="listbox"');
    expect(html).toContain('aria-label="Choose phone · Galaxy da Carla"');
    // Every name is laid out, hidden but the chosen one, so picking another never resizes the button.
    for (const name of NAMES.filter((n) => n !== "Galaxy da Carla")) expect(html).toContain(`<span aria-hidden="true">${name}</span>`);
    expect(html).toContain("<span>Galaxy da Carla</span>");
  });

  it("is hidden with no phone and no destination", () => {
    connect(0);
    expect(renderToStaticMarkup(<Destination set={noop} />)).toBe("");
  });
});

describe("Send to phone: share button", () => {
  it("sends at once to the only phone", () => {
    connect(1);
    expect(renderToStaticMarkup(<ShareButton id="j" />)).not.toContain("aria-haspopup");
  });

  it("asks which phone from two up", () => {
    connect(2);
    expect(renderToStaticMarkup(<ShareButton id="j" compact />)).toContain('aria-haspopup="menu"');
  });

  it("is not there without phones", () => {
    connect(0);
    expect(renderToStaticMarkup(<ShareButton id="j" />)).toBe("");
  });
});
