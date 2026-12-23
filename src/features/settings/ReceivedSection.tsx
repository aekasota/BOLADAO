import React, { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Smartphone } from "../../ui/icons";
import { ReceiveSettings } from "../../app/ReceiveRequests";
import { useSettingsStore } from "../../stores/settingsStore";
import { connectedPhones, useMobile } from "../../stores/mobileStore";
import { useWords } from "../../i18n/words";
import { formatNumber, useT } from "../../i18n";
import { Button, Segmented } from "../../ui/Primitives";
import { CommitNumber } from "../../app/CommitNumber";
import type { AppSettings, PhoneSession } from "../../lib/ipc";
import "../../app/mobile-chip.css";

export type PhoneDownloadMode = "direct" | "review";
/** Downloads asked from the phone go straight to the queue unless the setting asks for approval; absent is straight. */
export const phoneDownloadMode = (s: Pick<AppSettings, "phone_downloads_review">): PhoneDownloadMode =>
  s.phone_downloads_review ? "review" : "direct";
export const phoneDownloadPatch = (mode: PhoneDownloadMode): Partial<AppSettings> => ({
  phone_downloads_review: mode === "review",
});

// The limits are binary (MiB and GiB): they are shown and typed in GiB.
type Limit = {
  key: "upload_file_mib" | "upload_batch_mib" | "upload_session_gib" | "upload_reserve_mib";
  label: [string, string, string];
  min: number;
  max: number;
  step: number;
  fallback: number;
  /** MiB per unit shown; the session quota is already stored in GiB. */
  scale: number;
};
const LIMITS: Limit[] = [
  { key: "upload_file_mib", label: ["Por arquivo", "Per file", "Por archivo"], min: 0.1, max: 8, step: 0.5, fallback: 8, scale: 1024 },
  { key: "upload_batch_mib", label: ["Por envio", "Per upload", "Por envío"], min: 0.1, max: 16, step: 0.5, fallback: 16, scale: 1024 },
  { key: "upload_session_gib", label: ["Por conexão", "Per connection", "Por conexión"], min: 1, max: 256, step: 1, fallback: 32, scale: 1 },
  { key: "upload_reserve_mib", label: ["Manter livre no disco", "Keep free on disk", "Mantener libre en el disco"], min: 0.25, max: 64, step: 0.25, fallback: 0.25, scale: 1024 },
];
const shown = (settings: AppSettings, l: Limit) => {
  const raw = settings[l.key];
  return typeof raw === "number" && raw > 0 ? Math.round((raw / l.scale) * 100) / 100 : l.fallback;
};

function LimitField({ limit, adjusted }: { limit: Limit; adjusted: (text: string) => void }) {
  const w = useWords();
  const settings = useSettingsStore((s) => s.settings);
  const update = useSettingsStore((s) => s.updateSettings);
  const label = w(...limit.label);
  return (
    <label className="received-limit">
      <span>{label}</span>
      <CommitNumber
        label={label}
        value={shown(settings, limit)}
        min={limit.min}
        max={limit.max}
        step={limit.step}
        unit="GiB"
        onAdjust={(v) =>
          adjusted(w(`Ajustado para ${formatNumber(v, 2)} GiB.`, `Adjusted to ${formatNumber(v, 2)} GiB.`, `Ajustado a ${formatNumber(v, 2)} GiB.`))
        }
        commit={(v) => {
          const stored = limit.scale === 1 ? Math.round(v) : Math.round(v * limit.scale);
          void update({ [limit.key]: stored } as Partial<AppSettings>).catch(() => {});
        }}
      />
    </label>
  );
}

