import { afterEach, describe, expect, it, vi } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import type { ReactElement, ReactNode } from "react";
import { nextItem, StartMenu, StartPanel } from "./StartMenu";
import { useAppStore } from "../../stores/appStore";

// The language of the test runner (Node) is English.
const LABELS = [
  "Download",
  "Queue",
  "Library",
  "Workshop",
  "Settings",
  "Phones",
  "Schedule",
  "Following",
  "Notifications",
  "Commands",
  "Close",
];

describe("Start menu", () => {
  it("is closed at first: a menu button that says so", () => {
    const html = renderToStaticMarkup(<StartMenu onExit={() => {}} />);
    expect(html).toContain('aria-haspopup="menu"');
    expect(html).toContain('aria-expanded="false"');
    expect(html).toContain("start</button>");
    expect(html).not.toContain('role="menu"');
  });

  it("shows every place once, in the order the arrows walk", () => {
    const html = renderToStaticMarkup(<StartPanel run={() => {}} onExit={() => {}} />);
    const items = html.match(/<button[^>]*role="menuitem"[^>]*>.*?<\/button>/g) ?? [];
    expect(items.map((item) => LABELS.find((label) => item.includes(`>${label}<`)))).toEqual(LABELS);
    expect(items.every((item) => item.includes('tabindex="-1"'))).toBe(true);
    expect(html).not.toMatch(/Windows/i);
  });
});

describe("what each item does", () => {
  type Item = ReactElement<{ role?: string; children?: ReactNode; onClick?: () => void }>;
  const walk = (node: ReactNode, found: Item[] = []): Item[] => {
    if (Array.isArray(node)) node.forEach((child) => walk(child, found));
    else if (node && typeof node === "object" && "props" in node) {
      const item = node as Item;
      if (item.props.role === "menuitem") found.push(item);
      else walk(item.props.children, found);
    }
    return found;
  };
  afterEach(() => vi.unstubAllGlobals());

  it("uses what the app already has: tabs, the Workshop, the phone panel, the screens and close", () => {
    const sent: string[] = [];
    vi.stubGlobal("window", {
      dispatchEvent: (e: CustomEvent) => sent.push(e.type + (typeof e.detail === "string" ? ":" + e.detail : "")),
    });
    const unsubscribe = useAppStore.subscribe((s) => sent.push("tab:" + s.activeTab));
    let items: Item[] = [];
    const order: string[] = [];
    // Called inside a render, so its hooks work, and its elements stay at hand.
    const Probe = () => {
      items = walk(StartPanel({ run: (action) => (order.push("close"), action()), onExit: () => sent.push("exit") }));
      return null;
    };
    renderToStaticMarkup(<Probe />);
    items.forEach((item) => item.props.onClick?.());
    unsubscribe();
    expect(sent).toEqual([
      "tab:download",
      "tab:queue",
      "tab:library",
      "boladao-studio",
      "tab:settings",
      "phone-panel",
      "tools-view:time",
      "tools-view:sources",
      "tools-view:alerts",
      "tools-view:menu",
      "exit",
    ]);
    expect(order).toHaveLength(11);
  });
});

describe("nextItem", () => {
  it("goes down a column, through Close and back to the top", () => {
    expect([0, 1, 2, 3, 10].map((at) => nextItem("ArrowDown", at))).toEqual([1, 2, 3, 10, 0]);
    expect([4, 9].map((at) => nextItem("ArrowDown", at))).toEqual([5, 10]);
  });
  it("goes up the same way", () => {
    expect([3, 1, 0, 10, 5, 4].map((at) => nextItem("ArrowUp", at))).toEqual([2, 0, 10, 9, 4, 10]);
  });
  it("crosses to the item beside it and stays inside the menu", () => {
    expect([0, 1, 2, 3].map((at) => nextItem("ArrowRight", at))).toEqual([4, 6, 7, 9]);
    expect([4, 6, 7, 9].map((at) => nextItem("ArrowLeft", at))).toEqual([0, 1, 2, 3]);
    expect(nextItem("ArrowRight", 7)).toBe(7);
    expect(nextItem("ArrowLeft", 2)).toBe(2);
    expect(nextItem("ArrowLeft", 10)).toBe(3);
  });
  it("starts from nothing highlighted", () => {
    expect(["ArrowDown", "ArrowUp", "ArrowRight", "ArrowLeft"].map((key) => nextItem(key, -1))).toEqual([0, 10, 4, 0]);
  });
  it("knows Home and End, and leaves other keys alone", () => {
    expect([nextItem("Home", 6), nextItem("End", 6), nextItem("Enter", 6), nextItem("a", 6)]).toEqual([0, 10, null, null]);
  });
});
