import { useEffect, useMemo, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import { AlertCircle } from "lucide-react";
import { useSettingsStore } from "../stores/settingsStore";
import { PathPreview } from "../ui/Primitives";
import { useLang } from "../i18n";
import { phoneText } from "./phone/text";

/**
 * Settings → Received files, "Destination folder" block. The requests
 * themselves are cards of the Phones panel (src/app/phone/cards.tsx).
 */
export function ReceiveSettings() {
  const t = phoneText(useLang());
  const saved = useSettingsStore((s) => s.settings.receive_folder);
  const [system, setSystem] = useState<string | null>();
  const [error, fail] = useState(false);
  useEffect(() => {
    void invoke<string | null>("receive_default")
      .then(setSystem)
      .catch(() => setSystem(null));
  }, []);
  const path = saved || system;
  async function choose(reset = false) {
    fail(false);
    try {
      const folder = reset ? null : await open({ directory: true });
      if (reset || typeof folder === "string")
        await useSettingsStore.getState().updateSettings({ receive_folder: reset ? null : folder });
    } catch {
      fail(true);
    }
  }
  const label = useMemo(() => t("folderLabel"), [t]);
  return (
    <div className="receive-settings" role="group" aria-label={label}>
      <strong>{label}</strong>
      <PathPreview path={path || t("chooseFolder")} onClick={() => void choose()} />
      {saved && (
        <div className="receive-links">
          <button type="button" className="phone-text-action" onClick={() => void choose(true)}>
            {t("restoreDefault")}
          </button>
        </div>
      )}
      <small>{t("folderPrivacy")}</small>
      {error && (
        <small role="alert" className="receive-error">
          <AlertCircle size={13} aria-hidden />
          {t("folderSaveFailed")}
        </small>
      )}
    </div>
  );
}
