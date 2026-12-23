import { lazy, Suspense, useEffect, useLayoutEffect, useRef, useState, type ComponentProps, type KeyboardEvent, type ReactElement, type ReactNode } from "react";
import { AlertCircle, Check, ChevronDown, Download, Monitor, Smartphone } from "lucide-react";
import { open } from "@tauri-apps/plugin-dialog";
import { api, Delivery, MobileStatus, PhoneSession, safeListen } from "../lib/ipc";
import {
  chipLabel,
  chipSummary,
  connectedPhones,
  knownSession,
  phoneBySession,
  rememberPhone,
  stillLost,
  useMobile,
  type SessionInfo,
} from "../stores/mobileStore";
import { mobileText } from "../i18n/mobile";
import { useLang, useT } from "../i18n";
import { Button, Popover, StableLabel, Toggle } from "../ui/Primitives";
import { Tooltip } from "../ui/Tooltip";
import type { PhonePanelDetail } from "./phonePanel";
import { usePhones, watchPhones } from "./phone/store";
import "./mobile-chip.css";

// Conversations, cards and list load when the chip opens (preloaded on hover or focus).
const loadPanel = () => import("./phone/PhonePanel").then((m) => ({ default: m.PhonePanel }));
const PanelLayer = lazy(loadPanel);
function PhonePanel(props: ComponentProps<typeof PanelLayer>) {
  return (
    <Suspense fallback={null}>
      <PanelLayer {...props} />
    </Suspense>
  );
}

// Drawn on lucide's 24 grid with its stroke, so they sit with the other icons.
function Glyph({ size = 14, children }: { size?: number; children: ReactNode }) {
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
      focusable="false"
    >
      {children}
    </svg>
  );
}
/** Two phones, one behind the other: two or more connected. The one behind peeks out on the
 *  left, so the chip's mark (top right) never covers it. */
export function PhonesIcon({ size }: { size?: number }) {
  return (
    <Glyph size={size}>
      <path d="M15 4a2 2 0 0 0-2-2H5a2 2 0 0 0-2 2v12a2 2 0 0 0 2 2h2" />
      <rect x="9" y="6" width="12" height="16" rx="2" />
      <path d="M15 18h.01" />
    </Glyph>
  );
}
/** A phone struck through: it disconnected. */
export function PhoneOffIcon({ size }: { size?: number }) {
  return (
    <Glyph size={size}>
      <path d="M7 2h10a2 2 0 0 1 2 2v10" />
      <path d="M5 10v10a2 2 0 0 0 2 2h10" />
      <path d="M12 18h.01" />
      <path d="m2 2 20 20" />
    </Glyph>
  );
}

/**
 * Footer chip of the Phones panel. It keeps the live status of the phone
 * server in `useMobile` and opens the panel, also on the `phone-panel` event.
 */