export function ReceivedSection() {
  const w = useWords();
  const t = useT().phones;
  // "Accept without asking" belongs to each phone's connection: one line per phone that has it on.
  const phones = useMobile(connectedPhones);
  const automatic = phones.filter((p) => p.exchange?.automatic);
  const quota = useSettingsStore((s) => s.settings.upload_session_gib ?? 32);
  const mode = useSettingsStore((s) => phoneDownloadMode(s.settings));
  const update = useSettingsStore((s) => s.updateSettings);
  const [note, setNote] = useState("");
  const [busy, lock] = useState("");
  const [failed, fail] = useState("");
  useEffect(() => {
    if (!note) return;
    const timer = setTimeout(() => setNote(""), 3000);
    return () => clearTimeout(timer);
  }, [note]);
  const used = (p: PhoneSession) => formatNumber((p.exchange?.received ?? 0) / 1024 ** 3, 1);
  const stopAuto = async (device: string) => {
    lock(device);
    fail("");
    try {
      await invoke("exchange_action", { device, action: "revoke" });
    } catch {
      fail(device);
    } finally {
      lock("");
    }
  };
  const askAgain = w("Voltar a perguntar", "Ask every time", "Preguntar siempre");
  return (
    <>
      <h2 className="font-display settings-title">{t.section}</h2>
      <p className="settings-intro">{t.sectionIntro}</p>

      {/* Downloads asked from the phone: straight to the queue (default) or approved on the computer. */}
      <section className="phone-settings-group" aria-labelledby="phone-downloads">
        <h3 id="phone-downloads" className="phone-settings-title">
          {t.downloadsTitle}
        </h3>
        <Segmented<PhoneDownloadMode>
          id="phone-downloads"
          label={t.downloadsTitle}
          value={mode}
          onChange={(next) => void update(phoneDownloadPatch(next)).catch(() => {})}
          options={[
            { value: "direct", label: t.downloadsDirect },
            { value: "review", label: t.downloadsReview },
          ]}
        />
        <small className="phone-settings-hint">{t.downloadsHint}</small>
      </section>

      <section className="phone-settings-group" aria-labelledby="phone-files">
        <h3 id="phone-files" className="phone-settings-title">
          {t.filesTitle}
        </h3>

        {/* "Destination folder" block: path, Restore default, privacy note and save error. */}
        <section className="received-block received-folder">
          <ReceiveSettings />
        </section>

        <section className="received-block" aria-labelledby="received-limits">
          <strong id="received-limits">{w("Limites", "Limits", "Límites")}</strong>
          <div className="received-limits">
            {LIMITS.map((l) => (
              <LimitField key={l.key} limit={l} adjusted={setNote} />
            ))}
          </div>
          <small className="received-note" role="status">
            {note}
          </small>
          <small>
            {w(
              "Envios acima do limite são recusados antes de começar.",
              "Uploads over the limit are declined before they start.",
              "Los envíos que superan el límite se rechazan antes de empezar.",
            )}
          </small>
        </section>

        <section className="received-block" aria-labelledby="received-auto">
          <strong id="received-auto">{w("Aceitar sem perguntar", "Accept without asking", "Aceptar sin preguntar")}</strong>
          {!automatic.length && (
            <small>
              {w(
                "Desligado. Para ligar, abra Opções de recebimento num pedido do celular. Vale só até desconectar.",
                "Off. To turn it on, open Receiving options in a request from the phone. It lasts until the phone disconnects.",
                "Desactivado. Para activarlo, abre Opciones de recepción en una solicitud del teléfono. Dura hasta desconectar.",
              )}
            </small>
          )}
          {automatic.map((p) => (
            <React.Fragment key={p.device}>
              <small>{t.autoOn(p.name || "—", used(p), String(quota))}</small>
              <div>
                <Button
                  size="sm"
                  variant="secondary"
                  disabled={!!busy}
                  aria-label={automatic.length > 1 ? `${askAgain} · ${p.name}` : undefined}
                  onClick={() => void stopAuto(p.device)}
                >
                  {askAgain}
                </Button>
              </div>
            </React.Fragment>
          ))}
          {!!failed && (
            <small role="alert" className="received-error">
              {w(
                "Não foi possível desligar. Confira a conexão com o celular e tente de novo.",
                "Couldn't turn it off. Check the phone connection and try again.",
                "No se pudo desactivar. Revisa la conexión con el teléfono e inténtalo de nuevo.",
              )}
            </small>
          )}
        </section>
      </section>
    </>
  );
}
/** Settings lists this section as "Phone", with the phone icon. */
ReceivedSection.icon = Smartphone;
