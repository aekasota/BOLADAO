import { useEffect, useRef, useState, type MouseEvent } from "react";
import { useNostalgia } from "./active";

export type Spin = "up" | "down";

/** Width of the pair of arrows drawn at the end of a field, its border included. */
const ARROWS = 18;
const FIRST_WAIT = 400;
const NEXT_WAIT = 60;

/** The arrow under the pointer: the upper half adds, the lower half takes away. */
export function arrowAt(box: { top: number; right: number; height: number }, x: number, y: number): Spin | undefined {
  if (x < box.right - ARROWS) return undefined;
  return y < box.top + box.height / 2 ? "up" : "down";
}

/** Steps once and keeps stepping until the returned function is called. */
export function hold(step: () => void): () => void {
  const again = () => {
    timer = setTimeout(again, NEXT_WAIT);
    step();
  };
  let timer = setTimeout(again, FIRST_WAIT);
  step();
  return () => clearTimeout(timer);
}

/**
 * The arrows of a number or a time in the Nostalgia theme. They are drawn by the theme's CSS, so
 * the field itself listens: a press does what the Up and Down keys do (`fast` = with Shift).
 * `spin` is the arrow held now. In every other theme `press` does nothing.
 */
export function useSpin(step: (dir: 1 | -1, fast: boolean) => void, disabled = false) {
  const on = useNostalgia() && !disabled;
  const [spin, setSpin] = useState<Spin>();
  const latest = useRef(step);
  const release = useRef<() => void>(undefined);
  useEffect(() => {
    latest.current = step;
  });
  useEffect(() => () => release.current?.(), [on]);

  function press(e: MouseEvent<HTMLElement>) {
    const arrow = on && e.button === 0 ? arrowAt(e.currentTarget.getBoundingClientRect(), e.clientX, e.clientY) : undefined;
    if (!arrow) return;
    release.current?.();
    const fast = e.shiftKey;
    const stop = hold(() => latest.current(arrow === "up" ? 1 : -1, fast));
    const end = () => {
      stop();
      setSpin(undefined);
      window.removeEventListener("mouseup", end);
      window.removeEventListener("blur", end);
      release.current = undefined;
    };
    release.current = end;
    window.addEventListener("mouseup", end);
    window.addEventListener("blur", end);
    setSpin(arrow);
  }

  return { spin, press };
}