export function MobileChip() {
  const t = useT().phones;
  const status = useMobile();
  const unread = usePhones((s) => s.list?.reduce((n, c) => n + c.unread, 0) ?? 0);
  const [opened, setOpened] = useState(false);
  const [request, setRequest] = useState<PhonePanelDetail>();
  useEffect(() => {
    const show = (event: Event) => {
      setRequest({ ...((event as CustomEvent<PhonePanelDetail>).detail ?? {}) });
      setOpened(true);
    };
    window.addEventListener("phone-panel", show);
    return () => window.removeEventListener("phone-panel", show);
  }, []);
  useEffect(() => {
    if (!opened) setRequest(undefined);
  }, [opened]);
  useEffect(() => watchPhones(), []);
  useEffect(() => {
    let alive = true;
    let fetching = false;
    const set = (s: MobileStatus) => {
      if (alive) useMobile.setState(s, true);
    };
    const refresh = () => {
      if (fetching) return;
      fetching = true;
      void api
        .mobile("status")
        .then(set)
        .catch(() => {})
        .finally(() => {
          fetching = false;
        });
    };
    const off = safeListen<MobileStatus>("mobile:status", (s) => {
      // The invite comes while there is room for one more phone. A status event without it
      // must not blank the QR and the code: keep the current invite for the same address and
      // fetch the full status, which always carries it.
      if (s.url && !s.invite && connectedPhones(s).length < (s.limit ?? 1)) {
        const previous = useMobile.getState();
        set({ ...s, invite: previous.url === s.url ? previous.invite : undefined });
        refresh();
        return;
      }
      set(s);
    });
    void off.then(refresh);
    return () => {
      alive = false;
      void off.then((f) => f());
    };
  }, []);
  const summary = chipSummary(status);
  const label = chipLabel(summary, t);
  return (
    <Popover.Root open={opened} onOpenChange={setOpened}>
      <Tooltip content={label}>
        <Popover.Trigger asChild>
          <button
            type="button"
            className="status-chip status-chip-icon"
            onPointerEnter={() => void loadPanel()}
            onFocus={() => void loadPanel()}
            data-accent={summary.state === "online" || summary.state === "sending" ? true : undefined}
            aria-label={label}
          >
            {/* Activity shows through the mark; the icon stays the phone, two of them from two up. */}
            {summary.locked ? (
              <AlertCircle size={13} aria-hidden />
            ) : summary.phones.length > 1 ? (
              <PhonesIcon size={14} />
            ) : (
              <Smartphone size={14} aria-hidden />
            )}
            {(unread > 0 || summary.requests > 0 || summary.state === "sending") && <span className="status-chip-mark" />}
          </button>
        </Popover.Trigger>
      </Tooltip>
      <Popover.Portal>{opened && <PhonePanel close={() => setOpened(false)} request={request} />}</Popover.Portal>
    </Popover.Root>
  );
}

/**
 * Keyboard of a list of phones with roving focus: arrows (wrapping), Home and End move, a letter
 * jumps to the next name that starts with it. `rows` are in the order of `phones`.
 */
export function moveInList(event: KeyboardEvent, rows: HTMLElement[], phones: PhoneSession[]) {
  const at = rows.indexOf(document.activeElement as HTMLElement);
  const focus = (index: number) => rows[(index + rows.length) % rows.length]?.focus();
  const moves: Record<string, number> = { ArrowDown: at + 1, ArrowUp: at - 1, Home: 0, End: rows.length - 1 };
  if (Object.hasOwn(moves, event.key)) {
    event.preventDefault();
    focus(moves[event.key]);
  } else if (event.key.length === 1 && event.key !== " " && !event.ctrlKey && !event.metaKey && !event.altKey) {
    const letter = event.key.toLocaleLowerCase();
    for (let step = 1; step <= phones.length; step++) {
      const next = (at + step) % phones.length;
      if (phones[next].name.toLocaleLowerCase().startsWith(letter)) {
        focus(next);
        break;
      }
    }
  }
}

/**
 * The connected phones by name, under the trigger it wraps. "select" is a listbox that marks the
 * chosen phone (a destination); "action" is a menu whose items act at once (send now). Arrows,
 * Home and End move, a letter jumps to the next name with it, Enter picks, Esc and Tab close.
 */
