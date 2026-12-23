// Phones panel, List view (connection strip, invite and conversations) and Pairing view
// (the invite for another phone while others stay connected).
import React, { useEffect, useRef, useState } from "react";
import { AlertCircle, Check, ChevronLeft, CircleHelp, Copy, Info, RefreshCw, Smartphone, X } from "../../ui/icons";
import type { ConversationSummary } from "../../lib/ipc";
import { Button } from "../../ui/Primitives";
import { Disclosure } from "../../ui/Disclosure";
import { Tooltip } from "../../ui/Tooltip";
import { Windowed } from "../../ui/Windowed";
import { AddressMenu } from "./AddressMenu";
import { SizeToggle } from "./SizeToggle";
import { usePhones } from "./store";
import { usePhone } from "./context";
import {
  activityOf,
  displayAddress,
  inviteView,
  listTime,
  pairing,
  presence,
  sessionOf,
  waitingOn,
  type Activity,
  type Presence,
} from "./model";
import { count, type PhoneKey } from "./text";

export function Avatar({ state, size }: { state: Presence; size: 30 | 26 }) {
  return (
    <span className="phone-avatar" data-size={size} data-state={state} aria-hidden>
      <Smartphone size={size === 30 ? 15 : 13} />
      {state !== "offline" && <i />}
    </span>
  );
}

/**
 * The avatars' phone (Lucide's Smartphone outline) with a plus centered on its screen: same
 * grid, stroke and silhouette, so "another phone" reads as one more of the List's phones.
 * No home dot: under the plus, at 13–16 px, the two read as a cross.
 */
export function PhonePlus({ size }: { size: number }) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth={2}
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden
    >
      <rect x="5" y="2" width="14" height="20" rx="2" />
      <path d="M12 8.5v7M8.5 12h7" />
    </svg>
  );
}

const ACTIVITY: Record<Activity, PhoneKey> = {
  online: "online",
  away: "away",
  offline: "offline",
  sending: "sendingNow",
  receiving: "receivingNow",
};

function Row({ c, open }: { c: ConversationSummary; open: (id: string) => void }) {
  const { t, lang, now, status } = usePhone();
  // Presence and cards come from this conversation's own session, never another phone's.
  const session = sessionOf(status, c.device_id);
  const state = presence(!!session, session?.away);
  const activity = activityOf(status, c.device_id);
  const time = listTime(c.last_at, lang, now, t("yesterday"));
  const waiting = waitingOn(session);
  // The count fades out still showing its last number, never an empty pill.
  const last = useRef(c.unread);
  if (c.unread) last.current = c.unread;
  const badge = c.unread || last.current;
  const label = [c.name, t(ACTIVITY[activity]), c.unread ? count(t, "unreadOne", "unreadMany", c.unread) : "", c.preview, time]
    .filter(Boolean)
    .join(", ");
  return (
    <button
      type="button"
      className="phone-convo"
      data-row
      data-row-id={c.device_id}
      aria-label={label}
      onClick={() => open(c.device_id)}
    >
      <Avatar state={state} size={30} />
      {/* Both lines are always laid out, so the row never reflows. Without a preview the name is
          moved down to the center and the empty preview is transparent; the first message
          glides the name up and fades the preview in (phone.css), with no layout change. */}
      <span className="phone-convo-main" data-alone={!c.preview || undefined}>
        <span className="phone-convo-name">
          <strong>{c.name}</strong>
          {activity !== "offline" && <span data-state={activity}>{t(ACTIVITY[activity])}</span>}
        </span>
        <span className="phone-convo-preview" data-attention={(waiting && !!c.preview) || undefined} aria-hidden>
          {c.preview}
        </span>
      </span>
      {/* Fixed width, and the count's place always kept: the time glides like the name. */}
      <span className="phone-convo-side" data-alone={!c.unread || undefined}>
        <time data-unread={c.unread > 0 || undefined}>{time}</time>
        <b aria-hidden>{badge > 99 ? "99+" : badge || ""}</b>
      </span>
    </button>
  );
}

