import { useEffect, useRef, useState } from "react";
import type { ComponentType, KeyboardEvent } from "react";
import { openPhonePanel } from "../../app/phonePanel";
import { launchStudio } from "../../features/studio/launch";
import { useT } from "../../i18n";
import { useWords } from "../../i18n/words";
import { useAppStore } from "../../stores/appStore";
import {
  Bell,
  Clock3,
  Command,
  Download,
  Library,
  ListMusic,
  Rss,
  Settings,
  Smartphone,
  Wrench,
} from "../../ui/icons";

/** The places of the menu, in focus order: the left column, the right column, then Exit. */
const LEFT = 4;
const RIGHT = 6;
const EXIT = LEFT + RIGHT;

/** Where a key takes the highlight from item `at` (-1: nothing highlighted), or null for other keys. */
export function nextItem(key: string, at: number): number | null {
  if (key === "Home") return 0;
  if (key === "End") return EXIT;
  if (key === "ArrowDown") return at === LEFT - 1 ? EXIT : at === EXIT ? 0 : at + 1;
  if (key === "ArrowUp") return at <= 0 || at === LEFT ? EXIT : at - 1;
  // Across: the item at about the same height, since the rows of the two columns differ.
  if (key === "ArrowRight")
    return at < 0 ? LEFT : at < LEFT ? LEFT + Math.round((at * (RIGHT - 1)) / (LEFT - 1)) : at;
  if (key === "ArrowLeft")
    return at < 0 ? 0 : at === EXIT ? LEFT - 1 : at < LEFT ? at : Math.round(((at - LEFT) * (LEFT - 1)) / (RIGHT - 1));
  return null;
}

const show = (view: string) => window.dispatchEvent(new CustomEvent("tools-view", { detail: view }));

/** The Start button of the task bar and its menu. */
export function StartMenu({ onExit }: { onExit: () => void }) {
  const w = useWords();
  const [open, setOpen] = useState(false);
  const box = useRef<HTMLDivElement>(null);
  const button = useRef<HTMLButtonElement>(null);
  const menu = useRef<HTMLDivElement>(null);
  const byKeyboard = useRef(false);

  // The title bar pales while the window is out of focus, and the open menu goes away.
  useEffect(() => {
    const root = document.documentElement;
    const mark = () => {
      const away = !document.hasFocus();
      root.toggleAttribute("data-nos-away", away);
      if (away) setOpen(false);
    };
    mark();
    window.addEventListener("focus", mark);
    window.addEventListener("blur", mark);
    return () => {
      window.removeEventListener("focus", mark);
      window.removeEventListener("blur", mark);
      root.removeAttribute("data-nos-away");
    };
  }, []);

  useEffect(() => {
    if (!open) return;
    const first = byKeyboard.current ? menu.current?.querySelector<HTMLElement>("[role=menuitem]") : null;
    (first ?? menu.current)?.focus({ preventScroll: true });
    const outside = (e: PointerEvent) => {
      if (!box.current?.contains(e.target as Node)) setOpen(false);
    };
    document.addEventListener("pointerdown", outside, true);
    return () => document.removeEventListener("pointerdown", outside, true);
  }, [open]);

  const close = () => {
    setOpen(false);
    button.current?.focus({ preventScroll: true });
  };

  const onKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    if (e.key === "Tab") return close();
    if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      return close();
    }
    if (e.ctrlKey || e.metaKey || e.altKey) return;
    const items = Array.from(menu.current?.querySelectorAll<HTMLElement>("[role=menuitem]") ?? []);
    const at = items.indexOf(document.activeElement as HTMLElement);
    let to = nextItem(e.key, at);
    // A letter jumps to the next item that starts with it.
    if (to === null && e.key.length === 1 && e.key !== " ") {
      const letter = e.key.toLowerCase();
      const found = [...items.slice(at + 1), ...items.slice(0, at + 1)].find((item) =>
        item.textContent?.toLowerCase().startsWith(letter),
      );
      to = found ? items.indexOf(found) : null;
    }
    if (to === null) return;
    e.preventDefault();
    items[to]?.focus({ preventScroll: true });
  };

  return (
    <div
      ref={box}
      className="nos-start-box"
      onBlur={(e) => {
        if (e.relatedTarget && !e.currentTarget.contains(e.relatedTarget)) setOpen(false);
      }}
    >
      <button
        ref={button}
        type="button"
        className="nos-start"
        aria-haspopup="menu"
        aria-expanded={open}
        aria-controls={open ? "nos-start-menu" : undefined}
        onClick={(e) => {
          byKeyboard.current = e.detail === 0;
          setOpen(!open);
        }}
        onKeyDown={(e) => {
          if (open || (e.key !== "ArrowUp" && e.key !== "ArrowDown")) return;
          e.preventDefault();
          byKeyboard.current = true;
          setOpen(true);
        }}
      >
        <i className="nos-logo" aria-hidden="true" />
        {w("iniciar", "start", "inicio")}
      </button>
      {open && (
        <div
          ref={menu}
          id="nos-start-menu"
          className="nos-menu"
          role="menu"
          aria-label={w("Menu Iniciar", "Start menu", "Menú Inicio")}
          tabIndex={-1}
          onKeyDown={onKeyDown}
          // One highlight only, shared by the mouse and the arrows.
          onPointerMove={(e) => {
            const item = (e.target as Element).closest<HTMLElement>("[role=menuitem]") ?? menu.current;
            if (item !== document.activeElement) item?.focus({ preventScroll: true });
          }}
        >
          <StartPanel
            run={(action) => {
              close();
              action();
            }}
            onExit={onExit}
          />
        </div>
      )}
    </div>
  );
}

