import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { useReduceMotion } from "../../app/motion";
import { useWindowMinimized } from "../../lib/away";
import { useWords } from "../../i18n/words";
import { useLimiterStore } from "../../stores/limiterStore";
import { Tooltip, TooltipKey } from "../../ui/Tooltip";
import { calmSound, clockText, createDeck, createMeter, isTurn, listen } from "./signal";
import { createVisual, VISUALS, type Visual, type VisualId } from "./visuals";

const KEY = "boladao.nostalgia.visual";
/** Under 60 frames a second: every frame of a 60 or 75 Hz screen, every second one from 120 to 144 Hz. */
const FRAME_MS = 13;
/** Walking through the list with the arrows opens a player per item: only the one that stays is drawn. */
const OPEN_MS = 160;
const KEEP_MS = 15000;
/** Between the player and the fold of its panel. */
const FOLD_GAP = 5;

type Choice = VisualId | "random";
const CHOICES: Choice[] = ["random", ...VISUALS];
const saved = (): Choice => CHOICES.find((id) => id === localStorage.getItem(KEY)) ?? "random";

const draw = createDeck(VISUALS);
/** "Random" goes on from song to song: the picture on the air and for how many seconds. */
let onAir: VisualId = "alchemy",
  airtime = 0;
function pick() {
  airtime = 0;
  return (onAir = draw(onAir));
}

let shared: Visual | null = null;
let expiry: ReturnType<typeof setTimeout> | undefined;
/** One WebGL context for all the players: a new one per song would compile the shaders again. */
function borrow() {
  clearTimeout(expiry);
  if (shared?.lost) shared = null;
  return (shared ??= createVisual());
}
function giveBack() {
  clearTimeout(expiry);
  expiry = setTimeout(() => {
    shared?.destroy();
    shared = null;
  }, KEEP_MS);
}

