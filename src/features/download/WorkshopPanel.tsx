import React from "react";
import type { DownloadSpec, FfmpegCapabilities } from "../../lib/ipc";
import { formatNumber, useT } from "../../i18n";
import { Chip, Toggle } from "../../ui/Primitives";
import { sizeBytes } from "../studio/model";
import { useWords } from "../../i18n/words";
import { Field } from "./FormatChoices";

type SetSpec = React.Dispatch<React.SetStateAction<DownloadSpec>>;

/** Signed values use the true minus sign. */
const signed = (n: number) => (n > 0 ? "+" + n : n < 0 ? "\u2212" + Math.abs(n) : "0");

/** Level 3: what FFmpeg does after the download. */
export const WorkshopPanel = React.memo(function WorkshopPanel({ id, spec, setSpec, caps, customSize, setCustomSize, sizeUnit, setSizeUnit, cpu }: {
  id: string;
  spec: DownloadSpec;
  setSpec: SetSpec;
  caps: FfmpegCapabilities;
  customSize: string;
  setCustomSize: (v: string) => void;
  sizeUnit: string;
  setSizeUnit: (v: string) => void;
  /** Why the video would encode on the CPU (size limit, precise cut without GPU, GPU off), or "". */
  cpu: string;
}) {
  const t = useT();
  const w = useWords();
  const ws = spec.workshop;
  const setWs = (patch: Partial<DownloadSpec["workshop"]>) => setSpec((prev) => ({ ...prev, workshop: { ...prev.workshop, ...patch } }));
  const chip = (active: boolean, onClick: () => void, label: React.ReactNode, key?: React.Key) => (
    <Chip key={key} active={active} aria-pressed={active} onClick={onClick}>
      {label}
    </Chip>
  );
  const invalidSize = !!customSize && !sizeBytes(customSize, sizeUnit);
  return (
    <div id={id} className="dl-subpanel">
      <div className="dl-form">
        <Field label={w("Normalizar volume", "Normalize loudness", "Normalizar volumen")}>
          {[null, -14, -16, -23].map((lufs) =>
            chip(ws.loudnorm_lufs === lufs, () => setWs({ loudnorm_lufs: lufs }), lufs === null ? t.download.formatOriginal : signed(lufs) + "\u00a0LUFS", String(lufs)),
          )}
        </Field>
        {/* Trimming only the soundtrack would push a video out of sync. */}
        {spec.mode === "audio" && (
          <Field label={w("Silêncio", "Silence", "Silencio")}>
            <Toggle checked={ws.trim_silence} onChange={(v) => setWs({ trim_silence: v })} label={t.download.trimSilence} />
          </Field>
        )}
        <Field label={w("Velocidade", "Speed", "Velocidad")}>
          {[null, 0.75, 1.25, 1.5, 2.0].map((spd) => chip(ws.speed_factor === spd, () => setWs({ speed_factor: spd }), (spd === null ? "1" : formatNumber(spd, 2)) + "×", String(spd)))}
        </Field>
        {caps.has_rubberband && (
          <Field label={w("Tom (semitons)", "Pitch (semitones)", "Tono (semitonos)")}>
            {[-2, -1, null, 1, 2].map((st) => chip(ws.pitch_semitones === st, () => setWs({ pitch_semitones: st }), signed(st ?? 0), String(st)))}
          </Field>
        )}
        {spec.mode === "video" && (
          <>
            <Field label={w("Tamanho máximo", "Maximum size", "Tamaño máximo")}>
              {[null, 10, 16, 25, 50].map((mb) =>
                chip(
                  !customSize && (ws.target_bytes != null ? ws.target_bytes === Number(mb) * 1000000 : ws.target_size_mb === mb),
                  () => {
                    setCustomSize("");
                    setWs({ target_size_mb: null, target_bytes: mb ? mb * 1000000 : null });
                  },
                  mb === null ? w("Sem limite", "No limit", "Sin límite") : mb + "\u00a0MB",
                  String(mb),
                ),
              )}
              <span className="dl-size" data-invalid={invalidSize || undefined}>
                <input
                  className="st-input"
                  aria-label={w("Tamanho personalizado", "Custom size", "Tamaño personalizado")}
                  aria-invalid={invalidSize || undefined}
                  placeholder={w("Outro", "Other", "Otro")}
                  inputMode="decimal"
                  spellCheck={false}
                  value={customSize}
                  onChange={(e) => {
                    const value = e.target.value;
                    setCustomSize(value);
                    setWs({ target_size_mb: null, target_bytes: sizeBytes(value, sizeUnit) });
                  }}
                />
                <button
                  type="button"
                  className="st-action"
                  aria-label={w("Unidade: ", "Unit: ", "Unidad: ") + sizeUnit}
                  onClick={() => {
                    const unit = sizeUnit === "MB" ? "GB" : "MB";
                    setSizeUnit(unit);
                    if (customSize) setWs({ target_bytes: sizeBytes(customSize, unit) });
                  }}
                >
                  {sizeUnit}
                </button>
              </span>
              {invalidSize && (
                <small className="dl-field-error" role="alert">
                  {w("Valor inválido", "Invalid value", "Valor no válido")}
                </small>
              )}
            </Field>
            <Field label={w("Imagem", "Picture", "Imagen")}>
              <Toggle checked={ws.make_gif !== null} onChange={(v) => setWs({ make_gif: v ? { fps: 15, width: 480 } : null })} label={t.download.makeGif} />
              {caps.has_libass && <Toggle checked={ws.burn_subtitles} onChange={(v) => setWs({ burn_subtitles: v })} label={t.download.burnSubs} />}
            </Field>
          </>
        )}
        {caps.has_whisper && (
          <Field label={w("Transcrição", "Transcript", "Transcripción")}>
            <Toggle checked={ws.whisper !== null} onChange={(v) => setWs({ whisper: v ? { model: "base", language: "auto" } : null })} label={t.download.whisper} />
          </Field>
        )}
        {cpu && <small className="dl-cpu dl-span">{cpu}</small>}
      </div>
    </div>
  );
});