export function PhoneMenu({
  kind,
  phones,
  value,
  label,
  away,
  pick,
  tip,
  align = "start",
  children,
}: {
  kind: "select" | "action";
  phones: PhoneSession[];
  value?: string;
  /** Accessible name of the list. */
  label: string;
  /** Tag of a phone that is away. */
  away: string;
  pick: (device: string) => void;
  /** Tooltip of the trigger, for an icon-only one. */
  tip?: string;
  align?: "start" | "end";
  children: ReactElement;
}) {
  const [open, setOpen] = useState(false);
  const from = useRef<"first" | "last">("first");
  const list = useRef<HTMLDivElement>(null);
  const row = kind === "select" ? "option" : "menuitem";
  const rows = () => Array.from(list.current?.querySelectorAll<HTMLButtonElement>(`[role="${row}"]`) ?? []);
  const focus = (index: number) => {
    const all = rows();
    all[(index + all.length) % all.length]?.focus();
  };
  const current = Math.max(
    0,
    phones.findIndex((p) => p.device === value),
  );
  const openWith = (event: KeyboardEvent) => {
    if (event.key !== "ArrowDown" && event.key !== "ArrowUp") return;
    event.preventDefault();
    from.current = event.key === "ArrowUp" ? "last" : "first";
    setOpen(true);
  };
  const move = (event: KeyboardEvent) => {
    if (event.key === "Tab") {
      // The list lives in a portal: Tab would leave the window. It closes, back on the trigger.
      event.preventDefault();
      setOpen(false);
    } else moveInList(event, rows(), phones);
  };
  const trigger = (
    <Popover.Trigger asChild onKeyDown={openWith} aria-haspopup={kind === "select" ? "listbox" : "menu"}>
      {children}
    </Popover.Trigger>
  );
  return (
    <Popover.Root open={open} onOpenChange={setOpen}>
      {tip ? <Tooltip content={tip}>{trigger}</Tooltip> : trigger}
      <Popover.Portal>
        <Popover.Content
          ref={list}
          role={kind === "select" ? "listbox" : "menu"}
          aria-label={label}
          className="op-panel phone-pick-menu"
          side="bottom"
          align={align}
          sideOffset={5}
          collisionPadding={10}
          onKeyDown={move}
          onOpenAutoFocus={(event) => {
            event.preventDefault();
            focus(from.current === "last" ? -1 : current);
            from.current = "first";
          }}
        >
          {phones.map((phone, i) => {
            const selected = kind === "select" && phone.device === value;
            return (
              <button
                key={phone.device}
                type="button"
                role={row}
                className="lang-pop-row phone-pick-row"
                aria-selected={kind === "select" ? selected : undefined}
                data-selected={selected}
                tabIndex={i === current ? 0 : -1}
                onClick={() => {
                  setOpen(false);
                  pick(phone.device);
                }}
              >
                <Smartphone size={14} aria-hidden />
                <span className="phone-pick-name">{phone.name}</span>
                {phone.away && <span className="lang-tag">{away}</span>}
                {kind === "select" && <Check className="lang-pop-check" size={15} aria-hidden />}
              </button>
            );
          })}
        </Popover.Content>
      </Popover.Portal>
    </Popover.Root>
  );
}

/**
 * "Download to: Computer | Phone". With two or more phones the phone button opens the list and
 * names the chosen one. A chosen phone that disconnects sends the destination back to the computer.
 */