/** What the open menu shows. `run` closes the menu before it does the action. */
export function StartPanel({ run, onExit }: { run: (action: () => void) => void; onExit: () => void }) {
  const t = useT();
  const w = useWords();
  const tab = useAppStore((s) => s.setActiveTab);
  const big = (Icon: ComponentType<{ size?: number }>, label: string, hint: string, action: () => void) => (
    <button type="button" role="menuitem" tabIndex={-1} className="nos-menu-big" onClick={() => run(action)}>
      <Icon size={25} />
      <span>
        <b>{label}</b>
        <small>{hint}</small>
      </span>
    </button>
  );
  const small = (Icon: ComponentType<{ size?: number }>, label: string, action: () => void) => (
    <button type="button" role="menuitem" tabIndex={-1} className="nos-menu-small" onClick={() => run(action)}>
      <Icon size={19} />
      <span>{label}</span>
    </button>
  );
  return (
    <>
      <div className="nos-menu-top" aria-hidden="true">
        <Avatar />
        <span>Boladão</span>
      </div>
      <div className="nos-menu-body" role="presentation">
        <div className="nos-menu-left" role="presentation">
          {big(Download, t.app.tabs.download, w("Vídeo e áudio", "Video and audio", "Video y audio"), () => tab("download"))}
          {big(ListMusic, t.app.tabs.queue, w("Em andamento", "In progress", "En curso"), () => tab("queue"))}
          {big(Library, t.app.tabs.library, w("Tudo que você baixou", "All your downloads", "Todo lo descargado"), () =>
            tab("library"),
          )}
          {big(Wrench, w("Oficina", "Workshop", "Taller"), w("Cortar e converter", "Cut and convert", "Cortar y convertir"), () =>
            launchStudio(),
          )}
        </div>
        <div className="nos-menu-right" role="presentation">
          {small(Settings, t.app.tabs.settings, () => tab("settings"))}
          <hr />
          {small(Smartphone, w("Celulares", "Phones", "Teléfonos"), () => openPhonePanel())}
          {small(Clock3, w("Agenda", "Schedule", "Horario"), () => show("time"))}
          {small(Rss, w("Acompanhamentos", "Following", "Seguimiento"), () => show("sources"))}
          {small(Bell, w("Avisos", "Notifications", "Avisos"), () => show("alerts"))}
          <hr />
          {small(Command, w("Comandos", "Commands", "Comandos"), () => show("menu"))}
        </div>
      </div>
      <div className="nos-menu-foot" role="presentation">
        <button type="button" role="menuitem" tabIndex={-1} className="nos-menu-exit" onClick={() => run(onExit)}>
          <svg width="24" height="24" viewBox="0 0 24 24" aria-hidden="true">
            <linearGradient id="nos-exit" x1="0" y1="0" x2=".7" y2="1">
              <stop offset="0" stopColor="#f9a183" />
              <stop offset=".45" stopColor="#e2491d" />
              <stop offset="1" stopColor="#b52a08" />
            </linearGradient>
            <rect x="1.5" y="1.5" width="21" height="21" rx="3.5" fill="url(#nos-exit)" stroke="#fff" />
            <path d="M8.4 8a5.4 5.4 0 1 0 7.2 0M12 5.5v6.5" fill="none" stroke="#fff" strokeWidth="2" strokeLinecap="round" />
          </svg>
          <span>{w("Fechar", "Close", "Cerrar")}</span>
        </button>
      </div>
    </>
  );
}