/** The moving picture of a player while only sound plays, with its name, the clock and full screen. */
export function Visualizer({ mediaRef }: { mediaRef: React.RefObject<HTMLVideoElement | null> }) {
  const w = useWords();
  const reduce = useReduceMotion(),
    game = useLimiterStore((s) => s.gameMode.active);
  const frozen = reduce || game;
  const root = useRef<HTMLDivElement>(null),
    screen = useRef<HTMLDivElement>(null),
    clock = useRef<HTMLSpanElement>(null),
    expand = useRef<HTMLButtonElement>(null);
  const [choice, choose] = useState<Choice>(saved);
  const [id, show] = useState<VisualId>(() => (choice === "random" ? onAir : choice));
  const [losses, lose] = useState(0),
    [missing, miss] = useState(false),
    [full, enlarge] = useState(false);
  const now = useRef({ id, random: false });
  now.current = { id, random: choice === "random" };
  const change = useRef<((id: VisualId) => void) | null>(null);
  // WebView2 keeps `document.hidden` false for a minimized window (lib/away.ts).
  const minimized = useWindowMinimized();
  const away = useRef(minimized),
    look = useRef<(() => void) | null>(null);
  useEffect(() => {
    away.current = minimized;
    look.current?.();
  }, [minimized]);

  // The height left in the panel for the picture: it changes with the window, with the actions at the foot of
  // the panel and with the second row of controls.
  useLayoutEffect(() => {
    const holder = screen.current,
      shell = holder?.closest<HTMLElement>(".transport"),
      controls = shell?.querySelector(".transport-bar"),
      panel = shell?.closest<HTMLElement>(".lib-detail-body");
    if (!holder || !shell || !controls || !panel) return;
    const measure = () => {
      if (shell.classList.contains("is-expanded")) return;
      const top = shell.getBoundingClientRect().top - panel.getBoundingClientRect().top + panel.scrollTop;
      const rest = shell.offsetHeight - holder.offsetHeight;
      holder.style.setProperty("--room", panel.clientHeight - top - rest - FOLD_GAP + "px");
    };
    measure();
    const sizes = new ResizeObserver(measure);
    sizes.observe(panel);
    sizes.observe(controls);
    return () => sizes.disconnect();
  }, []);

  useEffect(() => {
    const media = mediaRef.current,
      holder = screen.current;
    if (!media || !holder) return;
    const meter = createMeter();
    let visual: Visual | null = null,
      analyser: AnalyserNode | null = null,
      raf = 0,
      last = 0;

    const stop = () => {
      cancelAnimationFrame(raf);
      raf = 0;
    };
    const tick = (at: number) => {
      raf = requestAnimationFrame(tick);
      if (at - last < FRAME_MS || !visual) return;
      const dt = Math.min(0.05, (at - last) / 1000);
      last = at;
      const playing = !media.paused;
      // Playing without an analyser (no click yet): the picture still moves, gently.
      const sound = playing && !analyser ? calmSound(1) : meter.read(playing ? analyser : null, dt, analyser?.context.sampleRate);
      visual.frame(sound, dt);
      if (!playing && !sound.life) return stop();
      if (!playing || !now.current.random) return;
      airtime += dt;
      if (isTurn(airtime, sound.beat)) show(pick());
    };
    const settle = () => visual?.still(now.current.id, media.paused ? 0 : 1);
    const run = () => {
      if (!visual && !open()) return;
      if (frozen) return settle();
      if (raf || document.hidden || away.current) return;
      last = performance.now() - FRAME_MS;
      raf = requestAnimationFrame(tick);
    };
    const play = () => {
      if (!frozen) analyser = listen(media);
      run();
    };
    const pause = () => {
      if (frozen) settle();
    };
    const visibility = () => {
      if (document.hidden || away.current) stop();
      else if (!frozen && (!media.paused || meter.sound.life)) run();
    };
    const tell = () => {
      if (clock.current) clock.current.textContent = clockText(media.currentTime);
    };
    const fit = () => {
      const box = holder.getBoundingClientRect();
      if (box.width && box.height) visual?.resize(box.width * devicePixelRatio, box.height * devicePixelRatio);
    };
    const lost = (e: Event) => {
      e.preventDefault();
      stop();
      if (losses < 2) lose(losses + 1);
      else miss(true);
    };
    function open() {
      clearTimeout(opening);
      visual = borrow();
      if (!visual) {
        miss(true);
        return false;
      }
      holder!.append(visual.canvas);
      visual.canvas.addEventListener("webglcontextlost", lost);
      fit();
      settle();
      return true;
    }

    const opening = setTimeout(() => {
      if (!visual) open();
    }, OPEN_MS);
    const sizes = new ResizeObserver(fit);
    sizes.observe(holder);
    change.current = (next) => {
      if (raf) visual?.show(next);
      else settle();
    };
    const events = { play, pause, timeupdate: tell, seeked: tell, loadedmetadata: tell, emptied: tell };
    for (const [name, fn] of Object.entries(events)) media.addEventListener(name, fn);
    document.addEventListener("visibilitychange", visibility);
    look.current = visibility;
    tell();
    if (!media.paused) play();
    return () => {
      stop();
      clearTimeout(opening);
      sizes.disconnect();
      change.current = look.current = null;
      for (const [name, fn] of Object.entries(events)) media.removeEventListener(name, fn);
      document.removeEventListener("visibilitychange", visibility);
      if (!visual) return;
      visual.canvas.removeEventListener("webglcontextlost", lost);
      if (visual.canvas.parentNode === holder) {
        visual.canvas.remove();
        giveBack();
      }
    };
  }, [mediaRef, frozen, losses]);

  useEffect(() => change.current?.(id), [id]);

  // The player's own expanded layout, entered from the picture: there the player has no button for it.
  useLayoutEffect(() => {
    const shell = root.current?.closest<HTMLElement>(".transport");
    if (!full || !shell) return;
    shell.classList.add("is-expanded");
    const keys = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        e.stopPropagation();
        enlarge(false);
        expand.current?.focus();
      } else if (e.key === "Tab") {
        const stops = [...shell.querySelectorAll<HTMLElement>("button:not(:disabled), input:not(:disabled)")];
        const edge = stops[e.shiftKey ? 0 : stops.length - 1];
        if (document.activeElement !== edge && stops.includes(document.activeElement as HTMLElement)) return;
        e.preventDefault();
        e.stopPropagation();
        stops[e.shiftKey ? stops.length - 1 : 0]?.focus();
      }
    };
    window.addEventListener("keydown", keys, true);
    return () => {
      window.removeEventListener("keydown", keys, true);
      shell.classList.remove("is-expanded");
    };
  }, [full]);

  if (missing) return null;

  const bars = w("Barras e ondas", "Bars and Waves", "Barras y ondas");
  const names: Record<VisualId, [group: string, name: string]> = {
    alchemy: [w("Alquimia", "Alchemy", "Alquimia"), w("Raios", "Rays", "Rayos")],
    water: [w("Ambiente", "Ambience", "Ambiente"), w("Água", "Water", "Agua")],
    tunnel: [w("Viagem", "Voyage", "Viaje"), w("Túnel", "Tunnel", "Túnel")],
    galaxy: [w("Partículas", "Particles", "Partículas"), w("Galáxia", "Galaxy", "Galaxia")],
    plasma: [w("Cores", "Colors", "Colores"), "Plasma"],
    bars: [bars, w("Barras", "Bars", "Barras")],
    scope: [bars, w("Osciloscópio", "Scope", "Osciloscopio")],
  };
  const random = choice === "random";
  const [group, name] = names[id];
  const step = (by: number) => {
    const next = CHOICES[(CHOICES.indexOf(choice) + by + CHOICES.length) % CHOICES.length];
    localStorage.setItem(KEY, next);
    choose(next);
    show(next === "random" ? pick() : next);
  };
  const previous = w("Visualização anterior", "Previous visualization", "Visualización anterior"),
    next = w("Próxima visualização", "Next visualization", "Visualización siguiente");
  const size = full
    ? w("Sair da tela cheia", "Exit full screen", "Salir de pantalla completa")
    : w("Tela cheia", "Full screen", "Pantalla completa");
  return (
    <div ref={root} className="nos-visual">
      <div ref={screen} className="nos-visual-screen" aria-hidden="true" onDoubleClick={() => enlarge(!full)} />
      <div className="nos-visual-bar">
        <Tooltip content={previous}>
          <button type="button" className="nos-visual-btn" aria-label={previous} onClick={() => step(-1)}>
            <svg viewBox="0 0 9 9" aria-hidden="true">
              <path d="M6.2 1v7L2 4.5z" />
            </svg>
          </button>
        </Tooltip>
        <Tooltip content={next}>
          <button type="button" className="nos-visual-btn" aria-label={next} onClick={() => step(1)}>
            <svg viewBox="0 0 9 9" aria-hidden="true">
              <path d="M2.8 1v7L7 4.5z" />
            </svg>
          </button>
        </Tooltip>
        <span className="nos-visual-name" aria-live={random ? "off" : "polite"}>
          {(random ? w("Aleatório", "Random", "Aleatorio") : group) + ": " + name}
        </span>
        <span ref={clock} className="nos-visual-clock" aria-hidden="true">
          00:00
        </span>
        <Tooltip
          content={
            <>
              {size}
              {full && <TooltipKey>Esc</TooltipKey>}
            </>
          }
        >
          <button ref={expand} type="button" className="nos-visual-btn" aria-label={size} aria-pressed={full} onClick={() => enlarge(!full)}>
            <svg viewBox="0 0 9 9" aria-hidden="true">
              {full ? <path d="M3 2.500v-2h5.500V6h-2M.500 3H6v5.500H.500z" fill="none" stroke="#fff" /> : <path d="M4 .800h4.200V5zM5 8.200H.800V4z" />}
            </svg>
          </button>
        </Tooltip>
      </div>
    </div>
  );
}
