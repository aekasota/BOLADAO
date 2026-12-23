// Phones panel, Conversation view.
import React, { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { ArrowDown, ChevronLeft, MoreHorizontal, Paperclip, Pencil, Send, Trash2, Unplug, X, AlertCircle } from "../../ui/icons";
import { api, phoneApi, type ConversationSummary, type PhoneEvent } from "../../lib/ipc";
import { useSettingsStore } from "../../stores/settingsStore";
import { Bubble } from "../../ui/Bubble";
import { Button, Popover } from "../../ui/Primitives";
import { Windowed } from "../../ui/Windowed";
import { formatCount, formatTime } from "../../i18n";
import { useWords } from "../../i18n/words";
import { useNostalgia } from "../../theme/nostalgia/active";
import { binary } from "../../mobile/api";
import { LinkCard, ReceiveCard, RequestCard, SentCard, TextRow } from "./cards";
import { exchange, usePhone } from "./context";
import { Avatar } from "./List";
import { SizeToggle } from "./SizeToggle";
import { collectPages, inFlight, mergeEvents, pairing, presence, timeline, type Item } from "./model";
import { ShareSelection } from "../ShareSelection";
import { count, historyError, type PhoneKey } from "./text";

type Sheet = { type: "forget" } | { type: "interrupt"; then: () => void } | { type: "share"; paths: string[] };
type Outbox = { id: string; text: string; at: number };

/** Nostalgia theme: "Fulano diz:" over the first text of each turn, as in the messengers of the time. */
function Says({ name }: { name?: string }) {
  const w = useWords();
  if (!useNostalgia()) return null;
  return (
    <p className="phone-says" data-side={name ? "in" : "out"}>
      {name ? w(`${name} diz:`, `${name} says:`, `${name} dice:`) : w("Você diz:", "You say:", "Tú dices:")}
    </p>
  );
}

function ItemView({ item, name }: { item: Item; name: string }) {
  if (item.type === "day")
    return (
      <div className="phone-day">
        <span>{item.label}</span>
      </div>
    );
  if (item.type === "unread") return <UnreadDivider />;
  if (item.type === "text")
    return (
      <div className="phone-item" data-near={item.near || undefined}>
        {!item.near && <Says name={item.event.direction === "in" ? name : undefined} />}
        <TextRow event={item.event} tail={item.tail} />
      </div>
    );
  const card =
    item.kind === "download" && item.direction === "in" ? (
      <RequestCard events={item.events} />
    ) : item.kind === "link" ? (
      <LinkCard events={item.events} />
    ) : item.kind === "file" && item.direction === "in" ? (
      <ReceiveCard events={item.events} />
    ) : (
      <SentCard events={item.events} kind={item.kind === "download" ? "download" : "file"} />
    );
  return (
    <div className="phone-item" data-near={item.near || undefined} data-side={item.direction} data-ref={item.ref ?? undefined}>
      {card}
    </div>
  );
}
function UnreadDivider() {
  const { t } = usePhone();
  return (
    <div className="phone-unread" data-unread-divider>
      <span>{t("unreadDivider")}</span>
    </div>
  );
}

export function Conversation({
  summary,
  tick,
  target,
  back,
  close,
  connect,
  setEscape,
  reloadList,
}: {
  summary: ConversationSummary;
  /** Bumped on each `phone:conversation` event for this phone. */
  tick: number;
  /** A `ref` to scroll to once loaded (from `phone-panel` detail). */
  target?: string;
  back: () => void;
  close: () => void;
  connect: () => void;
  setEscape: (fn: (() => boolean) | null) => void;
  reloadList: () => void;
}) {
  // `phone`: this conversation's own live session. Every action here goes to it.
  const { t, lang, status, phone, now } = usePhone();
  const id = summary.device_id;
  const online = !!phone;
  const state = presence(online, phone?.away);
  const [events, setEvents] = useState<PhoneEvent[]>();
  const [next, setNext] = useState<string | null>(null);
  // The text of a failed load; "missing" (a phone forgotten meanwhile) has its own.
  const [failed, setFailed] = useState<PhoneKey | "">("");
  const [older, setOlder] = useState<"idle" | "loading" | "failed">("idle");
  const [olderError, setOlderError] = useState<PhoneKey>("olderFailed");
  const [sheet, setSheet] = useState<Sheet>();
  const [sheetError, setSheetError] = useState("");
  const [renaming, setRenaming] = useState(false);
  const [renameFailed, setRenameFailed] = useState<PhoneKey | "">("");
  const [menu, setMenu] = useState(false);
  const [draft, setDraft] = useState("");
  const [sending, setSending] = useState(false);
  const [outbox, setOutbox] = useState<Outbox[]>([]);
  const [atBottom, setAtBottom] = useState(true);
  const [fresh, setFresh] = useState(false);
  const [announce, setAnnounce] = useState("");
  // The divider stays where it was when the conversation opened.
  const unreadAtOpen = useRef(summary.unread);
  const scroller = useRef<HTMLDivElement>(null);
  const field = useRef<HTMLTextAreaElement>(null);
  const backButton = useRef<HTMLButtonElement>(null);
  const moreButton = useRef<HTMLButtonElement>(null);
  const stick = useRef(true);
  const anchor = useRef<{ height: number; top: number } | null>(null);
  const placed = useRef(false);
  const quota = useSettingsStore((s) => s.settings.upload_session_gib ?? 32);

  // ── Data ──────────────────────────────────────────────────────────────────────
  const fetchPage = useCallback((cursor?: string | null) => phoneApi.conversation(id, cursor), [id]);
  // The oldest event on screen: a refresh renews everything down to it.
  const oldestShown = useRef<PhoneEvent | undefined>(undefined);
  const loadLatest = useCallback(async () => {
    try {
      const page = await collectPages(fetchPage, oldestShown.current);
      setFailed("");
      setEvents((current) => {
        if (current) {
          const known = new Set(current.map((e) => e.id));
          const arrived = page.events.filter((e) => !known.has(e.id) && e.direction === "in");
          const texts = arrived.filter((e) => e.kind === "text").length;
          const files = arrived.filter((e) => e.kind === "file").length;
          if (texts) setAnnounce(t("announceText", { name: summary.name }));
          else if (files) setAnnounce(count(t, "announceFile", "announceFiles", files, { name: summary.name }));
          if (arrived.length && !stick.current) setFresh(true);
        }
        // The fresh pages replace the set: new states, and nothing forgotten stays.
        return mergeEvents([], page.events);
      });
      oldestShown.current = page.events[page.events.length - 1];
      setNext(page.next);
    } catch (error) {
      setFailed(historyError(error) ?? "openFailed");
    }
  }, [fetchPage, summary.name, t]);
  // Events come in bursts (a batch writes one per file): reload once per burst.
  useEffect(() => {
    const timer = window.setTimeout(() => void loadLatest(), tick ? 120 : 0);
    return () => window.clearTimeout(timer);
  }, [loadLatest, tick]);
  const loadOlder = async () => {
    if (!next || older === "loading") return;
    setOlder("loading");
    try {
      const page = await collectPages(fetchPage, undefined, 40, next);
      const el = scroller.current;
      if (el) anchor.current = { height: el.scrollHeight, top: el.scrollTop };
      setEvents((current) => mergeEvents(current ?? [], page.events));
      if (page.events.length) oldestShown.current = page.events[page.events.length - 1];
      setNext(page.next);
      setOlder("idle");
    } catch (error) {
      setOlderError(historyError(error) ?? "olderFailed");
      setOlder("failed");
    }
  };

  // ── Timeline ────────────────────────────────────────────────────────────────────
  const items = useMemo(
    () =>
      events ? timeline(events, unreadAtOpen.current, lang, now, { today: t("today"), yesterday: t("yesterday") }) : [],
    [events, lang, now, t],
  );
  // Keep the reading position when older messages arrive above it.
  useLayoutEffect(() => {
    const el = scroller.current;
    const a = anchor.current;
    if (!el || !a) return;
    anchor.current = null;
    el.scrollTop = a.top + (el.scrollHeight - a.height);
  }, [items]);
  // First placement: the bottom, or the "Unread" divider at the top, or the target card.
  useLayoutEffect(() => {
    const el = scroller.current;
    if (!el || !events || placed.current) return;
    placed.current = true;
    const ref = target ? el.querySelector<HTMLElement>(`[data-ref="${CSS.escape(target)}"]`) : null;
    const divider = el.querySelector<HTMLElement>("[data-unread-divider]");
    if (ref) {
      stick.current = false;
      ref.scrollIntoView({ block: "center" });
    } else if (divider) {
      stick.current = false;
      el.scrollTop = divider.offsetTop - 8;
    } else el.scrollTop = el.scrollHeight;
  }, [events, target]);
  // While the reader is at the end, new content keeps the end in view.
  useEffect(() => {
    const el = scroller.current;
    const content = el?.firstElementChild;
    if (!el || !content) return;
    const observer = new ResizeObserver(() => {
      if (stick.current) el.scrollTop = el.scrollHeight;
    });
    observer.observe(content);
    return () => observer.disconnect();
  }, [events !== undefined]);
  const onScroll = () => {
    const el = scroller.current;
    if (!el) return;
    const bottom = el.scrollHeight - el.scrollTop - el.clientHeight < 48;
    stick.current = bottom;
    setAtBottom(el.scrollHeight - el.scrollTop - el.clientHeight < el.clientHeight);
    if (bottom) setFresh(false);
    if (el.scrollTop < 200 && next && older === "idle") void loadOlder();
  };
  // Read once the end is in view and the window has focus, after 500 ms.
  useEffect(() => {
    if (!summary.unread || !stick.current || !events) return;
    const timer = window.setTimeout(() => {
      if (!document.hasFocus() || !stick.current) return;
      void phoneApi
        .markRead(id)
        .then(reloadList)
        .catch(() => {});
    }, 500);
    return () => window.clearTimeout(timer);
  }, [summary.unread, events, atBottom, id, reloadList]);

  // ── Focus and Esc ──────────────────────────────────────────────────
  useEffect(() => {
    if (online) field.current?.focus({ preventScroll: true });
    else backButton.current?.focus({ preventScroll: true });
    // Only on arrival.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
  useEffect(() => {
    setEscape(() => {
      if (renaming) {
        setRenaming(false);
        return true;
      }
      if (sheet) {
        setSheet(undefined);
        setSheetError("");
        return true;
      }
      return false;
    });
    return () => setEscape(null);
  }, [renaming, sheet, setEscape]);

  // ── Actions ─────────────────────────────────────────────────────────────────────
  // Only this phone's transfers: disconnecting it leaves the other phones untouched.
  const transfers = inFlight(status, phone);
  const guarded = (then: () => void) => (transfers ? setSheet({ type: "interrupt", then }) : then());
  const disconnect = () => {
    const device = phone?.device;
    if (!device) return;
    guarded(() => {
      void api.mobile("disconnect", { device }).catch(() => {});
      setSheet(undefined);
    });
  };
  const sendText = async (text: string, retry?: string) => {
    if (!text.trim() || sending) return;
    setSending(true);
    try {
      await exchange(phone?.device, "text", { message: text });
      if (retry) setOutbox((o) => o.filter((m) => m.id !== retry));
      else setDraft("");
    } catch {
      if (!retry) {
        setOutbox((o) => [...o, { id: "local-" + Date.now(), text, at: Date.now() }]);
        setDraft("");
      }
    } finally {
      setSending(false);
    }
  };
  const attach = async () => {
    try {
      const paths = await open({ multiple: true });
      const list = Array.isArray(paths) ? paths : paths ? [paths] : [];
      if (list.length) setSheet({ type: "share", paths: list });
    } catch {
      // The dialog closed without a choice.
    }
  };
  const rename = async (value: string) => {
    setRenaming(false);
    const name = value.trim().replace(/\s+/g, " ").slice(0, 40);
    if (!name || name === summary.name) return;
    try {
      await phoneApi.rename(id, name);
      reloadList();
    } catch (error) {
      setRenameFailed(historyError(error) ?? "renameFailed");
      window.setTimeout(() => setRenameFailed(""), 4000);
    }
  };
  const forget = async () => {
    setSheetError("");
    try {
      await phoneApi.forget(id);
      reloadList();
      back();
    } catch (error) {
      setSheetError(t(historyError(error) ?? "forgetFailed"));
    }
  };

  // ── View ────────────────────────────────────────────────────────────────────────
  const line2 = renameFailed ? t(renameFailed) : state === "online" ? t("online") : state === "away" ? t("awayHeader") : t("offline");
  const auto = online && phone?.exchange?.automatic;
  // Disconnected while `limit` other phones are connected: no room to connect this one.
  const full = !online && pairing(status) === "full";
  const length = draft.length;
  return (
    <>
      <header className="phone-head phone-head-conversation">
        <button ref={backButton} type="button" className="phone-icon phone-icon-28" aria-label={t("back")} onClick={back}>
          <ChevronLeft size={18} aria-hidden />
        </button>
        <Avatar state={state} size={26} />
        <div className="phone-head-name">
          {renaming ? (
            <input
              className="phone-rename"
              aria-label={t("renameAria")}
              defaultValue={summary.name}
              maxLength={40}
              spellCheck={false}
              autoFocus
              onFocus={(e) => e.currentTarget.select()}
              onBlur={(e) => void rename(e.currentTarget.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter") {
                  e.preventDefault();
                  void rename(e.currentTarget.value);
                }
              }}
            />
          ) : (
            <strong>{summary.name}</strong>
          )}
          <span data-tone={renameFailed ? "warn" : state === "online" ? "ok" : state === "away" ? "warn" : undefined}>{line2}</span>
        </div>
        <Popover.Root open={menu} onOpenChange={setMenu}>
          <Popover.Trigger asChild>
            <button ref={moreButton} type="button" className="phone-icon phone-icon-28" aria-label={t("more")}>
              <MoreHorizontal size={18} aria-hidden />
            </button>
          </Popover.Trigger>
          <Popover.Portal>
            <Popover.Content
              className="op-panel phone-menu"
              align="end"
              sideOffset={4}
              collisionPadding={10}
              role="menu"
              aria-label={t("more")}
              onKeyDown={(e) => {
                const rows = Array.from(e.currentTarget.querySelectorAll<HTMLElement>('[role="menuitem"]'));
                const i = rows.indexOf(document.activeElement as HTMLElement);
                const step = e.key === "ArrowDown" ? 1 : e.key === "ArrowUp" ? -1 : 0;
                if (!step) return;
                e.preventDefault();
                rows[(i + step + rows.length) % rows.length]?.focus();
              }}
            >
              <button
                type="button"
                role="menuitem"
                className="lang-pop-row"
                onClick={() => {
                  setMenu(false);
                  setRenaming(true);
                }}
              >
                <Pencil size={15} aria-hidden />
                <span>{t("rename")}</span>
              </button>
              {online && (
                <button
                  type="button"
                  role="menuitem"
                  className="lang-pop-row"
                  onClick={() => {
                    setMenu(false);
                    disconnect();
                  }}
                >
                  <Unplug size={15} aria-hidden />
                  <span>{t("disconnect")}</span>
                </button>
              )}
              <button
                type="button"
                role="menuitem"
                className="lang-pop-row phone-menu-warn"
                onClick={() => {
                  setMenu(false);
                  setSheetError("");
                  setSheet({ type: "forget" });
                }}
              >
                <Trash2 size={15} aria-hidden />
                <span>{online ? t("forgetOnline") : t("forget")}</span>
              </button>
            </Popover.Content>
          </Popover.Portal>
        </Popover.Root>
        <SizeToggle />
        <button type="button" className="phone-icon phone-icon-28" aria-label={t("close")} onClick={close}>
          <X size={16} aria-hidden />
        </button>
      </header>
      {auto && (
        <div className="phone-strip phone-strip-auto">
          <span className="phone-strip-text">
            {t("autoStrip", {
              used: binary(phone?.exchange?.received ?? 0, lang),
              quota: binary(quota * 1024 ** 3, lang),
            })}
          </span>
          <button
            type="button"
            className="phone-text-action"
            onClick={() => void exchange(phone?.device, "revoke").catch(() => {})}
          >
            {t("askAgain")}
          </button>
        </div>
      )}
      <div className="phone-timeline-wrap">
        <div className="phone-timeline" ref={scroller} onScroll={onScroll} role="log" aria-label={summary.name}>
          <div className="phone-timeline-content">
            {older === "loading" && <div className="phone-older op-skeleton" aria-label={t("loadingOlder")} role="status" />}
            {older === "failed" && (
              <p className="phone-older-failed">
                <span>{t(olderError)}</span>
                <button type="button" className="phone-text-action" onClick={() => void loadOlder()}>
                  {t("retry")}
                </button>
              </p>
            )}
            {failed && !events ? (
              <div className="phone-failure" role="alert">
                <AlertCircle size={18} aria-hidden />
                <p>{t(failed || "openFailed")}</p>
                {failed === "conversationGone" ? (
                  <Button size="sm" onClick={back}>
                    {t("back")}
                  </Button>
                ) : (
                  <Button size="sm" onClick={() => void loadLatest()}>
                    {t("retry")}
                  </Button>
                )}
              </div>
            ) : events && items.length === 0 && outbox.length === 0 ? (
              <p className="phone-meta phone-center phone-empty-conversation">
                {online ? t("emptyConversationOnline", { name: summary.name }) : t("emptyConversation")}
              </p>
            ) : (
              <Windowed items={items} rowKey={(i) => i.key} estimate={64}>
                {(item) => <ItemView key={item.key} item={item} name={summary.name} />}
              </Windowed>
            )}
            {outbox.map((m) => (
              <div key={m.id} className="phone-item">
                <Says />
                <div className="phone-text" data-side="out">
                  <Bubble side="out" tail failed time={formatTime(m.at, lang)}>
                    {m.text}
                  </Bubble>
                  <p className="phone-not-sent">
                    <span>{t("notSent")}</span>
                    <button
                      type="button"
                      className="phone-text-action"
                      disabled={sending || !online}
                      onClick={() => void sendText(m.text, m.id)}
                    >
                      {t("retry")}
                    </button>
                  </p>
                </div>
              </div>
            ))}
          </div>
        </div>
        {!atBottom && (
          <button
            type="button"
            className="phone-jump"
            aria-label={t("jumpLatest")}
            onClick={() => {
              const el = scroller.current;
              if (el) el.scrollTo({ top: el.scrollHeight });
              stick.current = true;
              setFresh(false);
            }}
          >
            <ArrowDown size={16} aria-hidden />
            {fresh && <i />}
          </button>
        )}
        <p className="phone-sr" aria-live="polite">
          {announce}
        </p>
      </div>
      {sheet?.type === "forget" ? (
        <div className="phone-sheet">
          <strong>{t("forgetTitle", { name: summary.name })}</strong>
          <p className="phone-small">
            {t("forgetBody")}
            {online ? t("forgetBodyOnline") : ""}
          </p>
          {sheetError && (
            <p className="phone-card-error" role="alert">
              <AlertCircle size={13} aria-hidden />
              <span>{sheetError}</span>
            </p>
          )}
          <div className="phone-sheet-actions">
            <Button size="sm" autoFocus onClick={() => setSheet(undefined)}>
              {t("cancel")}
            </Button>
            <Button size="sm" variant="warn" onClick={() => void forget()}>
              {t("forgetConfirm")}
            </Button>
          </div>
        </div>
      ) : sheet?.type === "interrupt" ? (
        <div className="phone-sheet">
          <strong>{count(t, "interruptOne", "interruptMany", transfers)}</strong>
          <p className="phone-small">{t("interruptBody")}</p>
          <div className="phone-sheet-actions">
            <Button size="sm" autoFocus onClick={() => setSheet(undefined)}>
              {t("goBack")}
            </Button>
            <Button size="sm" variant="warn" onClick={sheet.then}>
              {t("interruptConfirm")}
            </Button>
          </div>
        </div>
      ) : sheet?.type === "share" && phone ? (
        <ShareSelection
          device={phone.device}
          paths={sheet.paths}
          select={(paths) => setSheet(paths.length ? { type: "share", paths } : undefined)}
        />
      ) : online ? (
        <form
          className="phone-composer"
          onSubmit={(e) => {
            e.preventDefault();
            void sendText(draft);
          }}
        >
          <button type="button" className="phone-icon phone-icon-36" aria-label={t("attach")} onClick={() => void attach()}>
            <Paperclip size={18} aria-hidden />
          </button>
          <div className="phone-field">
            <textarea
              ref={field}
              rows={1}
              maxLength={1000}
              spellCheck={false}
              value={draft}
              placeholder={t("placeholder", { name: summary.name })}
              aria-label={t("placeholder", { name: summary.name })}
              onChange={(e) => setDraft(e.target.value)}
              onKeyDown={(e) => {
                // Enter or Ctrl/⌘+Enter sends; Shift+Enter breaks the line; never during IME composition.
                if (e.key !== "Enter" || e.nativeEvent.isComposing || e.shiftKey) return;
                e.preventDefault();
                void sendText(draft);
              }}
            />
            {length >= 900 && (
              <span className="phone-counter" data-full={length >= 1000 || undefined}>
                {formatCount(length, lang)}/{formatCount(1000, lang)}
              </span>
            )}
          </div>
          <button
            type="submit"
            className="phone-icon phone-icon-36 phone-send"
            aria-label={t("send")}
            disabled={!draft.trim() || sending}
          >
            <Send size={16} aria-hidden />
          </button>
        </form>
      ) : (
        <div className="phone-offline">
          <span>{full ? t("limitOffline", { n: status.limit ?? status.phones?.length ?? 0 }) : t("offlineNotice")}</span>
          <Button size="sm" disabled={full} onClick={connect}>
            {t("connect")}
          </Button>
        </div>
      )}
    </>
  );
}
