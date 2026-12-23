import React, { useState } from "react";
import { ChevronRight, FolderOpen } from "../../ui/icons";
import { Tooltip } from "../../ui/Primitives";
import { Windowed } from "../../ui/Windowed";
import { useWords } from "../../i18n/words";

export type OutputRow = {
  key: string;
  /** File name with extension, as the backend will write it. */
  file: string;
  note: string;
  /** Name typed for this output (an exception) or the generated one. */
  name: string;
  /** Generated name, shown while the field is empty. */
  placeholder: string;
  /** Own folder of this output, if any. */
  folder?: string;
  custom: boolean;
  /** Why the video goes to the CPU ("On the CPU: …"); empty when it does not. */
  cpu?: string;
};

type Props = {
  rows: OutputRow[];
  root: string;
  temporary: boolean;
  rename(key: string, value: string): void;
  settle(key: string): void;
  relocate(key: string): void;
  reset(key: string): void;
};

/**
 * "Review outputs": one line per output; only the open line shows its name and folder fields, so
 * 256 outputs stay light. Memoized: it re-renders only when the outputs or their exceptions change.
 */
export const Outputs = React.memo(function Outputs({ rows, root, temporary, rename, settle, relocate, reset }: Props) {
  const w = useWords();
  const [open, setOpen] = useState<string>();
  return (
    <div className="st-outputs" role="list" aria-label={w("Saídas", "Outputs", "Salidas")}>
      <Windowed items={rows} estimate={30} gap={2} rowKey={(r) => r.key}>
        {(r) => {
          const expanded = open === r.key;
          return (
            <div className="st-output" role="listitem" data-open={expanded || undefined}>
              <button
                type="button"
                className="st-output-head"
                aria-expanded={expanded}
                onClick={() => setOpen(expanded ? undefined : r.key)}
              >
                <ChevronRight size={13} className="st-output-chevron" aria-hidden="true" />
                <span className="st-output-file">{r.file}</span>
                {r.custom && <span className="st-output-flag">{w("Personalizada", "Custom", "Personalizada")}</span>}
                <span className="st-output-note">{r.note}</span>
              </button>
              {r.cpu && <small className="st-output-cpu">{r.cpu}</small>}
              {expanded && (
                <div className="st-output-body">
                  {/* The head cuts a long line; the open row shows all of it. */}
                  <small className="st-output-detail">{r.note}</small>
                  <label>
                    {w("Nome sem extensão", "Name without extension", "Nombre sin extensión")}
                    <input
                      spellCheck={false}
                      autoCorrect="off"
                      maxLength={128}
                      placeholder={r.placeholder}
                      value={r.name}
                      onBlur={() => settle(r.key)}
                      onChange={(e) => rename(r.key, e.target.value)}
                    />
                  </label>
                  {!temporary && (
                    <Tooltip content={r.folder || root}>
                      <button
                        type="button"
                        className="st-folder"
                        aria-label={w("Alterar destino", "Change destination", "Cambiar destino") + " · " + (r.folder || root)}
                        onClick={() => relocate(r.key)}
                      >
                        <FolderOpen size={14} />
                        <span>{r.folder || root}</span>
                      </button>
                    </Tooltip>
                  )}
                  {r.custom && (
                    <button type="button" className="st-text-action" onClick={() => reset(r.key)}>
                      {w("Restaurar padrão", "Restore default", "Restaurar predeterminado")}
                    </button>
                  )}
                </div>
              )}
            </div>
          );
        }}
      </Windowed>
    </div>
  );
});
