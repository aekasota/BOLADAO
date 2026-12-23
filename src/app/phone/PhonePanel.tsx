// The Phones panel: a popover anchored to the footer chip with three views at a fixed
// size: List, Conversation and Pairing (another phone while others stay connected).
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { api, isTauriRuntime, type ConversationSummary } from "../../lib/ipc";
import { PLATFORM } from "../../lib/platform";
import { useMobile } from "../../stores/mobileStore";
import { useLang } from "../../i18n";
import { Button, Popover } from "../../ui/Primitives";
import type { PhonePanelDetail } from "../phonePanel";
import { PhoneContext } from "./context";
import { Conversation } from "./Conversation";
import { List, Pairing, type Connection } from "./List";
import { allInFlight, landing, newcomer, pairing, sessionOf } from "./model";
import { reloadPhones, usePhones } from "./store";
import { count, phoneText } from "./text";
import { resetDrafts } from "./cards";
import "./phone.css";

type View = { id?: string; ref?: string; pair?: boolean; enter: "left" | "right" | "none" };
const SIZE_KEY = "boladao.phone-panel";
/** Focus target in the List after Pairing closes: its header action. */
const PAIR = "\u0000pair";

export function PhonePanel({ close, request }: { close: () => void; request?: PhonePanelDetail }) {
  const lang = useLang();
  const t = useMemo(() => phoneText(lang), [lang]);
  const status = useMobile();
  const { list, failed, ticks } = usePhones();
  const [now, setNow] = useState(Date.now);
  const [view, setView] = useState<View>(() =>
    request?.deviceId ? { id: request.deviceId, ref: request.ref, enter: "none" } : { ...landing(status), enter: "none" },
  );
  const [addresses, setAddresses] = useState<string[]>([]);
  const [ip, setIp] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [interrupt, setInterrupt] = useState<() => void>();
  const escape = useRef<(() => boolean) | null>(null);
  const setEscape = useCallback((fn: (() => boolean) | null) => {
    escape.current = fn;
  }, []);
  const lastRow = useRef<string | undefined>(undefined);
  // Compact by default, like the other footer menus; the large size is a choice that stays.
  const [large, setLarge] = useState(() => {
    try {
      return localStorage.getItem(SIZE_KEY) === "large";
    } catch {
      return false;
    }
  });
  const toggleSize = useCallback(() => {
    setLarge((now) => {
      try {
        localStorage.setItem(SIZE_KEY, now ? "small" : "large");
      } catch {
        // Without storage the choice lasts until the panel closes.
      }
      return !now;
    });
  }, []);

  useEffect(() => {
    const timer = window.setInterval(() => setNow(Date.now()), 60000);
    return () => window.clearInterval(timer);
  }, []);
  useEffect(() => {
    void reloadPhones();
    let alive = true;
    void api.interfaces().then((found) => {
      if (alive) setAddresses(found);
    });
    return () => {
      alive = false;
    };
  }, []);
  // A new connection or a disconnect changes which conversations are online.
  const phones = status.phones ?? [];
  const sessions = phones.map((p) => p.device + ":" + (p.phone ?? "")).join(",");
  useEffect(() => {
    void reloadPhones();
  }, [sessions]);
  useEffect(() => {
    if (!phones.length) resetDrafts();
  }, [phones.length]);
  // Pairing closes itself once its work is done: a new phone connected (back to the List,
  // on that phone's row), or there is no room for one any more (limit reached, every phone
  // gone so the List shows the invite again, connection closed).
  const room = pairing(status);
  // The sessions connected when Pairing opened: any other id is the phone that just paired.
  const pairedFrom = useRef<string[]>([]);
  useEffect(() => {
    if (!view.pair) return;
    const joined = newcomer(pairedFrom.current, phones);
    if (!joined && room === "open") return;
    lastRow.current = joined?.phone ?? PAIR;
    setView({ enter: "left" });
  }, [view.pair, phones, room]);
  // A later `phone-panel` request while open moves to its conversation (the first one set the view).
  const firstRequest = useRef(request);
  useEffect(() => {
    if (request === firstRequest.current) return;
    if (request?.deviceId) setView({ id: request.deviceId, ref: request.ref, enter: "right" });
  }, [request]);

  const selectedIp = addresses.includes(ip) ? ip : addresses[0] ?? "";
  const run = async (action: string) => {
    if (!isTauriRuntime()) {
      setError(t("desktopOnly"));
      return;
    }
    setBusy(true);
    setError("");
    try {
      useMobile.setState(await api.mobile(action, { ip: selectedIp || null }), true);
    } catch {
      setError(t("networkDown"));
    } finally {
      setBusy(false);
    }
  };
  // Closing the connection drops every phone: it interrupts the transfers of all of them.
  const transfers = allInFlight(status);
  const connection: Connection = {
    addresses,
    ip: selectedIp,
    setIp,
    busy,
    error,
    start: () => void run("start"),
    stop: () => (transfers ? setInterrupt(() => () => void run("stop")) : void run("stop")),
    refresh: () => void run("refresh"),
    pair: () => {
      pairedFrom.current = phones.map((p) => p.device);
      setView({ pair: true, enter: "right" });
    },
  };
  const open = (id: string) => {
    lastRow.current = id;
    setView({ id, enter: "right" });
  };
  const back = () => {
    lastRow.current = view.pair ? PAIR : view.id;
    setView({ enter: "left" });
  };
  // The open conversation's own session: its cards, transfers and actions use it.
  const phone = sessionOf(status, view.id);
  const conversation: ConversationSummary | undefined = view.id
    ? (list?.find((c) => c.device_id === view.id) ??
      // Connected a moment ago: the List has not reloaded yet.
      (phone ? { device_id: view.id, name: phone.name, last_at: now, preview: "", unread: 0, online: true } : undefined))
    : undefined;
  // Back in the List, the focus returns to where it came from: the row of the conversation
  // that was open, the new phone's row, or "Connect another phone".
  useEffect(() => {
    if (view.id || view.pair || !lastRow.current) return;
    const panel = document.querySelector<HTMLElement>(".phone-panel");
    const target =
      lastRow.current === PAIR ? null : panel?.querySelector<HTMLElement>(`[data-row-id="${CSS.escape(lastRow.current)}"]`);
    (target ?? panel?.querySelector<HTMLElement>("[data-pair]") ?? panel?.querySelector<HTMLElement>("[data-row]"))?.focus({
      preventScroll: true,
    });
  }, [view]);

  return (
    <Popover.Content
      side="top"
      align="end"
      sideOffset={13}
      collisionPadding={10}
      className="op-panel phone-panel"
      data-platform={PLATFORM}
      data-size={large ? "large" : "small"}
      aria-label={t("title")}
      data-natal-off=""
      onOpenAutoFocus={(e) => e.preventDefault()}
      onEscapeKeyDown={(e) => {
        // Esc closes the innermost layer first: sheet, name edit, then the panel.
        if (interrupt) {
          e.preventDefault();
          setInterrupt(undefined);
        } else if (escape.current?.()) e.preventDefault();
      }}
    >
      <PhoneContext.Provider value={{ t, lang, status, phone, now, close, large, toggleSize }}>
        <div className="phone-view" data-enter={view.enter} key={view.id ?? (view.pair ? "pair" : "list")}>
          {!isTauriRuntime() ? (
            <p className="phone-meta phone-center">{t("desktopOnly")}</p>
          ) : view.id && conversation ? (
            <Conversation
              summary={conversation}
              tick={ticks[view.id] ?? 0}
              target={view.ref}
              back={back}
              close={close}
              connect={() => {
                // With other phones connected the invite lives in Pairing; without, in the List.
                if (room === "open") connection.pair();
                else {
                  setView({ enter: "left" });
                  if (room === "closed") void run("start");
                }
              }}
              setEscape={setEscape}
              reloadList={() => void reloadPhones()}
            />
          ) : view.pair && status.url ? (
            <Pairing back={back} close={close} refresh={connection.refresh} setEscape={setEscape} />
          ) : (
            <List
              conversations={list}
              failed={failed}
              reload={() => void reloadPhones()}
              open={open}
              close={close}
              connection={connection}
              autoFocus={view.enter === "none"}
            />
          )}
        </div>
        {interrupt && (
          <div className="phone-sheet phone-sheet-floating">
            <strong>{count(t, "interruptOne", "interruptMany", transfers)}</strong>
            <p className="phone-small">{t("interruptBody")}</p>
            <div className="phone-sheet-actions">
              <Button size="sm" autoFocus onClick={() => setInterrupt(undefined)}>
                {t("goBack")}
              </Button>
              <Button size="sm"
                variant="warn"
                onClick={() => {
                  interrupt();
                  setInterrupt(undefined);
                }}
              >
                {t("interruptConfirm")}
              </Button>
            </div>
          </div>
        )}
      </PhoneContext.Provider>
    </Popover.Content>
  );
}
