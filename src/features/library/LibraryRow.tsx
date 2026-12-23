import React, { useState } from "react";
import { Film, GripVertical, Music } from "../../ui/icons";
import { api, type LibraryEntry } from "../../lib/ipc";
import { formatBytes } from "../../lib/format";
import { formatDecimal, useT } from "../../i18n";
import { useWords } from "../../i18n/words";
import { Cover } from "../../ui/Cover";
import { Checkbox, Tooltip } from "../../ui/Primitives";
import { originParts } from "./model";

/** Loudness with the true minus sign. */
export const lufs = (value: number) => formatDecimal(value, 1).replace("-", "\u2212") + "\u00a0LUFS";

/**
 * The drag handle. Its tooltip is mounted on the first hover only: a Radix tooltip per row costs
 * more than the row itself when thousands of rows scroll by. Dragging is mouse-only, so is the hint.
 */
function Grip({ path, hint }: { path: string | null; hint: string }) {
  const [armed, arm] = useState(false);
  const handle = (
    <span
      className="lib-grip"
      aria-hidden="true"
      onPointerEnter={() => arm(true)}
      onMouseDown={(e) => {
        if (!path) return;
        e.stopPropagation();
        void api.startFileDrag(path);
      }}
    >
      <GripVertical size={14} />
    </span>
  );
  return armed ? <Tooltip content={hint}>{handle}</Tooltip> : handle;
}

type Props = {
  entry: LibraryEntry;
  selected: boolean;
  multi: boolean;
  fresh: boolean;
  /** Why the file can't be used, or null when it is there. */
  issue: string | null;
  onActivate: (entry: LibraryEntry, e: React.MouseEvent | React.KeyboardEvent) => void;
  onToggle: (entry: LibraryEntry, range: boolean) => void;
};

/** One item of the Library list. Memoized: a search key press or a selection elsewhere skips it. */
export const LibraryRow = React.memo(function LibraryRow({ entry, selected, multi, fresh, issue, onActivate, onToggle }: Props) {
  const t = useT();
  const w = useWords();
  const size = entry.details.file_size_bytes;
  const loudness = entry.details.integrated_lufs;
  const parts = originParts(entry);
  return (
    <div
      role="option"
      aria-selected={selected}
      aria-disabled={multi && issue ? true : undefined}
      tabIndex={0}
      className="op-panel lib-row"
      data-library-id={entry.id}
      data-missing={issue ? "" : undefined}
      onClick={(e) => onActivate(entry, e)}
      onKeyDown={(e) => {
        if (e.target === e.currentTarget && (e.key === "Enter" || e.key === " ")) {
          e.preventDefault();
          e.stopPropagation();
          onActivate(entry, e);
        }
      }}
    >
      <div className="lib-row-main">
        {multi && <Checkbox aria-label={entry.title} checked={selected} disabled={!!issue} onCheckedChange={() => onToggle(entry, false)} />}
        <Grip path={issue ? null : entry.primary_path} hint={issue ? issue : t.library.dragOut} />
        <div className="lib-thumb">
          <Cover src={entry.thumb_url} loading="lazy" decoding="async">
            {entry.mode === "audio" ? <Music size={18} aria-hidden="true" /> : <Film size={18} aria-hidden="true" />}
          </Cover>
        </div>
        <div className="lib-text">
          <div className="lib-title-row">
            {fresh && <i role="img" aria-label={w("Novo", "New", "Nuevo")} className="lib-new" />}
            <span className="lib-title">{entry.title}</span>
            <span className="font-mono-num lib-badge">{entry.format_badge}</span>
          </div>
          <div className="lib-meta">
            <span className="lib-origin">
              {parts.map((p, i) => (
                <React.Fragment key={i}>
                  {i > 0 && <span className="lib-sep">·</span>}
                  <span>{p}</span>
                </React.Fragment>
              ))}
              {size > 0 && (
                <>
                  {parts.length > 0 && <span className="lib-sep">·</span>}
                  <span className="font-mono-num">{formatBytes(size)}</span>
                </>
              )}
              {loudness != null && (
                <>
                  <span className="lib-sep">·</span>
                  <span className="font-mono-num">{lufs(loudness)}</span>
                </>
              )}
            </span>
            {issue && (
              <span className="lib-issue">
                <span className="lib-sep">·</span>
                {issue}
              </span>
            )}
          </div>
        </div>
      </div>

      {/* Audio waveform (`showwavespic` PNG), used as an alpha mask so it follows the theme accent. */}
      {entry.mode === "audio" && entry.waveform_url && (
        <div className="lib-wave">
          <div role="img" aria-label={t.library.waveformAlt} style={{ WebkitMaskImage: `url("${entry.waveform_url}")`, maskImage: `url("${entry.waveform_url}")` }} />
        </div>
      )}
    </div>
  );
});