/** The light a disc throws back, one slice per colour, on both sides of the hole. */
const SLICES = [
  ["M24 24L28.4 7.6A17 17 0 0 1 34.5 10.6Z", "#ff8fb0"],
  ["M24 24L34.5 10.6A17 17 0 0 1 38.1 14.5Z", "#ffe27a"],
  ["M24 24L38.1 14.5A17 17 0 0 1 40.5 19.9Z", "#8df0a8"],
  ["M24 24L40.5 19.9A17 17 0 0 1 40.9 25.8Z", "#7cc7ff"],
  ["M24 24L40.9 25.8A17 17 0 0 1 39.8 30.4Z", "#b79bff"],
  ["M24 24L19.6 40.4A17 17 0 0 1 13.5 37.4Z", "#ff8fb0"],
  ["M24 24L13.5 37.4A17 17 0 0 1 9.9 33.5Z", "#ffe27a"],
  ["M24 24L9.9 33.5A17 17 0 0 1 7.5 28.1Z", "#8df0a8"],
  ["M24 24L7.5 28.1A17 17 0 0 1 7.1 22.2Z", "#7cc7ff"],
  ["M24 24L7.1 22.2A17 17 0 0 1 8.2 17.6Z", "#b79bff"],
];

/** The picture of the account: a burned disc on a sunset, drawn for this theme. */
function Avatar() {
  return (
    <svg className="nos-avatar" width="48" height="48" viewBox="0 0 48 48">
      <linearGradient id="nos-av-sky" x1="0" y1="0" x2="0" y2="1">
        <stop offset="0" stopColor="#ffd86b" />
        <stop offset=".55" stopColor="#f58a2a" />
        <stop offset="1" stopColor="#c23a12" />
      </linearGradient>
      <linearGradient id="nos-av-disc" x1="0" y1="0" x2=".8" y2="1">
        <stop offset="0" stopColor="#fff" />
        <stop offset=".5" stopColor="#c9d2e2" />
        <stop offset="1" stopColor="#8795b0" />
      </linearGradient>
      <rect width="48" height="48" fill="url(#nos-av-sky)" />
      <ellipse cx="26" cy="42.5" rx="17" ry="3" fill="#5a1504" opacity=".35" />
      <circle cx="24" cy="24" r="17.5" fill="url(#nos-av-disc)" stroke="#5d6a86" />
      <g opacity=".75">
        {SLICES.map(([d, fill]) => (
          <path key={d} d={d} fill={fill} />
        ))}
      </g>
      <circle cx="24" cy="24" r="6.5" fill="#eef2f9" stroke="#9aa7bf" />
      <circle cx="24" cy="24" r="2.8" fill="#e56b1f" stroke="#7f8ba4" />
    </svg>
  );
}