function Invite({ url, refresh }: { url: string; refresh: () => void }) {
  const { t, status } = usePhone();
  const [copied, setCopied] = useState(false);
  useEffect(() => {
    if (!copied) return;
    const timer = window.setTimeout(() => setCopied(false), 1600);
    return () => window.clearTimeout(timer);
  }, [copied]);
  const invite = inviteView(status.invite);
  if (invite.state === "locked")
    return (
      <div className="phone-invite" data-locked>
        <p className="phone-invite-locked" role="alert">
          <AlertCircle size={16} aria-hidden />
          <span>{t("locked")}</span>
        </p>
        <Button size="sm" onClick={refresh}>
          <RefreshCw size={13} aria-hidden />
          {t("refresh")}
        </Button>
      </div>
    );
  const matrix = invite.matrix;
  // Above 33 modules the QR passes 164 px and the card stacks.
  const stacked = !!matrix && matrix.length > 33;
  return (
    <div className="phone-invite" data-stacked={stacked || undefined}>
      <div className="phone-invite-grid">
        {matrix ? (
          <svg
            role="img"
            aria-label={t("qr")}
            className="phone-qr"
            width={(matrix.length + 8) * 4}
            height={(matrix.length + 8) * 4}
            viewBox={"-4 -4 " + (matrix.length + 8) + " " + (matrix.length + 8)}
            shapeRendering="crispEdges"
          >
            <path
              fill="#000"
              d={matrix
                .map((line, y) => Array.from(line, (c, x) => (c === "1" ? "M" + x + " " + y + "h1v1h-1z" : "")).join(""))
                .join("")}
            />
          </svg>
        ) : (
          // Holds the QR's place while the invite loads, so nothing jumps.
          <div className="phone-qr phone-qr-wait" aria-hidden />
        )}
        <div className="phone-invite-text">
          <p className="phone-invite-scan">{t("scan")}</p>
          <p className="phone-meta">{t("manual")}</p>
          <div className="phone-invite-line">
            {/* Host and port only, never cut; copying uses the full url. */}
            <span className="phone-url selectable">{displayAddress(url)}</span>
            <button
              type="button"
              className="phone-icon"
              aria-label={t("copyAddress")}
              onClick={async () => {
                try {
                  await navigator.clipboard.writeText(url);
                  setCopied(true);
                } catch {
                  // The address stays selectable.
                }
              }}
            >
              {copied ? <Check size={14} aria-hidden /> : <Copy size={14} aria-hidden />}
            </button>
          </div>
          <p className="phone-meta">{t("pin")}</p>
          <div className="phone-invite-line">
            <b className="phone-pin selectable" data-empty={!invite.pin || undefined}>
              {invite.pin || "000 000"}
            </b>
            <button type="button" className="phone-icon" aria-label={t("refresh")} onClick={refresh}>
              <RefreshCw size={13} aria-hidden />
            </button>
          </div>
        </div>
      </div>
      <p className="phone-meta">{t("inviteNote")}</p>
      <Disclosure
        summary={
          <>
            <CircleHelp size={13} aria-hidden />
            {t("help")}
          </>
        }
      >
        <p className="phone-small">{t("hint")}</p>
      </Disclosure>
    </div>
  );
}

export type Connection = {
  addresses: string[];
  ip: string;
  setIp: (ip: string) => void;
  busy: boolean;
  error: string;
  start: () => void;
  stop: () => void;
  refresh: () => void;
  /** Opens Pairing: the invite for one more phone. */
  pair: () => void;
};

/**
 * "Connect another phone", in the List header while at least one phone is connected. At the
 * limit it stays in place, switched off, and says why: `aria-disabled` keeps it focusable so
 * the reason reaches the keyboard and the screen reader too.
 */
