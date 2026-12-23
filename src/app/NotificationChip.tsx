import { Windowed } from "../ui/Windowed";
import React, { useEffect, useRef, useState } from "react";
import * as Popover from "@radix-ui/react-popover";
import {
  Bell,
  CheckCheck,
  Check,
  Download,
  Scissors,
  AlertCircle,
  Smartphone,
  Inbox,
  ArrowDownToLine,
  Rss,
  HardDrive,
  RefreshCw,
  X,
  Trash2,
} from "lucide-react";
import { api, safeListen } from "../lib/ipc";
import { useQueueStore } from "../stores/queueStore";
import { connectedPhones, NEW_WATCH, phoneBySession, sessionNotices, useMobile } from "../stores/mobileStore";
import { useSettingsStore } from "../stores/settingsStore";
import { useAppStore } from "../stores/appStore";
import { useWords } from "../i18n/words";
import { formatDate, formatTime, useLang, useT } from "../i18n";
import { Tooltip } from "../ui/Primitives";
import { Kind, Notice, addNotice, importJobs, restore, maxAge } from "./notifications";
import { openPhonePanel } from "./phonePanel";
import { PhoneOffIcon } from "./MobileChip";
import "./notifications.css";

const storage = "boladao.notifications.1";
const icons = {
  download: Download,
  convert: Scissors,
  failure: AlertCircle,
  request: Inbox,
  received: ArrowDownToLine,
  connected: Smartphone,
  disconnected: PhoneOffIcon,
  newItems: Rss,
  space: HardDrive,
  update: RefreshCw,
};
function useHistory(update?: string) {
  const [list, set] = useState(() => restore(localStorage.getItem(storage)));
  const [clock, now] = useState(Date.now);
  const root = useSettingsStore((s) => s.settings.video_root);
  const seen = useRef(new Map<string, string>());
  const loaded = useRef(false);
  // `name`: the phone of a phone notice; `ref`: its conversation, which a click opens.
  const post = (kind: Kind, ref?: string, n = 1, name?: string) =>
    set((prev) => addNotice(prev, { kind, ref, n, at: Date.now(), read: false, ...(name ? { name } : {}) }));
  useEffect(() => {
    try {
      localStorage.setItem(storage, JSON.stringify(list));
    } catch {
      /* history stays in memory */
    }
  }, [list]);
  useEffect(() => {
    const timer = setInterval(() => {
      now(Date.now());
      set((value) =>
        value.some((x) => x.at < Date.now() - maxAge)
          ? value.filter((x) => x.at > Date.now() - maxAge)
          : value,
      );
    }, 60000);
    const sync = ({ jobs, initialized }: ReturnType<typeof useQueueStore.getState>) => {
      if (!initialized) return;
      const initial = !loaded.current;
      loaded.current = true;
      const fresh = !localStorage.getItem(storage + ".initialized");
      const { state, entries } = importJobs(jobs, seen.current, initial, fresh);
      seen.current = state;
      if (fresh) {
        try {
          localStorage.setItem(storage + ".initialized", "1");
        } catch {
          /* The next start imports the history again, still as read. */
        }
      }
      if (entries.length)
        set((prev) =>
          entries
            .sort((a, b) => a.at - b.at)
            .slice(-200)
            .reduce(addNotice, prev),
        );
    };
    sync(useQueueStore.getState());
    const unqueue = useQueueStore.subscribe((next, prev) => {
      if (next.jobs !== prev.jobs) sync(next);
    });
    // Each session that starts or ends, once and by its conversation's name (sessionNotices);
    // requests and received files say which phone. The first status seen only sets the baseline.
    let watch = NEW_WATCH;
    let recheck: ReturnType<typeof setTimeout> | undefined;
    const sessions = () => {
      clearTimeout(recheck);
      const seen = sessionNotices(watch, useMobile.getState(), Date.now());
      watch = seen.watch;
      for (const phone of seen.connected) post("connected", phone.phone ?? undefined, 1, phone.name);
      for (const phone of seen.disconnected) post("disconnected", phone.phone ?? undefined, 1, phone.name);
      if (seen.next !== undefined) recheck = setTimeout(sessions, seen.next + 20);
    };
    sessions();
    const unmobile = useMobile.subscribe((s, old) => {
      sessions();
      if (!old.url) return;
      for (const phone of connectedPhones(s)) {
        const was = phoneBySession(old, phone.device);
        const ref = phone.phone ?? undefined;
        for (const review of phone.reviews ?? [])
          if (!was?.reviews?.some((v) => v.id === review.id)) post("request", ref, review.count, phone.name);
        for (const b of phone.exchange?.batches ?? []) {
          const before = was?.exchange?.batches.find((x) => x.request.id === b.request.id);
          if (!before && !b.approved) post("request", ref, b.request.items.length, phone.name);
          if (
            b.approved &&
            b.files.length &&
            b.files.some((f) => f.done) &&
            b.files.every((f) => f.done || f.canceled) &&
            !before?.files.every((f) => f.done || f.canceled)
          )
            post("received", ref, b.files.filter((f) => f.done).length, phone.name);
        }
      }
    });
    let active = true;
    const arrivals = safeListen<{id:string; count:number}>("follow:arrivals", (payload) => {
      if (active && payload.count>0) post("newItems",payload.id,payload.count);
    });
    const open = () => window.dispatchEvent(new Event("notices-open"));
    const legacy = (e: Event) => {
      if ((e as CustomEvent).detail === "alerts") open();
    };
    window.addEventListener("tools-view", legacy);
    return () => {
      clearInterval(timer);
      clearTimeout(recheck);
      unqueue();
      unmobile();
      active = false;
      void arrivals.then(unlisten=>unlisten());
      window.removeEventListener("tools-view", legacy);
    };
  }, []);
  useEffect(() => {
    if (update && localStorage.getItem(storage + ".version") !== update) {
      localStorage.setItem(storage + ".version", update);
      post("update");
    }
  }, [update]);
  useEffect(() => {
    if (!root) return;
    let live = true;
    const check = () =>
      void api
        .getFreeDiskSpace(root)
        .then((bytes) => {
          if (!live) return;
          if (bytes !== null && bytes < 536870912) {
            if (Date.now() - Number(localStorage.getItem(storage + ".space") || 0) > 86400000) {
              localStorage.setItem(storage + ".space", String(Date.now()));
              post("space");
            }
          } else localStorage.removeItem(storage + ".space");
        })
        .catch(() => {});
    check();
    const poll = setInterval(check, 300000);
    return () => {
      live = false;
      clearInterval(poll);
    };
  }, [root]);
  return { list, set, clock };
}
export function NotificationChip({ update, following }: { update?: string; following: () => void }) {
  const w = useWords(),
    lang = useLang(),
    phones = useT().phones,
    { list, set, clock } = useHistory(update);
  const [open, show] = useState(false),
    [confirm, ask] = useState(false);
  const trigger = useRef<HTMLButtonElement>(null);
  const listRef = useRef<HTMLDivElement>(null);
  const unread = list.filter((v) => !v.read).length;
  const labels: Record<Kind, string> = {
    download: w("Download concluído", "Download complete", "Descarga completada"),
    convert: w("Conversão concluída", "Conversion complete", "Conversión completada"),
    failure: w("Falha no download", "Download failed", "Descarga fallida"),
    connected: phones.connectedAny,
    disconnected: phones.disconnectedAny,
    request: w("Pedido de envio", "Transfer request", "Solicitud de envío"),
    received: w("Arquivos recebidos", "Files received", "Archivos recibidos"),
    newItems: w("Novidades nos acompanhamentos", "New items to review", "Novedades para revisar"),
    update: w("Atualização disponível", "Update available", "Actualización disponible"),
    space: w("Pouco espaço em disco", "Low disk space", "Poco espacio en disco"),
  };
  useEffect(() => {
    const showMenu = () => show(true);
    window.addEventListener("notices-open", showMenu);
    return () => window.removeEventListener("notices-open", showMenu);
  }, []);
  const read = (item?: Notice) =>
    set((prev) => prev.map((x) => (!item || x === item ? { ...x, read: true } : x)));
  const visit = (entry: Notice) => {
    read(entry);
    show(false);
    setTimeout(() => {
      const go = useAppStore.getState().setActiveTab;
      // Phone notices open that phone's conversation, when it is known.
      if (["request", "received", "connected", "disconnected"].includes(entry.kind)) {
        openPhonePanel(entry.ref ? { deviceId: entry.ref } : {});
        return;
      }
      if (entry.kind === "newItems") {
        following();
        return;
      }
      if (entry.kind === "update") {
        const button = document.querySelector<HTMLButtonElement>(".update-chip");
        if (button) {
          if (button.dataset.state !== "open") button.click();
          return;
        }
        go("settings");
        return;
      }
      if (entry.kind === "space") {
        go("settings");
        return;
      }
      if (entry.n > 1) {
        useQueueStore.setState({ expandedId: null });
        go("queue");
        return;
      }
      const job = useQueueStore.getState().jobs.find((j) => j.id === entry.ref);
      if (!job) {
        go(entry.kind === "failure" ? "queue" : "library");
        return;
      }
      useQueueStore.setState({ expandedId: job.id });
      go("queue");
    }, 50);
  };
  const title = w("Notificações", "Notifications", "Notificaciones");
  const all = w("Marcar todas como lidas", "Mark all as read", "Marcar todas como leídas");
  const clear = w("Limpar histórico", "Clear history", "Borrar historial");
  const remove = w("Remover", "Dismiss", "Quitar");
  const mark = w("Marcar como lida", "Mark as read", "Marcar como leída");
  return (
    <Popover.Root
      open={open}
      onOpenChange={(v) => {
        show(v);
        ask(false);
      }}
    >
      <Tooltip content={title}>
        <Popover.Trigger asChild>
          <button
            className="status-chip status-chip-icon notice-trigger"
            ref={trigger}
            aria-label={title + (unread ? " · " + unread : "")}
          >
            <Bell size={14} />
            {!!unread && <span className="status-chip-mark" />}
          </button>
        </Popover.Trigger>
      </Tooltip>
      <Popover.Portal>
        <Popover.Content
          aria-label={title}
          side="top"
          align="end"
          sideOffset={8}
          collisionPadding={10}
          className="op-panel notice-pop"
          // Focus goes to the first notice, so no icon tooltip opens by itself and one Esc closes.
          onOpenAutoFocus={(e) => {
            const first = listRef.current?.querySelector<HTMLElement>(".notice-main");
            if (first) {
              e.preventDefault();
              first.focus();
            }
          }}
        >
          <div className="phone-row">
            <strong>
              {title}
              {!!unread && <span className="font-mono-num">{unread}</span>}
            </strong>
            <div className="notice-actions">
              {!!list.length && (
                <>
                  <Tooltip content={unread ? all : ""}>
                    <button disabled={!unread} aria-label={all} onClick={() => read()}>
                      <CheckCheck size={15} />
                    </button>
                  </Tooltip>
                  <Tooltip content={clear}>
                    <button aria-label={clear} aria-expanded={confirm} onClick={() => ask(!confirm)}>
                      <Trash2 size={14} />
                    </button>
                  </Tooltip>
                </>
              )}
              <Popover.Close aria-label={w("Fechar", "Close", "Cerrar")}>
                <X size={15} />
              </Popover.Close>
            </div>
          </div>
          {confirm && (
            <div className="notice-confirm">
              {clear}?
              <button
                onClick={() => {
                  set([]);
                  ask(false);
                }}
              >
                {w("Limpar", "Clear", "Borrar")}
              </button>
              <button onClick={() => ask(false)}>{w("Cancelar", "Cancel", "Cancelar")}</button>
            </div>
          )}
          {!list.length ? (
            <div className="notice-empty">
              {w("Nenhuma notificação por aqui.", "No notifications yet.", "Sin notificaciones.")}
            </div>
          ) : (
            <div className="notice-list" ref={listRef}>
              <Windowed items={list.map((item,i)=>({item,i}))} estimate={49}
                rowKey={({item,i})=>item.kind+"-"+item.at+"-"+i}>
              {({item,i}) => {
                const job = item.ref && useQueueStore.getState().jobs.find((j) => j.id === item.ref);
                const resolved = item.kind === "failure" && job && job.state === "done";
                const Icon = resolved ? CheckCheck : icons[item.kind];
                const label = resolved
                  ? w("Falha resolvida", "Issue resolved", "Fallo resuelto")
                  : item.name && item.kind === "connected"
                    ? phones.connected(item.name)
                    : item.name && item.kind === "disconnected"
                      ? phones.disconnected(item.name)
                      : labels[item.kind];
                const date = new Date(item.at),
                  time =
                    clock - item.at < 60000
                      ? w("agora", "now", "ahora")
                      : date.toDateString() === new Date(clock).toDateString()
                        ? formatTime(item.at, lang)
                        : formatDate(item.at, lang, clock);
                const sub =
                  item.kind === "request" || item.kind === "received"
                    ? (item.name ?? "")
                    : job && job.title && !job.title.includes("://") && item.n === 1
                      ? job.title
                      : "";
                return (
                  <div
                    className="notice-item"
                    data-unread={!item.read}
                    key={item.kind + "-" + item.at + "-" + i}
                  >
                    <button className="notice-main" onClick={() => visit(item)}>
                      <Icon size={15} />
                      <span>
                        <b>
                          {label}
                          {item.n > 1 && " · " + item.n}
                        </b>
                        <small>
                          {time}
                          {sub && " · " + sub}
                        </small>
                      </span>
                    </button>
                    <div className="notice-actions">
                      {!item.read && (
                        <Tooltip content={mark}>
                          <button aria-label={mark} onClick={() => read(item)}>
                            <Check size={14} />
                          </button>
                        </Tooltip>
                      )}
                      <Tooltip content={remove}>
                        <button
                          aria-label={remove}
                          onClick={() => {
                            set((prev) => prev.filter((x) => x !== item));
                            ask(false);
                          }}
                        >
                          <X size={13} />
                        </button>
                      </Tooltip>
                    </div>
                  </div>
                );
              }}
              </Windowed>
            </div>
          )}
        </Popover.Content>
      </Popover.Portal>
    </Popover.Root>
  );
}