export function Destination({ value, set }: { value?: Delivery; set: (d?: Delivery) => void }) {
  const t = mobileText(useLang());
  const p = useT().phones;
  const phones = useMobile(connectedPhones);
  const chosen = useMobile((s) => phoneBySession(s, value?.device));
  // The notice that the destination went back to the computer names the phone (kept by the store
  // after its session ends) and goes away once that phone is connected again.
  const [gone, setGone] = useState<SessionInfo>();
  const lost = useMobile((s) => stillLost(s, gone));
  useLayoutEffect(() => {
    if (!value || chosen) return;
    setGone(knownSession(value.device) ?? { name: t("phone"), phone: null });
    set(undefined);
  }, [value, chosen, set, t]);
  useEffect(() => {
    if (gone && !lost) setGone(undefined);
  }, [gone, lost]);
  const only = phones.length === 1 ? phones[0] : undefined;
  if (!phones.length && !value && !lost) return null;
  const choose = (device: string) => {
    rememberPhone(device);
    setGone(undefined);
    if (value?.device !== device) set({ device, temporary: value?.temporary ?? false });
  };
  const away = only ? only.away : !!chosen?.away;
  // A change of destination only swaps colors; the type never changes metrics.
  return (
    <div className="phone-destination" role="group" aria-label={t("destination")}>
      <span>{t("destination")}</span>
      <Button
        type="button"
        size="sm"
        aria-pressed={!value}
        variant={value ? "secondary" : "primary"}
        onClick={() => {
          setGone(undefined);
          set();
        }}
      >
        <Monitor size={13} aria-hidden />
        {t("local")}
      </Button>
      {phones.length > 1 ? (
        <PhoneMenu kind="select" phones={phones} value={value?.device} label={p.pick} away={p.away} pick={choose}>
          <Button
            type="button"
            size="sm"
            className="phone-pick-trigger"
            aria-pressed={!!value}
            aria-label={chosen ? p.pickAria(chosen.name) : p.pick}
            variant={value ? "primary" : "secondary"}
          >
            <Smartphone size={13} aria-hidden />
            {/* As wide as the longest name: picking one never moves what follows. */}
            <StableLabel options={[t("phone"), ...phones.map((x) => x.name)]} value={chosen?.name ?? t("phone")} />
            <ChevronDown className="phone-pick-chevron" size={13} aria-hidden />
          </Button>
        </PhoneMenu>
      ) : (
        <Button
          type="button"
          size="sm"
          aria-pressed={!!value}
          disabled={!only}
          variant={value ? "primary" : "secondary"}
          onClick={() => only && choose(only.device)}
        >
          <Smartphone size={13} aria-hidden />
          {t("phone")}
        </Button>
      )}
      {value && <Toggle label={t("keep")} checked={!value.temporary} onChange={(v) => set({ ...value, temporary: !v })} />}
      {away && <small>{t("awayHint")}</small>}
      {value?.temporary && <small>{t("temp")}</small>}
      {lost && !value && <span role="alert">{p.fellBack(lost.name)}</span>}
    </div>
  );
}

export function ShareButton({
  id,
  library = false,
  save = false,
  compact = false,
}: {
  id: string;
  library?: boolean;
  save?: boolean;
  compact?: boolean;
}) {
  const t = mobileText(useLang());
  const p = useT().phones;
  const phones = useMobile(connectedPhones);
  const [done, setDone] = useState(false);
  const [issue, showIssue] = useState("");
  if (!save && !phones.length) return null;
  const label = issue || (save ? t("savePC") : done ? t("sent") : t("send"));
  const many = !save && phones.length > 1;
  const send = async (device?: string) => {
    try {
      const folder = save ? await open({ directory: true }) : null;
      if (save && !folder) return;
      await api.mobile(save ? "save" : library ? "library" : "share", { device, id, folder });
      setDone(true);
      setTimeout(() => setDone(false), 1800);
    } catch (e) {
      showIssue(t(e === "offline" ? "offline" : e === "exists" ? "exists" : "missing"));
      setTimeout(() => showIssue(""), 4000);
    }
  };
  const button = (
    <Button
      size="sm"
      variant="secondary"
      // Icon only: a 28 × 28 square, like the other small icon buttons.
      style={compact ? { width: 28, padding: 0 } : undefined}
      aria-label={label}
      onClick={many ? undefined : () => void send(phones[0]?.device)}
    >
      {issue ? (
        <AlertCircle size={13} aria-hidden />
      ) : done ? (
        <Check size={13} aria-hidden />
      ) : save ? (
        <Download size={13} aria-hidden />
      ) : (
        <Smartphone size={13} aria-hidden />
      )}
      {!compact &&
        (issue ? (
          <span role="alert">{issue}</span>
        ) : (
          <StableLabel options={save ? [t("savePC")] : [t("send"), t("sent")]} value={label} />
        ))}
      {many && !compact && <ChevronDown size={12} aria-hidden />}
    </Button>
  );
  const tip = compact || issue ? label : undefined;
  if (many)
    return (
      <PhoneMenu
        kind="action"
        phones={phones}
        label={t("send")}
        away={p.away}
        pick={(d) => {
          rememberPhone(d);
          void send(d);
        }}
        tip={tip}
        align="end"
      >
        {button}
      </PhoneMenu>
    );
  return <Tooltip content={tip}>{button}</Tooltip>;
}