function PairButton({ full, pair }: { full: boolean; pair: () => void }) {
  const { t, status } = usePhone();
  const reason = t("phoneLimit", { n: status.limit ?? status.phones?.length ?? 0 });
  return (
    <Tooltip content={full ? reason : t("connectAnother")}>
      <button
        type="button"
        className="phone-icon phone-icon-28"
        data-pair
        aria-label={full ? t("connectAnother") + " · " + reason : t("connectAnother")}
        aria-disabled={full || undefined}
        onClick={() => {
          if (!full) pair();
        }}
      >
        <PhonePlus size={16} />
      </button>
    </Tooltip>
  );
}

/**
 * Pairing view: the same invite as the List's (QR, address, access code), for one more phone
 * while the others stay connected. Back and Esc return to the List; the panel returns by
 * itself once the phone connects or there is no room left.
 */
export function Pairing({
  back,
  close,
  refresh,
  setEscape,
}: {
  back: () => void;
  close: () => void;
  refresh: () => void;
  setEscape: (fn: (() => boolean) | null) => void;
}) {
  const { t, status } = usePhone();
  const backButton = useRef<HTMLButtonElement>(null);
  const leave = useRef(back);
  leave.current = back;
  useEffect(() => {
    backButton.current?.focus({ preventScroll: true });
    setEscape(() => {
      leave.current();
      return true;
    });
    return () => setEscape(null);
  }, [setEscape]);
  const n = status.phones?.length ?? 0;
  return (
    <>
      <header className="phone-head phone-head-conversation">
        <button ref={backButton} type="button" className="phone-icon phone-icon-28" aria-label={t("back")} onClick={back}>
          <ChevronLeft size={18} aria-hidden />
        </button>
        <span className="phone-avatar" data-size={26} aria-hidden>
          <PhonePlus size={14} />
        </span>
        <div className="phone-head-name">
          <strong>{t("connectAnother")}</strong>
          {status.limit ? <span>{t("connectedOf", { n, limit: status.limit })}</span> : null}
        </div>
        <SizeToggle />
        <button type="button" className="phone-icon phone-icon-28" aria-label={t("close")} onClick={close}>
          <X size={16} aria-hidden />
        </button>
      </header>
      <div className="phone-body">
        <Invite url={status.url ?? ""} refresh={refresh} />
      </div>
    </>
  );
}

