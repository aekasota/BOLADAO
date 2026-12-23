import { describe, expect, it } from "vitest";
import React from "react";
import { renderToStaticMarkup } from "react-dom/server";
import {
  COUNT_OFF,
  CountBadge,
  countLabel,
  nextCountView,
  settleCountView,
  TabCount,
  useCountView,
} from "./TabCount";
import { words } from "../i18n/words";

describe("tab count", () => {
  it("is off at zero and takes no number", () => {
    expect(nextCountView(COUNT_OFF, 0)).toBe(COUNT_OFF);
  });

  it("comes in from zero without a roll", () => {
    const v = nextCountView(COUNT_OFF, 3);
    expect(v).toMatchObject({ on: true, text: "3", prev: null });
  });

  it("rolls from the old number to the new one", () => {
    const three = nextCountView(COUNT_OFF, 3);
    const four = nextCountView(three, 4);
    expect(four).toMatchObject({ on: true, text: "4", prev: "3" });
    expect(four.turn).toBe(three.turn + 1);
  });

  it("keeps the last number while it folds away, and comes back without a roll", () => {
    const off = nextCountView(nextCountView(COUNT_OFF, 5), 0);
    expect(off).toMatchObject({ on: false, text: "5", prev: null });
    expect(nextCountView(off, 2)).toMatchObject({ on: true, text: "2", prev: null });
  });

  it("does nothing when the number does not change", () => {
    const v = nextCountView(COUNT_OFF, 9);
    expect(nextCountView(v, 9)).toBe(v);
  });

  it("caps at 99+", () => {
    const v = nextCountView(nextCountView(COUNT_OFF, 99), 128);
    expect(v).toMatchObject({ text: "99+", prev: "99" });
    expect(nextCountView(v, 130)).toBe(v);
  });

  // The old number must leave the DOM when its roll is over: left there, it would roll again the
  // moment its animation is switched back on (turning Reduce motion off).
  it("drops the old number once its roll ends, and ignores the end of an older roll", () => {
    const four = nextCountView(nextCountView(COUNT_OFF, 3), 4);
    expect(settleCountView(four, four.turn)).toMatchObject({ text: "4", prev: null, turn: four.turn });
    const five = nextCountView(four, 5);
    expect(settleCountView(five, four.turn)).toBe(five);
    const settled = settleCountView(four, four.turn);
    expect(settleCountView(settled, four.turn)).toBe(settled);
  });

  it("never keeps an old number with reduced motion", () => {
    const three = nextCountView(COUNT_OFF, 3, true);
    expect(nextCountView(three, 4, true)).toMatchObject({ text: "4", prev: null });
    // Turned on in the middle of a roll: the old number goes at once.
    const rolling = nextCountView(nextCountView(COUNT_OFF, 3), 4);
    expect(nextCountView(rolling, 4, true)).toMatchObject({ text: "4", prev: null, turn: rolling.turn });
  });

  // Mounted at 3, then the queue grows to 4 inside the same render (a render-phase update keeps
  // the hook's state), so the count really changes, as it does in the app.
  function Growing({ reduceMotion }: { reduceMotion: boolean }) {
    const [value, setValue] = React.useState(3);
    const [view, settle] = useCountView(value, reduceMotion);
    if (value === 3) setValue(4);
    return <CountBadge view={view} selected={false} onSettle={settle} />;
  }

  it("rolls when the count changes, and leaves no roll behind with reduced motion", () => {
    const moving = renderToStaticMarkup(<Growing reduceMotion={false} />);
    expect(moving).toContain('data-out="">3<');
    expect(moving).toContain('data-roll="">4<');
    const still = renderToStaticMarkup(<Growing reduceMotion />);
    expect(still).not.toContain("data-out");
    expect(still).not.toContain("data-roll");
    expect(still).toContain(">4<");
  });

  it("names the tab with its count, in each language, and stays silent at zero", () => {
    expect(countLabel(words("pt"), "Fila", 3)).toBe("Fila, 3 itens");
    expect(countLabel(words("pt"), "Fila", 1)).toBe("Fila, 1 item");
    expect(countLabel(words("en"), "Queue", 2)).toBe("Queue, 2 items");
    expect(countLabel(words("es"), "Cola", 1)).toBe("Cola, 1 elemento");
    expect(countLabel(words("pt"), "Fila", 0)).toBeUndefined();
  });

  it("speaks the exact count even when the badge shows 99+", () => {
    expect(countLabel(words("pt"), "Fila", 128)).toBe("Fila, 128 itens");
    expect(countLabel(words("en"), "Queue", 100)).toBe("Queue, 100 items");
  });

  it("is in the layout only when there is something to count", () => {
    const off = renderToStaticMarkup(<TabCount value={0} selected={false} />);
    expect(off).not.toContain("data-on");
    expect(off).toContain('aria-hidden="true"');
    const on = renderToStaticMarkup(<TabCount value={12} selected />);
    expect(on).toContain("data-on");
    expect(on).toContain("data-selected");
    expect(on).toContain("--n:2");
    expect(on).not.toContain("data-roll");
    expect(on).toContain(">12<");
  });
});
