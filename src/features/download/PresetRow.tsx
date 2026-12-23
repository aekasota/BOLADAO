import React, { useState } from "react";
import { Plus } from "../../ui/icons";
import type { DownloadSpec, Preset } from "../../lib/ipc";
import { useT } from "../../i18n";
import { Button, Chip, Popover, Tooltip } from "../../ui/Primitives";
import { useWords } from "../../i18n/words";
import { activePreset } from "./model";

/** The presets as chips (the current one marked) and "Salvar atual". */
export const PresetRow = React.memo(function PresetRow({ presets, spec, onApply, onSave }: {
  presets: Preset[];
  spec: DownloadSpec;
  onApply: (preset: Preset) => void;
  onSave: (name: string) => Promise<void>;
}) {
  const t = useT();
  const w = useWords();
  const [name, setName] = useState("");
  const [open, setOpen] = useState(false);
  const [error, setError] = useState("");
  const current = activePreset(spec, presets);
  const save = async () => {
    if (!name.trim()) return;
    try {
      await onSave(name.trim());
      setName("");
      setError("");
      setOpen(false);
    } catch (e) {
      setError(String(e) || w("Não deu para salvar o preset.", "Couldn't save the preset.", "No se pudo guardar el preset."));
    }
  };
  return (
    <div className="dl-presets" role="group" aria-label={t.download.presetsLabel}>
      <span className="dl-presets-label">{t.download.presetsLabel}</span>
      {presets.map((p) => {
        const active = p.id === current;
        return (
          <Tooltip key={p.id} content={p.description}>
            <Chip active={active} aria-pressed={active} onClick={() => onApply(p)}>
              {p.name}
            </Chip>
          </Tooltip>
        );
      })}
      <Popover.Root open={open} onOpenChange={(v) => { setOpen(v); if (!v) setError(""); }}>
        <Popover.Trigger asChild>
          <Chip className="dl-save-preset">
            <Plus size={12} /> {t.download.saveCurrent}
          </Chip>
        </Popover.Trigger>
        <Popover.Portal>
          <Popover.Content sideOffset={6} collisionPadding={8} className="op-panel dl-preset-pop">
            <label className="dl-preset-pop-title" htmlFor="dl-preset-name">
              {t.download.savePresetTitle}
            </label>
            <input
              id="dl-preset-name"
              className="op-input"
              placeholder={t.download.presetPlaceholder}
              value={name}
              spellCheck={false}
              maxLength={60}
              onChange={(e) => setName(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter") {
                  e.preventDefault();
                  void save();
                }
              }}
            />
            {error && (
              <small className="dl-field-error" role="alert">
                {error}
              </small>
            )}
            <div className="dl-preset-pop-actions">
              <Button size="sm" variant="primary" disabled={!name.trim()} onClick={() => void save()}>
                {t.download.save}
              </Button>
            </div>
          </Popover.Content>
        </Popover.Portal>
      </Popover.Root>
    </div>
  );
});