export function List({
  conversations,
  failed,
  reload,
  open,
  close,
  connection,
  autoFocus,
}: {
  conversations: ConversationSummary[] | undefined;
  failed: boolean;
  reload: () => void;
  open: (id: string) => void;
  close: () => void;
  connection: Connection;
  /** Focus the first row (or "Open connection") on arrival. */
  autoFocus: boolean;
}) {
  const { t, status } = usePhone();
  const history = usePhones((s) => s.history);
  const body = useRef<HTMLDivElement>(null);
  const room = pairing(status);
  // No phone yet: the invite sits in the List, as with a single phone.
  const pending = room === "first";
  const closed = room === "closed";
  const many = (status.phones?.length ?? 0) > 1;
  const empty = closed && !failed && conversations !== undefined && conversations.length === 0;
  const ip = status.url?.replace(/^https?:\/\//, "").split(":")[0];
  const focused = useRef(false);
  useEffect(() => {
    if (!autoFocus || focused.current || conversations === undefined) return;
    focused.current = true;
    body.current?.querySelector<HTMLElement>("[data-row], [data-start]")?.focus({ preventScroll: true });
  }, [autoFocus, conversations]);
  const keys = (event: React.KeyboardEvent) => {
    const rows = Array.from(body.current?.querySelectorAll<HTMLElement>("[data-row]") ?? []);
    const i = rows.indexOf(document.activeElement as HTMLElement);
    if (i < 0) return;
    const next = ({ ArrowDown: i + 1, ArrowUp: i - 1, Home: 0, End: rows.length - 1 } as Record<string, number>)[event.key];
    if (next === undefined) return;
    event.preventDefault();
    rows[Math.max(0, Math.min(rows.length - 1, next))]?.focus();
  };
  const addressMenu = (compact: boolean) =>
    connection.addresses.length > 1 && (
      <AddressMenu
        compact={compact}
        addresses={connection.addresses}
        value={connection.ip}
        onChange={connection.setIp}
        disabled={connection.busy}
        label={t("changeNetwork")}
      />
    );
  return (
    <>
      <header className="phone-head">
        <h2>{t("title")}</h2>
        <span className="phone-head-tools">
          {(room === "open" || room === "full") && <PairButton full={room === "full"} pair={connection.pair} />}
          <SizeToggle />
          <button type="button" className="phone-icon phone-icon-28" aria-label={t("close")} onClick={close}>
            <X size={16} aria-hidden />
          </button>
        </span>
      </header>
      {!empty && (
        <div className="phone-strip">
          {closed ? (
            <>
              <span className="phone-strip-text">{t("connClosed")}</span>
              <span className="phone-strip-end">
                {addressMenu(true)}
                <Button size="sm" variant="primary" disabled={connection.busy} onClick={connection.start}>
                  <Smartphone size={13} aria-hidden />
                  {t("start")}
                </Button>
              </span>
            </>
          ) : (
            <>
              <span className="phone-strip-text">
                {pending ? t("connWaiting") : t("connOpen")}
                {!pending && ip && <span className="phone-strip-ip"> · {ip}</span>}
              </span>
              {/* It drops every phone: with two or more, the tip says so. */}
              <Tooltip content={many ? t("stopHint") : undefined}>
                <button type="button" className="phone-text-action" disabled={connection.busy} onClick={connection.stop}>
                  {t("stopShort")}
                </button>
              </Tooltip>
            </>
          )}
        </div>
      )}
      {connection.error && !empty && (
        <p className="phone-strip-error" role="alert">
          <AlertCircle size={13} aria-hidden />
          <span>{connection.error}</span>
          {closed && (
            <button type="button" className="phone-text-action" onClick={connection.start}>
              {t("retry")}
            </button>
          )}
        </p>
      )}
      {history === "read_only" && (
        <p className="phone-note">
          <Info size={13} aria-hidden />
          <span>{t("historyReadOnly")}</span>
        </p>
      )}
      <div className="phone-body" ref={body} onKeyDown={keys}>
        {empty ? (
          <div className="phone-empty">
            <h3>{t("emptyTitle")}</h3>
            <p className="phone-small">{t("emptyBody")}</p>
            <p className="phone-meta">{t("trust")}</p>
            <div className="phone-empty-actions">
              {addressMenu(false)}
              <Button variant="primary" data-start disabled={connection.busy} onClick={connection.start}>
                <Smartphone size={14} aria-hidden />
                {t("start")}
              </Button>
            </div>
            {connection.error && (
              <p className="phone-card-error" role="alert">
                <AlertCircle size={13} aria-hidden />
                <span>{connection.error}</span>
              </p>
            )}
          </div>
        ) : (
          <>
            {pending && <Invite url={status.url!} refresh={connection.refresh} />}
            {failed ? (
              <div className="phone-failure" role="alert">
                <AlertCircle size={18} aria-hidden />
                <p>{t("listFailed")}</p>
                <Button size="sm" onClick={reload}>
                  {t("retry")}
                </Button>
              </div>
            ) : (
              conversations && (
                <>
                  <Windowed items={conversations} rowKey={(c) => c.device_id} estimate={48}>
                    {(c) => <Row key={c.device_id} c={c} open={open} />}
                  </Windowed>
                  {pending && conversations.length === 0 && <p className="phone-meta phone-center">{t("listHint")}</p>}
                </>
              )
            )}
          </>
        )}
      </div>
    </>
  );
}
