import React, { useState } from "react";
import { Pencil, RotateCcw } from "../../ui/icons";
import { useT } from "../../i18n";
import { Button, PathPreview, Popover, Tooltip } from "../../ui/Primitives";
import { Metadata } from "../studio/Metadata";
import { emptyEdit, safeStem } from "../studio/metadataModel";
import { useWords } from "../../i18n/words";

type Edits = typeof emptyEdit;

/**
 * Where the file goes and under which name: the path (click to change the folder), the recent
 * folders and, on request, the name and metadata editor right below.
 */
export function OutputRow({ path, single, edits, setEdits, editing, setEditing, recent, onPick, onRecent }: {
  path: string;
  /** One file: the name and the metadata can be edited (a playlist uses batch names). */
  single: boolean;
  edits: Edits;
  setEdits: (e: Edits) => void;
  editing: boolean;
  setEditing: (v: boolean) => void;
  recent: string[];
  onPick: () => void;
  onRecent: (folder: string) => void;
}) {
  const t = useT();
  const w = useWords();
  const [draft, setDraft] = useState(edits.name);
  const label = w("Editar nome e metadados", "Edit name and metadata", "Editar nombre y metadatos");
  const confirm = () => {
    setEdits({ ...edits, name: safeStem(draft) });
    setEditing(false);
  };
  return (
    <>
      <div className="dl-path">
        <div className="dl-path-preview">
          <PathPreview path={path} onClick={onPick} />
        </div>
        {single && (
          <Tooltip content={label}>
            <Button
              size="sm"
              variant="secondary"
              aria-label={label}
              aria-pressed={editing}
              aria-expanded={editing}
              onClick={() => {
                setDraft(edits.name);
                setEditing(!editing);
              }}
            >
              <Pencil size={14} />
            </Button>
          </Tooltip>
        )}
        {recent.length > 0 && (
          <Popover.Root>
            <Popover.Trigger asChild>
              <Button size="sm" variant="secondary" aria-label={t.download.recentFolders}>
                {t.download.recent}
              </Button>
            </Popover.Trigger>
            <Popover.Portal>
              <Popover.Content sideOffset={6} align="end" className="op-panel lang-pop dl-recent">
                <div className="lang-pop-title">{t.download.recentFolders}</div>
                {recent.map((folder) => (
                  <Popover.Close asChild key={folder}>
                    <button type="button" className="lang-pop-row dl-recent-row" onClick={() => onRecent(folder)}>
                      <span className="dl-recent-name">{folder.split(/[\\/]/).filter(Boolean).pop() ?? folder}</span>
                      <span className="font-mono-num dl-recent-path">{folder}</span>
                    </button>
                  </Popover.Close>
                ))}
              </Popover.Content>
            </Popover.Portal>
          </Popover.Root>
        )}
      </div>
      {editing && single && (
        <div className="meta-form dl-meta">
          <div className="st-line">
            <input
              className="st-input"
              maxLength={120}
              value={draft}
              autoFocus
              spellCheck={false}
              autoCorrect="off"
              aria-label={w("Nome do arquivo", "File name", "Nombre del archivo")}
              placeholder={w("Nome sem extensão", "Name without extension", "Nombre sin extensión")}
              onChange={(e) => setDraft(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Escape") {
                  e.stopPropagation();
                  setDraft(edits.name);
                  setEditing(false);
                }
                if (e.key === "Enter") {
                  e.preventDefault();
                  confirm();
                }
              }}
            />
            <Button size="sm" variant="secondary" onClick={confirm}>
              {w("Confirmar", "Confirm", "Confirmar")}
            </Button>
            <Button
              size="sm"
              variant="ghost"
              disabled={!edits.name && !draft}
              onClick={() => {
                setEdits({ ...edits, name: "" });
                setDraft("");
              }}
            >
              <RotateCcw size={14} />
              {w("Usar o modelo", "Use the template", "Usar la plantilla")}
            </Button>
          </div>
          <Metadata tags={edits} change={(patch) => setEdits({ ...edits, ...patch })} />
        </div>
      )}
    </>
  );
}
