import React, { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import { Activity, Copy, ExternalLink, FolderOpen, ListX, RefreshCw, Rss, Trash2, Wrench } from "../../ui/icons";
import { copyFrom } from "../../lib/clipboard";
import { api, type LibraryEntry } from "../../lib/ipc";
import { formatDuration } from "../../lib/format";
import { formatDecimal, formatNumber, useT } from "../../i18n";
import { useWords } from "../../i18n/words";
import { ShareButton } from "../../app/MobileChip";
import { useFileActions } from "../../ui/useFileActions";
import { Button, StableLabel } from "../../ui/Primitives";
import { Player } from "../studio/Player";
import { launchStudio } from "../studio/launch";
import { lufs } from "./LibraryRow";

const kHz = (hz: number) => formatDecimal(hz / 1000, hz % 1000 ? 1 : 0) + "\u00a0kHz";

type Repair = { folder: string; id: string; items: [string, string][] };

/** Details of the chosen item: player, technical data and actions, which stay in view. */
export function LibraryDetail({ entry, issue, entries, more, select, nextPage, onTags, onDownload, onRemoved, onChanged, onUpdated }: {
  entry: LibraryEntry;
  issue: string | null;
  entries: LibraryEntry[];
  more: boolean;
  select: (e: LibraryEntry) => void;
  nextPage: () => void;
  onTags: (paths: string[]) => void;
  /** Takes a link back to Baixar (another format, or following its source). */
  onDownload: (url: string) => void;
  onRemoved: (id: string) => void;
  /** The file was found again: reload the list. */
  onChanged: () => Promise<void>;
  onUpdated: (e: LibraryEntry) => void;
}) {
  const t = useT();
  const w = useWords();
  const files = useFileActions();
  const [error, fail] = useState("");
  const [busy, setBusy] = useState(false);
  const [copied, setCopied] = useState(false);
  const [confirm, setConfirm] = useState<"remove" | "delete" | null>(null);
  const [repair, setRepair] = useState<Repair>();
  const d = entry.details;
  const ok = !issue;
  const channels = (n: number) => (n === 1 ? "mono" : n === 2 ? w("estéreo", "stereo", "estéreo") : n + " " + w("canais", "channels", "canales"));

  const run = async (action: () => Promise<unknown>, message?: string) => {
    fail("");
    try {
      await action();
    } catch (e) {
      fail(message ?? String(e));
    }
  };

  return (
    <aside className="op-panel lib-detail" aria-label={entry.title}>
      <div className="lib-detail-body">
        <h2 className="lib-detail-title selectable">{entry.title}</h2>
        {ok && <Player key={entry.primary_path} entry={entry} entries={entries} select={select} nextPage={more ? nextPage : undefined} />}
        {issue && (
          <p className="lib-detail-issue" role="status">
            {issue}. {w("Localize o arquivo ou a pasta para religar o item.", "Locate the file or the folder to link the item again.", "Localiza el archivo o la carpeta para volver a vincular el elemento.")}
          </p>
        )}

        <dl className="font-mono-num lib-facts">
          <dt>{t.library.fields.container}</dt>
          <dd>{d.container_format || "—"}</dd>
          {d.video_codec && (
            <>
              <dt>{t.library.fields.video}</dt>
              <dd>
                {[d.video_codec, d.width && d.height ? `${d.width}×${d.height}` : null, d.fps ? `${formatNumber(d.fps, 2)}\u00a0fps` : null].filter(Boolean).join(" · ")}
              </dd>
            </>
          )}
          {d.audio_codec && (
            <>
              <dt>{t.library.fields.audio}</dt>
              <dd>
                {[d.audio_codec, d.sample_rate_hz ? kHz(d.sample_rate_hz) : null, d.bits_per_sample ? `${d.bits_per_sample}-bit` : null, d.channels ? channels(d.channels) : null]
                  .filter(Boolean)
                  .join(" · ")}
              </dd>
            </>
          )}
          <dt>{t.library.fields.duration}</dt>
          <dd>{formatDuration(d.duration_s)}</dd>
          <dt>{t.library.fields.bitrate}</dt>
          <dd>{d.overall_bitrate_kbps ? `${d.overall_bitrate_kbps}\u00a0kbps` : "—"}</dd>
          <dt>{t.library.fields.loudness}</dt>
          <dd>{d.integrated_lufs != null ? lufs(d.integrated_lufs) : "—"}</dd>
          {d.cover_dimensions && (
            <>
              <dt>{t.library.fields.cover}</dt>
              <dd>
                {d.cover_dimensions[0]}×{d.cover_dimensions[1]}&nbsp;px
              </dd>
            </>
          )}
        </dl>

        {ok &&
          (entry.spectrogram_url ? (
            <div className="lib-spectrum">
              <img src={entry.spectrogram_url} alt={t.library.spectrogramAlt} />
              {d.lossy_cutoff_note && <p className="lib-note-warn">{d.lossy_cutoff_note}</p>}
            </div>
          ) : (
            <Button
              size="sm"
              variant="secondary"
              disabled={busy}
              onClick={async () => {
                setBusy(true);
                await run(async () => onUpdated(await api.generateSpectrogram(entry.id)), w("Não deu para gerar o espectrograma. Tente de novo.", "Couldn't make the spectrogram. Try again.", "No se pudo generar el espectrograma. Reintenta."));
                setBusy(false);
              }}
            >
              <Activity size={13} /> {busy ? t.library.generatingSpectrogram : t.library.showSpectrogram}
            </Button>
          ))}

        <div className="font-mono-num selectable lib-path">{entry.primary_path}</div>

        {repair && repair.id === entry.id && (
          <div className="lib-repair">
            <small>
              {w("Mesmo nome, tamanho e amostras", "Matching name, size and samples", "Nombre, tamaño y muestras iguales")} · {repair.items.length}
            </small>
            <small className="lib-repair-list">{repair.items.map((x) => x[1]).join(" · ")}</small>
            {repair.items.length > 0 && (
              <Button
                size="sm"
                onClick={() =>
                  run(async () => {
                    await invoke("recover_folder", { folder: repair.folder, id: repair.id, selection: repair.items.map((x) => x[0]) });
                    setRepair(undefined);
                    await onChanged();
                  }, w("Pasta alterada. Confira de novo.", "Folder changed. Check again.", "La carpeta cambió. Revisa de nuevo."))
                }
              >
                {w("Confirmar vínculos", "Confirm matches", "Confirmar vínculos")}
              </Button>
            )}
          </div>
        )}
      </div>

      <div className="lib-detail-actions">
        {error && (
          <div className="lib-detail-error" role="alert">
            {error}
          </div>
        )}
        {files.feedback(entry.primary_path)}
        {ok ? (
          <div className="lib-actions">
            <Button size="sm" variant="primary" onClick={() => files.open(entry.primary_path)}>
              <ExternalLink size={13} /> {t.library.open}
            </Button>
            <Button size="sm" variant="secondary" onClick={() => files.reveal(entry.primary_path)}>
              <FolderOpen size={13} /> {t.library.showInFolder}
            </Button>
            <ShareButton id={entry.id} library />
            <Button size="sm" variant="secondary" onClick={() => onTags([entry.primary_path])}>
              {w("Metadados", "Metadata", "Metadatos")}
            </Button>
            <Button size="sm" variant="secondary" onClick={() => launchStudio([entry.primary_path])}>
              <Wrench size={13} /> {t.library.openInWorkshop}
            </Button>
          </div>
        ) : (
          <div className="lib-actions">
            <Button
              size="sm"
              variant="primary"
              onClick={() =>
                run(async () => {
                  const path = await open({ multiple: false });
                  if (typeof path !== "string") return;
                  await invoke("relink_media", { id: entry.id, path });
                  await onChanged();
                })
              }
            >
              {w("Localizar arquivo", "Locate file", "Localizar archivo")}
            </Button>
            <Button
              size="sm"
              variant="secondary"
              onClick={() =>
                run(async () => {
                  const folder = await open({ directory: true });
                  if (typeof folder !== "string") return;
                  const items = await invoke<[string, string][]>("recover_folder", { folder, id: entry.id });
                  setRepair({ folder, id: entry.id, items });
                }, w("Pasta indisponível", "Folder unavailable", "Carpeta no disponible"))
              }
            >
              {w("Localizar pasta movida", "Locate moved folder", "Localizar carpeta movida")}
            </Button>
          </div>
        )}
        <div className="lib-actions">
          {entry.url && (
            <Button size="sm" variant="ghost" onClick={() => onDownload(entry.url!)}>
              <RefreshCw size={13} /> {t.library.downloadOther}
            </Button>
          )}
          {entry.playlist_url && (
            <Button size="sm" variant="ghost" onClick={() => onDownload(entry.playlist_url!)}>
              <Rss size={13} /> {w("Acompanhar origem", "Follow source", "Seguir origen")}
            </Button>
          )}
          {entry.url && entry.equivalent_cmd && (
            <Button
              size="sm"
              variant="ghost"
              onClick={() =>
                run(async () => {
                  await copyFrom(api.equivalentCommand(entry.id));
                  setCopied(true);
                  window.setTimeout(() => setCopied(false), 1500);
                }, w("Não deu para copiar.", "Couldn't copy.", "No se pudo copiar."))
              }
            >
              <Copy size={13} />
              <StableLabel options={[t.library.command, t.library.copied]} value={copied ? t.library.copied : t.library.command} />
            </Button>
          )}
        </div>
        {/* Two separate actions, each with its own question (glossary: Remover · Apagar). */}
        <div className="lib-delete">
          {confirm ? (
            <>
              <span className="lib-delete-question" role="alert">
                {confirm === "remove"
                  ? w("Remover da Biblioteca? O arquivo continua no disco.", "Remove from the Library? The file stays on disk.", "¿Quitar de la Biblioteca? El archivo sigue en el disco.")
                  : w("Apagar o arquivo do disco? Não dá para desfazer.", "Delete the file from disk? This can't be undone.", "¿Eliminar el archivo del disco? No se puede deshacer.")}
              </span>
              <span className="lib-actions">
                <Button size="sm" variant="ghost" onClick={() => setConfirm(null)}>
                  {w("Cancelar", "Cancel", "Cancelar")}
                </Button>
                <Button
                  size="sm"
                  variant={confirm === "remove" ? "secondary" : "warn"}
                  autoFocus
                  onClick={() =>
                    run(async () => {
                      await api.deleteLibraryEntry(entry.id, confirm === "delete");
                      onRemoved(entry.id);
                    })
                  }
                >
                  {confirm === "remove" ? w("Remover", "Remove", "Quitar") : w("Apagar", "Delete", "Eliminar")}
                </Button>
              </span>
            </>
          ) : (
            <span className="lib-actions">
              <Button size="sm" variant="ghost" onClick={() => setConfirm("remove")}>
                <ListX size={13} /> {w("Remover da Biblioteca", "Remove from Library", "Quitar de la Biblioteca")}
              </Button>
              {ok && (
                <Button size="sm" variant="ghost" onClick={() => setConfirm("delete")}>
                  <Trash2 size={13} /> {t.library.deleteFile}
                </Button>
              )}
            </span>
          )}
        </div>
      </div>
    </aside>
  );
}

/** With several items chosen: how many, and what can be done with all of them. */
export function SelectionDetail({ count, paths, onTags, onClear }: { count: number; paths: string[]; onTags: () => void; onClear: () => void }) {
  const w = useWords();
  const many = paths.length > 64;
  return (
    <aside className="op-panel lib-detail lib-detail-multi" aria-live="polite">
      <div className="lib-detail-body">
        <h2 className="lib-detail-title">
          {count === 1 ? w("1 item selecionado", "1 item selected", "1 elemento seleccionado") : w(`${count} itens selecionados`, `${count} items selected`, `${count} elementos seleccionados`)}
        </h2>
        <p className="lib-detail-hint">
          {count
            ? w("Shift amplia a seleção até o item clicado.", "Shift extends the selection to the clicked item.", "Shift amplía la selección hasta el elemento pulsado.")
            : w("Clique nos itens para escolher. Shift escolhe um intervalo.", "Click items to choose them. Shift chooses a range.", "Haz clic en los elementos para elegirlos. Shift elige un intervalo.")}
        </p>
        {many && (
          <p className="lib-detail-hint">
            {w("A Oficina abre até 64 arquivos por vez.", "The Workshop opens up to 64 files at a time.", "El Taller abre hasta 64 archivos a la vez.")}
          </p>
        )}
      </div>
      <div className="lib-detail-actions">
        <div className="lib-actions">
          <Button size="sm" variant="primary" disabled={!paths.length} onClick={onTags}>
            {w("Editar metadados", "Edit metadata", "Editar metadatos")} · {paths.length}
          </Button>
          <Button size="sm" variant="secondary" disabled={!paths.length || many} onClick={() => launchStudio(paths)}>
            <Wrench size={13} /> {w("Abrir na Oficina", "Open in Workshop", "Abrir en el Taller")} · {paths.length}
          </Button>
          <Button size="sm" variant="ghost" disabled={!count} onClick={onClear}>
            {w("Limpar seleção", "Clear selection", "Borrar selección")}
          </Button>
        </div>
      </div>
    </aside>
  );
}
