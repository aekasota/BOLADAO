import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { AlertCircle, FolderOpen, X } from "lucide-react";
import { api } from "../lib/ipc";
import { forPlatform } from "../lib/platform";
import { useWords } from "../i18n/words";
import { Button } from "../ui/Primitives";
import "./startup.css";

/** `startup_status`: the app always opens, even when the database does not. */
export type StoreHealth = "ok" | "read_only" | "unavailable";
export interface StartupStatus {
  queue: StoreHealth;
  library: StoreHealth;
  backup: string | null;
}

const PROFILE = forPlatform({
  windows: "%APPDATA%\\Boladao",
  macos: "~/Library/Application Support/Boladao",
  linux: "~/.config/boladao",
});

/** A fixed notice under the header while the queue or the Library opened in a degraded state. */
export function StartupNotice() {
  const w = useWords();
  const [status, setStatus] = useState<StartupStatus | null>(null);
  const [hidden, hide] = useState(false);
  const [failed, fail] = useState(false);
  useEffect(() => {
    let live = true;
    // An older backend without the command opened normally: nothing to report.
    void invoke<StartupStatus>("startup_status")
      .then((s) => {
        if (live) setStatus(s);
      })
      .catch(() => {});
    return () => {
      live = false;
    };
  }, []);
  if (!status || hidden) return null;
  const lines: string[] = [];
  if (status.queue === "read_only")
    lines.push(
      w(
        "A fila abriu somente para leitura. O que mudar nela agora não fica salvo.",
        "The queue opened read-only. Changes to it won't be saved.",
        "La cola se abrió solo para lectura. Los cambios no se guardarán.",
      ),
    );
  else if (status.queue === "unavailable")
    lines.push(
      w(
        "Não foi possível abrir a fila. Os downloads funcionam, mas a fila não fica salva.",
        "The queue couldn't be opened. Downloads work, but the queue isn't saved.",
        "No se pudo abrir la cola. Las descargas funcionan, pero la cola no se guarda.",
      ),
    );
  if (status.library === "read_only")
    lines.push(
      w(
        "A Biblioteca abriu somente para leitura. Downloads novos aparecem até você fechar o app, mas não ficam salvos.",
        "The Library opened read-only. New downloads show up until you close the app, but aren't saved.",
        "La Biblioteca se abrió solo para lectura. Las descargas nuevas aparecen hasta que cierres la app, pero no se guardan.",
      ),
    );
  else if (status.library === "unavailable")
    lines.push(
      w(
        "Não foi possível abrir a Biblioteca. Seus arquivos continuam no disco.",
        "The Library couldn't be opened. Your files are still on disk.",
        "No se pudo abrir la Biblioteca. Tus archivos siguen en el disco.",
      ),
    );
  if (!lines.length) return null;
  return (
    <div className="startup-notice" role="alert">
      <AlertCircle size={16} aria-hidden="true" />
      <div className="startup-notice-text">
        {lines.map((line) => (
          <span key={line}>{line}</span>
        ))}
        <small>
          {failed
            ? w(
                `Não foi possível abrir a pasta. Ela fica em ${PROFILE}.`,
                `Couldn't open the folder. It's at ${PROFILE}.`,
                `No se pudo abrir la carpeta. Está en ${PROFILE}.`,
              )
            : w(
                "Confira o espaço livre e a permissão da pasta do perfil e reinicie o Boladão.",
                "Check free space and the profile folder permissions, then restart Boladão.",
                "Revisa el espacio libre y los permisos de la carpeta del perfil y reinicia Boladão.",
              )}
          {status.backup && (
            <>
              {" "}
              {w("Cópia de segurança:", "Backup copy:", "Copia de seguridad:")}{" "}
              <span className="font-mono-num">{status.backup}</span>
            </>
          )}
        </small>
      </div>
      <Button
        size="sm"
        variant="warn"
        onClick={() => {
          fail(false);
          api.openDataFolder("roaming").catch(() => fail(true));
        }}
      >
        <FolderOpen size={13} />
        {w("Mostrar pasta do perfil", "Show profile folder", "Mostrar carpeta del perfil")}
      </Button>
      <button
        type="button"
        className="startup-notice-close"
        aria-label={w("Ocultar aviso", "Hide notice", "Ocultar aviso")}
        onClick={() => hide(true)}
      >
        <X size={14} />
      </button>
    </div>
  );
}
