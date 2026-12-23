import React, { useState } from "react";
import type { Words } from "../i18n/words";

/**
 * What the count on a tab shows. At zero it is off and takes no room; while it folds away it
 * keeps the last number. Digits roll only between two visible numbers, never on the way in.
 * `turn` changes with every new number, so the roll restarts. `prev` (the number rolling out)
 * lives only while its roll runs: with reduced motion there is none.
 */
export type CountView = { on: boolean; text: string; prev: string | null; turn: number };

export const COUNT_OFF: CountView = { on: false, text: "", prev: null, turn: 0 };

export const countText = (n: number) => (n > 99 ? "99+" : String(n));

export function nextCountView(view: CountView, value: number, still = false): CountView {
  if (value <= 0) return view.on ? { ...view, on: false, prev: null } : view;
  const text = countText(value);
  if (!view.on) return { on: true, text, prev: null, turn: view.turn + 1 };
  if (text === view.text) return still && view.prev !== null ? { ...view, prev: null } : view;
  return { on: true, text, prev: still ? null : view.text, turn: view.turn + 1 };
}

/**
 * The roll of `turn` is over: the old number leaves the DOM and the new one drops its roll, so
 * nothing is left to replay when animations come back (Reduce motion turned off).
 */
export function settleCountView(view: CountView, turn: number): CountView {
  return view.turn === turn && view.prev !== null ? { ...view, prev: null } : view;
}

/**
 * The tab's accessible name with its count ("Fila, 3 itens"); the badge itself stays silent.
 * It says the exact number: "99+" is only there to keep the badge small.
 */
export function countLabel(w: Words, label: string, n: number): string | undefined {
  if (n <= 0) return undefined;
  return `${label}, ${n} ${n === 1 ? w("item", "item", "elemento") : w("itens", "items", "elementos")}`;
}

/**
 * The count's view across renders, derived from `value` (React's "storing information from
 * previous renders"), and the call that ends the current roll.
 */
export function useCountView(value: number, reduceMotion: boolean): [CountView, () => void] {
  const [view, setView] = useState<CountView>(() => nextCountView(COUNT_OFF, value, reduceMotion));
  const next = nextCountView(view, value, reduceMotion);
  if (next !== view) setView(next);
  const turn = next.turn;
  return [next, () => setView((v) => settleCountView(v, turn))];
}

/**
 * The count beside a tab label (app.css, ".tab-count"). It grows in from zero width, so an empty
 * queue leaves the tab exactly as wide as the others; widths move by CSS, so the notch slides with it.
 */
export function TabCount({
  value,
  selected,
  reduceMotion = false,
}: {
  value: number;
  selected: boolean;
  reduceMotion?: boolean;
}) {
  const [view, settle] = useCountView(value, reduceMotion);
  return <CountBadge view={view} selected={selected} onSettle={settle} />;
}

export function CountBadge({ view, selected, onSettle }: { view: CountView; selected: boolean; onSettle: () => void }) {
  return (
    <span
      className="tab-count"
      data-on={view.on || undefined}
      data-selected={selected || undefined}
      style={{ "--n": Math.max(1, view.text.length) } as React.CSSProperties}
      aria-hidden="true"
    >
      <span className="tab-count-pill">
        {view.prev !== null && (
          <span key={"out" + view.turn} className="tab-count-digit" data-out="" onAnimationEnd={onSettle}>
            {view.prev}
          </span>
        )}
        <span key={"in" + view.turn} className="tab-count-digit" data-roll={view.prev !== null ? "" : undefined}>
          {view.text}
        </span>
      </span>
    </span>
  );
}
