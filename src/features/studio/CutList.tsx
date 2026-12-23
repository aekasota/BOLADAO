import React from "react";
import { ArrowDown, ArrowUp, Trash2 } from "../../ui/icons";
import { Tooltip } from "../../ui/Primitives";
import { Windowed } from "../../ui/Windowed";
import { useLang } from "../../i18n";
import { clock, Cut } from "./model";
import { useWords } from "../../i18n/words";

type Actions = {
  select(id: string): void;
  move(from: number, to: number): void;
  remove(id: string): void;
};
type Props = Actions & { parts: Cut[]; index: number; joined: boolean };

/**
 * The cut list. Memoized, and each row on its own: playing, a preview arriving or typing a cut's
 * name re-renders one row, not 64. Rows are keyed by the cut's stable id, so reordering keeps focus.
 */
export const CutList = React.memo(function CutList({ parts, index, joined, select, move, remove }: Props) {
  const w = useWords();
  const positions = new Map(parts.map((p, i) => [p.id, i]));
  return (
    <div className="st-parts" role="list" aria-label={w("Trechos", "Clips", "Cortes")}>
      <Windowed items={parts} estimate={30} gap={4} rowKey={(p) => p.id}>
        {(p) => {
          const i = positions.get(p.id) ?? 0;
          return (
            <CutRow
              cut={p}
              i={i}
              current={i === index}
              last={i === parts.length - 1}
              only={parts.length === 1}
              joined={joined}
              select={select}
              move={move}
              remove={remove}
            />
          );
        }}
      </Windowed>
    </div>
  );
});

const CutRow = React.memo(function CutRow({
  cut: p,
  i,
  current,
  last,
  only,
  joined,
  select,
  move,
  remove,
}: Actions & { cut: Cut; i: number; current: boolean; last: boolean; only: boolean; joined: boolean }) {
  const w = useWords();
  const lang = useLang();
  return (
    <div className="st-part" role="listitem" data-current={current || undefined}>
      <Tooltip content={p.asset.path}>
        <button type="button" className="st-part-main" aria-pressed={current} onClick={() => select(p.id)}>
          <span className="st-part-n font-mono-num">{i + 1}</span>
          <span className="st-part-label">{p.label}</span>
          {!joined && p.tags && (
            <span className="st-part-own" role="img" aria-label={w("Metadados próprios", "Own metadata", "Metadatos propios")}>
              *
            </span>
          )}
          <span className="st-part-len font-mono-num">{clock(p.end - p.start, lang)}</span>
        </button>
      </Tooltip>
      <button
        type="button"
        className="st-icon"
        disabled={!i}
        aria-label={w("Subir", "Move up", "Subir") + " · " + (i + 1)}
        onClick={() => move(i, i - 1)}
      >
        <ArrowUp size={13} />
      </button>
      <button
        type="button"
        className="st-icon"
        disabled={last}
        aria-label={w("Descer", "Move down", "Bajar") + " · " + (i + 1)}
        onClick={() => move(i, i + 1)}
      >
        <ArrowDown size={13} />
      </button>
      <button
        type="button"
        className="st-icon"
        disabled={only}
        aria-label={w("Remover", "Remove", "Quitar") + " · " + (i + 1)}
        onClick={() => remove(p.id)}
      >
        <Trash2 size={13} />
      </button>
    </div>
  );
});
