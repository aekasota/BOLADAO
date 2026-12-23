import { motion } from "motion/react";
import { AlertCircle } from "../../ui/icons";
import type { LibraryEntry } from "../../lib/ipc";
import { useT } from "../../i18n";
import { useReduceMotion } from "../../app/motion";
import { useWords } from "../../i18n/words";
import { Button, SPRING_PANEL } from "../../ui/Primitives";
import { ShareButton } from "../../app/MobileChip";

/** What a submit says back: a confirmation (with "Ver Fila") or a problem to fix here. */
export type Notice = { tone: "info" | "warn"; text: string };

export function DrmNotice({ message, onClear }: { message: string | null; onClear: () => void }) {
  const t = useT();
  const reduce = useReduceMotion();
  const w = useWords();
  return (
    <motion.div initial={reduce ? false : { opacity: 0, y: 8 }} animate={{ opacity: 1, y: 0 }} transition={SPRING_PANEL} className="op-panel dl-alert" role="alert">
      <AlertCircle size={16} className="dl-alert-icon" aria-hidden="true" />
      <div className="dl-alert-text">
        <strong>{message}</strong>
        <small>{t.download.drmBody}</small>
      </div>
      <div className="dl-alert-actions">
        <Button variant="secondary" onClick={onClear}>
          {w("Colar outro link", "Paste another link", "Pegar otro enlace")}
        </Button>
      </div>
    </motion.div>
  );
}

export function DuplicateNotice({ entry, onReveal, onAgain }: { entry: LibraryEntry; onReveal: () => void; onAgain: () => void }) {
  const t = useT();
  return (
    <div className="op-panel dl-alert dl-alert-compact" role="status">
      <div className="dl-alert-text">
        <span>
          <strong className="dl-warn-text">{t.download.duplicateTitle}</strong> {t.download.duplicateBody(entry.title, entry.format_badge)}
        </span>
      </div>
      <div className="dl-alert-actions">
        <ShareButton id={entry.id} library />
        <Button size="sm" variant="secondary" onClick={onReveal}>
          {t.download.showInFolder}
        </Button>
        <Button size="sm" variant="primary" onClick={onAgain}>
          {t.download.downloadAgain}
        </Button>
      </div>
    </div>
  );
}

/** Confirmation after a submit, with the way to the Queue. */
export function InfoNotice({ text, onQueue }: { text: string; onQueue: () => void }) {
  const t = useT();
  return (
    <div className="op-panel dl-info" role="status">
      <span>{text}</span>
      <Button size="sm" variant="ghost" onClick={onQueue}>
        {t.download.viewQueue}
      </Button>
    </div>
  );
}

/** A problem with the request, shown beside the buttons that sent it. */
export function WarnNotice({ text }: { text: string }) {
  return (
    <div className="dl-warn" role="alert">
      <AlertCircle size={14} aria-hidden="true" />
      <span>{text}</span>
    </div>
  );
}

export function ProbeSkeleton() {
  const t = useT();
  return (
    <div className="op-panel dl-skeleton" aria-busy="true">
      <div className="dl-skeleton-label" role="status">
        {t.download.reading}
      </div>
      <div className="dl-media-grid">
        <div className="op-skeleton dl-sk-cover" />
        <div className="dl-sk-lines">
          <div className="op-skeleton" style={{ height: 22, width: "75%" }} />
          <div className="op-skeleton" style={{ height: 15, width: "45%" }} />
          <div className="op-skeleton" style={{ height: 34, width: "100%", marginTop: 8 }} />
          <div className="op-skeleton" style={{ height: 38, width: "60%" }} />
        </div>
      </div>
    </div>
  );
}

export type ProbeErrorInfo = { message: string; hint?: string | null; code?: string };

export function ProbeError({ error, busy, onAccounts, onUpdate, onRetry }: {
  error: ProbeErrorInfo;
  busy: boolean;
  onAccounts: () => void;
  onUpdate: () => void;
  onRetry: () => void;
}) {
  const t = useT();
  const login = error.code === "auth_required" || error.code === "bot_check";
  const engine = error.code === "extractor_broken" || error.code === "unsupported_url";
  return (
    <div className="op-panel dl-alert" role="alert">
      <AlertCircle size={16} className="dl-alert-icon" aria-hidden="true" />
      <div className="dl-alert-text">
        <strong>{error.message}</strong>
        {error.hint && <small>{error.hint}</small>}
      </div>
      <div className="dl-alert-actions">
        {login && (
          <Button variant="warn" onClick={onAccounts}>
            {t.queue.connectAccount}
          </Button>
        )}
        {engine && (
          <Button variant="warn" disabled={busy} onClick={onUpdate}>
            {t.queue.updateYtdlpRetry}
          </Button>
        )}
        <Button variant="secondary" disabled={busy} onClick={onRetry}>
          {t.queue.retry}
        </Button>
      </div>
    </div>
  );
}

/** Notice of the yt2 music folder import, until dismissed. */
export function MigratedNotice({ folder, onClose }: { folder: string; onClose: () => void }) {
  const t = useT();
  return (
    <div className="dl-migrated">
      <span>
        {t.download.migratedFromYt2} <strong className="font-mono-num">{folder}</strong>
      </span>
      <Button size="sm" variant="ghost" onClick={onClose}>
        {t.download.closeNotice}
      </Button>
    </div>
  );
}

