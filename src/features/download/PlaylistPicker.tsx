import React, { useDeferredValue, useState } from "react";
import type { PlaylistEntryPreview } from "../../lib/ipc";
import { formatDuration } from "../../lib/format";
import { useT } from "../../i18n";
import { Button, Checkbox, NumberField, Toggle } from "../../ui/Primitives";
import { Windowed } from "../../ui/Windowed";
import { useWords } from "../../i18n/words";
import { rangeIndices, selectedCount } from "./model";

type Select = React.Dispatch<React.SetStateAction<Set<number>>>;

const NONE: PlaylistEntryPreview[] = [];

const Row = React.memo(function Row({ item, checked, digits, onSelect }: { item: PlaylistEntryPreview; checked: boolean; digits: number; onSelect: Select }) {
  const toggle = () =>
    onSelect((prev) => {
      const next = new Set(prev);
      if (next.has(item.index)) next.delete(item.index);
      else next.add(item.index);
      return next;
    });
  return (
    <label className="dl-pl-row">
      <Checkbox checked={checked} aria-label={item.title} onCheckedChange={toggle} />
      <span className="font-mono-num dl-pl-index" style={{ minWidth: digits + 1 + "ch" }}>
        #{item.index}
      </span>
      <span className="dl-pl-title">{item.title}</span>
      <span className="font-mono-num dl-pl-duration">{formatDuration(item.duration_s)}</span>
    </label>
  );
});

/** The items of a playlist: selection, range, filters and the batch names. */
export const PlaylistPicker = React.memo(function PlaylistPicker({ entries, total, selected, onSelect, hideShorts, hideLives, onHideShorts, onHideLives, numbering, onNumbering, names, follow }: {
  /** Items left after the filters, in playlist order. */
  entries: PlaylistEntryPreview[];
  /** Items in the playlist before the filters. */
  total: number;
  selected: Set<number>;
  onSelect: Select;
  hideShorts: boolean;
  hideLives: boolean;
  onHideShorts: (v: boolean) => void;
  onHideLives: (v: boolean) => void;
  numbering: boolean;
  onNumbering: (v: boolean) => void;
  names: React.ReactNode;
  follow: React.ReactNode;
}) {
  const t = useT();
  const w = useWords();
  const [from, setFrom] = useState<number | null>(null);
  const [to, setTo] = useState<number | null>(null);
  const digits = String(total).length;
  // The rows render in a second, interruptible pass: the analysis result shows at once, and a
  // thousand-item playlist never adds its rows to that first frame.
  const rows = useDeferredValue(entries, NONE);
  return (
    <section className="dl-playlist" aria-label={w("Itens da playlist", "Playlist items", "Elementos de la playlist")}>
      <div className="dl-pl-head">
        <strong className="dl-pl-count" aria-live="polite">
          {t.download.selectedItems(selectedCount(selected, entries), entries.length)}
        </strong>
        <div className="dl-pl-actions">
          <Button size="sm" variant="secondary" onClick={() => onSelect(new Set(entries.map((e) => e.index)))}>
            {t.download.selectAll}
          </Button>
          <Button size="sm" variant="secondary" onClick={() => onSelect(new Set())}>
            {t.download.selectNone}
          </Button>
          <span className="dl-range">
            <span className="dl-range-label">{w("Itens", "Items", "Elementos")}</span>
            <NumberField value={from} onChange={setFrom} min={1} max={total} label={t.download.rangeFrom} />
            <span aria-hidden="true">–</span>
            <NumberField value={to} onChange={setTo} min={1} max={total} label={t.download.rangeTo} />
            <Button size="sm" variant="secondary" onClick={() => onSelect(rangeIndices(entries, String(from ?? ""), String(to ?? ""), total))}>
              {t.download.applyRange}
            </Button>
          </span>
        </div>
      </div>
      <div className="dl-pl-filters">
        <Toggle checked={hideShorts} onChange={onHideShorts} label={t.download.skipShorts} />
        <Toggle checked={hideLives} onChange={onHideLives} label={t.download.skipLives} />
        <Toggle checked={numbering} onChange={onNumbering} label={t.download.numberItems} />
        <span className="dl-pl-follow">{follow}</span>
      </div>
      {names}
      <div className="dl-pl-list">
        <Windowed items={rows} rowKey={(e) => e.index} estimate={33}>
          {(item) => <Row item={item} checked={selected.has(item.index)} digits={digits} onSelect={onSelect} />}
        </Windowed>
      </div>
    </section>
  );
});
