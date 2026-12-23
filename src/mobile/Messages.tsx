import { memo, useEffect, useLayoutEffect, useRef, useState } from "react";
import { AlertCircle, Check, Copy, MessagesSquare, Send } from "lucide-react";
import { copyText, hour, message, sendText } from "./api";
import { sharedLink } from "./order";
import { Bubble } from "../ui/Bubble";
import { mobileText, type MobileText } from "../i18n/mobile";

export type Message = { id: string; at: number; direction: "in" | "out"; text: string };

/**
 * The messages of the current connection, in the same bubbles as the
 * desktop. "in" was written on this phone (right), "out" came from the computer (left).
 */
type Props = { lang: string; messages?: Message[]; text?: string | null };
export const Messages = memo(function Messages({ lang, messages, text: last }: Props) {
  const t = mobileText(lang);
  // Until the server sends the list, the last shared text stands alone.
  const list: Message[] = messages ?? (last ? [{ id: "last", at: 0, direction: "out", text: last }] : []);
  const [draft, setDraft] = useState("");
  const [failed, setFailed] = useState<string>();
  const [why, explain] = useState<MobileText>("notSent");
  const [busy, setBusy] = useState(false);
  // Above the pace of the computer (busy) the text waits and goes on its own.
  const [pacing, pace] = useState(false);
  const [copied, setCopied] = useState<{ id: string; ok: boolean }>();
  const log = useRef<HTMLDivElement>(null);
  const field = useRef<HTMLTextAreaElement>(null);
  const newest = list[list.length - 1]?.id;
  // New messages land at the bottom of the log box, never by scrolling the page.
  useLayoutEffect(() => {
    const box = log.current;
    if (box) box.scrollTop = box.scrollHeight;
  }, [newest]);
  // The field grows with the text (by hand without field-sizing) and stays whole above the keyboard.
  useLayoutEffect(() => {
    const el = field.current;
    if (!el) return;
    if (!CSS.supports("field-sizing", "content")) {
      el.style.height = "0";
      el.style.height = el.scrollHeight + 2 + "px";
    }
    if (draft && document.activeElement === el) el.scrollIntoView({ block: "nearest" });
  }, [draft]);
  useEffect(() => {
    if (!copied) return;
    const timer = window.setTimeout(() => setCopied(undefined), copied.ok ? 1600 : 5000);
    return () => window.clearTimeout(timer);
  }, [copied]);
  async function submit(text: string) {
    if (!text.trim() || busy) return;
    setBusy(true);
    try {
      await sendText(text, () => pace(true));
      // What was typed meanwhile stays.
      setDraft((now) => (now === text ? "" : now));
      setFailed(undefined);
    } catch (error) {
      // Not sent: the reason when the computer gave one, else the plain fact.
      const reason = message(error);
      explain(reason === "error" ? "notSent" : reason);
      setFailed(text);
    } finally {
      pace(false);
      setBusy(false);
    }
  }
  return (
    <section className="op-panel messages" aria-labelledby="messages-title">
      <h2 id="messages-title" className="section-title">
        <MessagesSquare size={17} aria-hidden />
        {t("messages")}
      </h2>
      <div className="msg-log" role="log" aria-live="polite" ref={log}>
        {list.length === 0 && <p className="msg-empty">{t("noMessages")}</p>}
        {list.map((m, i) => {
          const next = list[i + 1];
          const tail = !next || next.direction !== m.direction || next.at - m.at > 300000;
          const prev = list[i - 1];
          const near = !!prev && prev.direction === m.direction && m.at - prev.at <= 300000;
          const link = sharedLink(m.text);
          const mine = m.direction === "in";
          return (
            <div key={m.id} className="msg" data-side={mine ? "out" : "in"} data-tail={tail} data-near={near}>
              {/* Seen from this phone: its own messages go right, in the inverted bubble. */}
              <Bubble
                side={mine ? "out" : "in"}
                tail={tail}
                time={m.at > 0 ? hour(m.at, lang) : ""}
                dateTime={m.at > 0 ? new Date(m.at).toISOString() : undefined}
              >
                {m.text}
              </Bubble>
              {!mine && (
                <div className="msg-actions">
                  {link && (
                    <button
                      type="button"
                      className="text-action"
                      onClick={() => window.dispatchEvent(new CustomEvent("compose-link", { detail: link }))}
                    >
                      {t("useInDownload")}
                    </button>
                  )}
                  <button type="button" className="text-action" onClick={() => void copyText(link || m.text).then((ok) => setCopied({ id: m.id, ok }))}>
                    {copied?.id === m.id && copied.ok ? <Check size={14} aria-hidden /> : <Copy size={14} aria-hidden />}
                    {copied?.id === m.id ? t(copied.ok ? "copied" : "copyHold") : t(link ? "copyLink" : "copy")}
                  </button>
                </div>
              )}
            </div>
          );
        })}
      </div>
      {pacing && <small role="status">{t("busyRetrying")}</small>}
      {failed !== undefined && (
        <p role="alert" className="alert">
          <AlertCircle size={14} aria-hidden />
          <span>{t(why)}</span>
          <button type="button" className="text-action" disabled={busy} onClick={() => void submit(failed)}>
            {t("retry")}
          </button>
        </p>
      )}
      <form
        className="msg-compose"
        onSubmit={(e) => {
          e.preventDefault();
          void submit(draft);
        }}
      >
        <textarea
          ref={field}
          aria-label={t("messageTo")}
          placeholder={t("messageHint")}
          maxLength={1000}
          rows={1}
          spellCheck={false}
          value={draft}
          onChange={(e) => setDraft(e.target.value)}
        />
        <button type="submit" className="msg-send" aria-label={t("sendText")} disabled={busy || !draft.trim()}>
          <Send size={18} aria-hidden />
        </button>
      </form>
    </section>
  );
});
