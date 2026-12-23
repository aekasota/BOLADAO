import { afterEach, describe, expect, it, vi } from "vitest";

afterEach(() => {
  vi.unstubAllGlobals();
  vi.resetModules();
});

describe("the system's reduce motion, right now", () => {
  it("reads the live answer of one query: true as soon as the system says so, before any change event", async () => {
    const query = { matches: false, media: "(prefers-reduced-motion: reduce)", addEventListener: vi.fn(), removeEventListener: vi.fn() };
    const matchMedia = vi.fn(() => query);
    vi.stubGlobal("matchMedia", matchMedia);
    const { systemReducedNow } = await import("./motion");
    expect(systemReducedNow()).toBe(false);
    // The system switches; no event has been delivered (a busy renderer can deliver it late).
    query.matches = true;
    expect(systemReducedNow()).toBe(true);
    query.matches = false;
    expect(systemReducedNow()).toBe(false);
    // One query, asked once: cheap enough for every frame.
    expect(matchMedia).toHaveBeenCalledTimes(1);
    expect(matchMedia).toHaveBeenCalledWith("(prefers-reduced-motion: reduce)");
  });

  it("is false where there is no matchMedia", async () => {
    vi.stubGlobal("matchMedia", undefined);
    const { systemReducedNow } = await import("./motion");
    expect(systemReducedNow()).toBe(false);
  });
});
