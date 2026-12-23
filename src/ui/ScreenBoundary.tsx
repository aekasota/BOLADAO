import React, { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Button } from "./Primitives";
import { Disclosure } from "./Disclosure";
import { StableLabel } from "./StableLabel";
import { useLang } from "../i18n";
import { useAppStore } from "../stores/appStore";

export type UiError = { at: number; scope: string; message: string; component: string };

const recent: UiError[] = [];
/** Last interface failures of this session (at most 20), without private data. */
export function recentUiErrors(): UiError[] {
  return recent.slice();
}

/** Error text without private data: links, Windows, UNC and Unix paths are cut out. */
export function safeErrorText(error: unknown): string {
  const raw = error instanceof Error ? error.name + ": " + error.message : String(error);
  return raw
    .replace(/[a-z][a-z0-9+.-]*:\/\/[^\s"'<>]+/gi, "<link>")
    .replace(/\\\\[^\s"'<>|]+/g, "<path>")
    .replace(/\b[A-Za-z]:[\\/][^\s"'<>|]*/g, "<path>")
    .replace(/(^|[\s"'(=])~?\/[^\s"'<>|]*\/[^\s"'<>|]*/g, "$1<path>")
    .replace(/\s+/g, " ")
    .trim()
    .slice(0, 300);
}

/** Name of the component that failed, from React's component stack. */
export function failedComponent(stack: string | null | undefined): string {
  const m = /(?:at|in) ([A-Z][\w$]*)/.exec(stack ?? "");
  return m ? m[1] : "";
}

function record(entry: UiError) {
  recent.push(entry);
  if (recent.length > 20) recent.shift();
  console.error("[Boladão] interface", entry.scope, entry.component, entry.message);
  // Written to the diagnostic log when the backend offers the command; nothing else depends on it.
  void invoke("record_ui_error", { scope: entry.scope, component: entry.component, message: entry.message }).catch(
    () => undefined,
  );
}

type Props = React.PropsWithChildren<{
  /** Where the failure happened, for the log ("download", "studio"). */
  name?: string;
  /** For a dialog (the Oficina): the recovery covers the window, and leaving it closes the dialog. */
  overlay?: boolean;
}>;

function Recovery({ reset, overlay, details }: { reset: () => void; overlay?: boolean; details: string }) {
  const lang = useLang(),
    go = useAppStore((s) => s.setActiveTab);
  const [copied, setCopied] = useState(false);
  const t = (pt: string, en: string, es: string) => (lang === "en" ? en : lang === "es" ? es : pt);
  const copyLabel = t("Copiar detalhes", "Copy details", "Copiar detalles"),
    copiedLabel = t("Copiado", "Copied", "Copiado");
  const panel = (
    <div
      role="alert"
      className="op-panel"
      style={{ width: "100%", maxWidth: 480, margin: overlay ? 0 : "8vh auto", padding: 24, display: "grid", gap: 14 }}
    >
      <p style={{ margin: 0, fontSize: "var(--fs-body)", lineHeight: "var(--lh-body)" }}>
        {overlay
          ? t(
              "A Oficina encontrou um erro e foi fechada. A fila continua em segundo plano.",
              "The Workshop hit an error and closed. The queue is still running.",
              "El Taller encontró un error y se cerró. La cola sigue en segundo plano.",
            )
          : t(
              "Não foi possível abrir esta tela. A fila continua em segundo plano.",
              "Couldn't open this screen. The queue is still running.",
              "No se pudo abrir esta pantalla. La cola sigue en segundo plano.",
            )}
      </p>
      <div style={{ display: "flex", flexWrap: "wrap", gap: 8 }}>
        <Button variant="primary" size="sm" onClick={reset}>
          {overlay ? t("Fechar", "Close", "Cerrar") : t("Tentar de novo", "Try again", "Reintentar")}
        </Button>
        {!overlay && (
          <Button
            variant="secondary"
            size="sm"
            onClick={() => {
              go("download");
              reset();
            }}
          >
            {t("Ir para Baixar", "Go to Download", "Ir a Descargar")}
          </Button>
        )}
      </div>
      {details && (
        <Disclosure summary={t("Detalhes", "Details", "Detalles")}>
          <div style={{ display: "grid", gap: 8, paddingTop: 4 }}>
            <code
              className="selectable"
              style={{
                fontFamily: "var(--font-mono)",
                fontSize: "var(--fs-meta)",
                lineHeight: "var(--lh-meta)",
                color: "var(--text-2)",
                overflowWrap: "anywhere",
              }}
            >
              {details}
            </code>
            <div>
              <Button
                variant="ghost"
                size="sm"
                onClick={() =>
                  void navigator.clipboard
                    ?.writeText(details)
                    .then(() => {
                      setCopied(true);
                      setTimeout(() => setCopied(false), 1600);
                    })
                    .catch(() => undefined)
                }
              >
                <StableLabel options={[copyLabel, copiedLabel]} value={copied ? copiedLabel : copyLabel} />
              </Button>
            </div>
          </div>
        </Disclosure>
      )}
    </div>
  );
  return overlay ? (
    <div
      style={{
        position: "fixed",
        inset: 0,
        zIndex: 2000,
        display: "grid",
        placeItems: "center",
        padding: 16,
        background: "var(--veil)",
      }}
    >
      {panel}
    </div>
  ) : (
    panel
  );
}

/**
 * Keeps a failure inside one screen. "Try again" mounts the screen afresh (state included);
 * the failure is kept, without private data, for the diagnostic.
 */
export class ScreenBoundary extends React.Component<Props, { failed: boolean; details: string; round: number }> {
  state = { failed: false, details: "", round: 0 };
  static getDerivedStateFromError() {
    return { failed: true };
  }
  componentDidCatch(error: unknown, info: React.ErrorInfo) {
    const entry: UiError = {
      at: Date.now(),
      scope: this.props.name ?? (this.props.overlay ? "dialog" : "screen"),
      message: safeErrorText(error),
      component: failedComponent(info.componentStack),
    };
    record(entry);
    this.setState({ details: [entry.component, entry.message].filter(Boolean).join(" · ") });
  }
  render() {
    return this.state.failed ? (
      <Recovery
        overlay={this.props.overlay}
        details={this.state.details}
        reset={() => this.setState((s) => ({ failed: false, details: "", round: s.round + 1 }))}
      />
    ) : (
      <React.Fragment key={this.state.round}>{this.props.children}</React.Fragment>
    );
  }
}
