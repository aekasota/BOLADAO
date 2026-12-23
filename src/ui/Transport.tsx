import React, { useEffect, useId, useRef, useState } from "react";
import {
  Play,
  Pause,
  RotateCcw,
  RotateCw,
  Volume2,
  VolumeX,
  Repeat,
  Maximize2,
  Minimize2,
  MoreHorizontal,
  Music2,
  LoaderCircle,
  SkipBack,
  SkipForward,
} from "./icons";
import { PLATFORM } from "../lib/platform";
import { Tooltip, TooltipKey } from "./Tooltip";
import "./transport.css";

type Props = Omit<React.VideoHTMLAttributes<HTMLVideoElement>, "controls"> & {
  mediaRef: React.RefObject<HTMLVideoElement | null>;
  w: (pt: string, en: string, es: string) => string;
  audioOnly?: boolean;
  silent?: boolean;
  artwork?: string;
  heading?: string;
  detail?: string;
  wave?: string;
  offset?: number;
  editing?: boolean;
  navigation?: { previous?: () => void; next?: () => void };
  /** False: the WebView cannot decode this video's picture (only the sound plays). True: it came after all. */
  onPicture?: (shown: boolean) => void;
  /** Shown above the controls while only sound plays. */
  visual?: React.ReactNode;
};
/** Duration as the spec writes it: "4:07", hours only from one hour ("1:05:32"). */
export function timeText(seconds: number) {
  const value = Math.max(0, Math.floor(Number.isFinite(seconds) ? seconds : 0));
  const pad = (n: number) => String(n).padStart(2, "0");
  const h = Math.floor(value / 3600),
    m = Math.floor(value / 60) % 60,
    s = value % 60;
  return h ? h + ":" + pad(m) + ":" + pad(s) : m + ":" + pad(s);
}
/** Playback rate as the language writes it: "1,25×" in PT and ES, "1.25×" in EN. */
export function rateText(rate: number, separator: string) {
  return String(rate).replace(".", separator) + "×";
}
let current: HTMLVideoElement | null = null;
const rates = [0.5, 0.75, 1, 1.25, 1.5, 1.75, 2];

let volumeWorks: boolean | undefined;
/** iOS leaves the volume to the hardware keys: a page cannot change it, only mute. */
function canSetVolume(): boolean {
  if (volumeWorks === undefined) {
    try {
      const probe = document.createElement("audio");
      probe.volume = 0.5;
      volumeWorks = probe.volume === 0.5;
    } catch {
      volumeWorks = false;
    }
  }
  return volumeWorks;
}

type Meta = { heading?: string; detail?: string; artwork?: string };
/** Title shown by the system media controls (Windows overlay, lock screen). */
function showSession(meta: Meta | null) {
  if (typeof navigator === "undefined" || !("mediaSession" in navigator)) return;
  try {
    navigator.mediaSession.metadata =
      meta?.heading && typeof MediaMetadata !== "undefined"
        ? new MediaMetadata({
            title: meta.heading,
            artist: meta.detail ?? "",
            artwork: meta.artwork ? [{ src: meta.artwork }] : [],
          })
        : null;
  } catch {
    // The platform refused the artwork or the metadata: playback goes on without it.
  }
}

const SHELL_KEYS = [" ", "ArrowLeft", "ArrowRight", "Home", "End", "Enter", "Escape"];
const SEEK_KEYS: Record<string, number> = { ArrowLeft: -1, ArrowDown: -1, ArrowRight: 1, ArrowUp: 1 };

export function Transport({
  mediaRef,
  w,
  audioOnly,
  silent,
  artwork,
  heading,
  detail,
  wave,
  offset = 0,
  editing,
  navigation,
  className,
  onPicture,
  visual,
  ...props
}: Props) {
  const shell = useRef<HTMLDivElement>(null);
  const expand = useRef<HTMLButtonElement>(null);
  const moreButton = useRef<HTMLButtonElement>(null);
  const extrasId = useId();
  const meta = useRef<Meta>({});
  meta.current = { heading, detail, artwork };
  const picture = useRef(onPicture);
  picture.current = onPicture;
  const [playing, play] = useState(false),
    [waiting, wait] = useState(false),
    [error, fail] = useState(false);
  const [duration, length] = useState(0),
    [pos, move] = useState(0);
  const [volume, level] = useState(1),
    [muted, mute] = useState(false),
    [loop, repeat] = useState(false),
    [rate, speed] = useState(1);
  const [open, more] = useState(false),
    [full, enlarge] = useState(false),
    [noImage, missing] = useState(false);
  const [sound, soundOnly] = useState(!!audioOnly);
  useEffect(() => {
    const v = mediaRef.current;
    if (!v) return;
    let reported = false;
    // WebKitGTK only learns the picture's size once the video plays, and a `resize` brings it: the
    // wait counts while it is playing.
    const patience = PLATFORM === "linux" ? 2000 : 0;
    let late = 0;
    const report = () => {
      late = 0;
      if (reported || !v.currentSrc || v.videoWidth || (patience && v.paused)) return;
      reported = true;
      soundOnly(true);
      picture.current?.(false);
    };
    function sync() {
      if (!v) return;
      length(Number.isFinite(v.duration) ? v.duration : 0);
      move(v.currentTime);
      level(v.volume);
      mute(v.muted);
      speed(v.playbackRate);
      if (v.readyState >= 1) {
        if (reported && v.videoWidth) {
          reported = false;
          picture.current?.(true);
        }
        soundOnly(!!audioOnly || (!v.videoWidth && (reported || !patience)));
        // The probe saw a video track, but the WebView decodes only the sound.
        if (!audioOnly && !v.videoWidth) {
          if (!patience) report();
          else if (!v.paused) late ||= window.setTimeout(report, patience);
        }
      }
    }
    function start() {
      if (current && current !== v) current.pause();
      current = v;
      play(true);
      fail(false);
      showSession(meta.current);
    }
    const events: Record<string, () => void> = {
      loadedmetadata: sync,
      loadeddata: sync,
      resize: sync,
      durationchange: sync,
      timeupdate: sync,
      volumechange: sync,
      ratechange: sync,
      play: start,
      playing: () => wait(false),
      waiting: () => wait(true),
      canplay: () => wait(false),
      seeked: sync,
      pause: () => {
        play(false);
        wait(false);
      },
      ended: () => play(false),
      error: () => {
        wait(false);
        play(false);
        fail(true);
      },
    };
    const stop = () => v.pause();
    for (const [name, fn] of Object.entries(events)) v.addEventListener(name, fn);
    window.addEventListener("pagehide", stop);
    sync();
    return () => {
      window.clearTimeout(late);
      for (const [name, fn] of Object.entries(events)) v.removeEventListener(name, fn);
      window.removeEventListener("pagehide", stop);
      if (current === v) {
        current = null;
        showSession(null);
      }
      v.pause();
    };
  }, [mediaRef, audioOnly, props.src]);
  useEffect(() => {
    if (!full) return;
    const escape = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        e.stopPropagation();
        enlarge(false);
        expand.current?.focus();
      }
    };
    window.addEventListener("keydown", escape, true);
    return () => window.removeEventListener("keydown", escape, true);
  }, [full]);
  function seek(value: number) {
    const v = mediaRef.current;
    if (!v || !duration) return;
    v.currentTime = Math.max(0, Math.min(value, duration));
    move(v.currentTime);
  }
  function toggle() {
    const v = mediaRef.current;
    if (!v) return;
    if (v.paused) {
      if (v.ended) seek(0);
      void v.play().catch((e) => {
        if (e.name !== "AbortError") fail(true);
      });
    } else v.pause();
  }
  /** Keeps Tab inside the player while it covers the window. */
  function trapFocus(e: React.KeyboardEvent<HTMLDivElement>) {
    const root = shell.current;
    if (!root) return;
    const stops = [
      root,
      ...root.querySelectorAll<HTMLElement>("button:not(:disabled), input:not(:disabled)"),
    ];
    const first = stops[0],
      last = stops[stops.length - 1];
    if (e.shiftKey && document.activeElement === first) {
      e.preventDefault();
      last.focus();
    } else if (!e.shiftKey && document.activeElement === last) {
      e.preventDefault();
      first.focus();
    }
  }
  const separator = w(",", ".", ",");
  const action = playing ? w("Pausar", "Pause", "Pausar") : w("Reproduzir", "Play", "Reproducir");
  const spaceKey = w("Espaço", "Space", "Espacio");
  const seekLabel = w("Posição", "Position", "Posición");
  const fullscreen = full ? w("Restaurar", "Restore", "Restaurar") : w("Expandir", "Expand", "Expandir");
  const rateLabel = w("Velocidade de reprodução", "Playback speed", "Velocidad de reproducción");
  const silence = muted || volume === 0;
  const format = (n: number) => timeText(n + offset);
  const clockWidth = (timeText(duration + offset).length || 5) + "ch";
  const prev = w("Anterior", "Previous", "Anterior"),
    next = w("Próximo", "Next", "Siguiente");
  const back = w("Voltar 5 s", "Back 5 s", "Retroceder 5 s"),
    ahead = w("Avançar 5 s", "Forward 5 s", "Avanzar 5 s");
  const muteLabel = silence
    ? w("Ativar som", "Unmute", "Activar sonido")
    : w("Silenciar", "Mute", "Silenciar");
  const loopLabel = w("Repetir", "Loop", "Repetir");
  const extra = w("Mais controles", "More controls", "Más controles");
  return (
    <div
      ref={shell}
      className={"transport" + (full ? " is-expanded" : "")}
      role="group"
      aria-label={w("Reprodução", "Playback", "Reproducción")}
      tabIndex={0}
      onKeyDown={(e) => {
        if (e.ctrlKey || e.altKey || e.metaKey) return;
        if (full && e.key === "Tab") return trapFocus(e);
        if (SHELL_KEYS.includes(e.key) && e.key !== "Escape") e.stopPropagation();
        if (e.key === "Escape" && open && !full) {
          e.preventDefault();
          e.stopPropagation();
          more(false);
          moreButton.current?.focus();
          return;
        }
        // Buttons and sliders handle their own keys; the shortcuts work from the player itself.
        const target = e.target as HTMLElement;
        if (target !== e.currentTarget && target.closest("button, input")) return;
        if (e.key === " ") toggle();
        else if (e.key === "ArrowLeft") seek(pos - 5);
        else if (e.key === "ArrowRight") seek(pos + 5);
        else if (e.key === "Home") seek(0);
        else if (e.key === "End") seek(duration);
        else return;
        e.preventDefault();
      }}
    >
      <video
        {...props}
        ref={mediaRef}
        className={"transport-video" + (className ? " " + className : "")}
        playsInline
        controls={false}
        disablePictureInPicture
        disableRemotePlayback
        tabIndex={-1}
        aria-hidden={sound}
        data-sound={sound}
        onContextMenu={(e) => e.preventDefault()}
        onClick={toggle}
      />
      {sound && heading && (
        <div className="transport-art">
          {artwork && !noImage ? (
            <img className="transport-cover" alt="" src={artwork} onError={() => missing(true)} />
          ) : (
            <Music2 className="transport-cover" size={24} />
          )}
          <div className="transport-heading">
            <Tooltip content={heading}>
              <strong className="transport-title">{heading}</strong>
            </Tooltip>
            {detail && (
              <Tooltip content={detail}>
                <small className="transport-detail">{detail}</small>
              </Tooltip>
            )}
          </div>
        </div>
      )}
      {sound && visual}
      <div className="transport-bar">
        <div className="transport-time">
          <span className="transport-clock" style={{ minWidth: clockWidth }}>
            {format(pos)}
          </span>
          {(!editing || full) && (
            <div className="transport-track">
              {wave && <div className="transport-wave" style={{ WebkitMaskImage: `url("${wave}")`, maskImage: `url("${wave}")` }} />}
              <input
                type="range"
                className="transport-range"
                min={0}
                max={duration || 1}
                step=".01"
                value={Math.min(pos, duration)}
                style={
                  { "--progress": (duration ? (pos / duration) * 100 : 0) + "%" } as React.CSSProperties
                }
                disabled={!duration}
                aria-label={seekLabel}
                aria-valuetext={w(
                  format(pos) + " de " + format(duration),
                  format(pos) + " of " + format(duration),
                  format(pos) + " de " + format(duration),
                )}
                onKeyDown={(e) => {
                  // 1 s per arrow, 5 s with Shift (the native step would be 0.01 s).
                  const dir = SEEK_KEYS[e.key];
                  if (dir) seek(pos + dir * (e.shiftKey ? 5 : 1));
                  else if (e.key === "Home") seek(0);
                  else if (e.key === "End") seek(duration);
                  else return;
                  e.preventDefault();
                  e.stopPropagation();
                }}
                onChange={(e) => seek(+e.target.value)}
              />
            </div>
          )}
          <span className="transport-clock transport-clock-end" style={{ minWidth: clockWidth }}>
            {format(duration)}
          </span>
        </div>
        <div className="transport-main">
          {navigation && (
            <Tooltip content={prev}>
              <button
                type="button"
                className="transport-btn"
                aria-label={prev}
                disabled={!navigation.previous}
                onClick={navigation.previous}
              >
                <SkipBack />
              </button>
            </Tooltip>
          )}
          <Tooltip
            content={
              <>
                {back}
                <TooltipKey>←</TooltipKey>
              </>
            }
          >
            <button
              type="button"
              className="transport-btn"
              aria-label={back}
              disabled={!duration}
              onClick={() => seek(pos - 5)}
            >
              <RotateCcw />
            </button>
          </Tooltip>
          <Tooltip
            content={
              <>
                {action}
                <TooltipKey>{spaceKey}</TooltipKey>
              </>
            }
          >
            <button type="button" className="transport-btn transport-play" aria-label={action} onClick={toggle}>
              {waiting ? (
                <LoaderCircle className="transport-spin" />
              ) : playing ? (
                <Pause fill="currentColor" />
              ) : (
                <Play fill="currentColor" />
              )}
            </button>
          </Tooltip>
          <Tooltip
            content={
              <>
                {ahead}
                <TooltipKey>→</TooltipKey>
              </>
            }
          >
            <button
              type="button"
              className="transport-btn"
              aria-label={ahead}
              disabled={!duration}
              onClick={() => seek(pos + 5)}
            >
              <RotateCw />
            </button>
          </Tooltip>
          {navigation && (
            <Tooltip content={next}>
              <button
                type="button"
                className="transport-btn"
                aria-label={next}
                disabled={!navigation.next}
                onClick={navigation.next}
              >
                <SkipForward />
              </button>
            </Tooltip>
          )}
          <Tooltip content={extra}>
            <button
              ref={moreButton}
              type="button"
              className="transport-btn"
              aria-label={extra}
              aria-expanded={open}
              aria-controls={open ? extrasId : undefined}
              onClick={() => more(!open)}
            >
              <MoreHorizontal />
            </button>
          </Tooltip>
        </div>
        {open && (
          <div className="transport-extra" id={extrasId}>
            {!silent && (
              <>
                <Tooltip content={muteLabel}>
                  <button
                    type="button"
                    className="transport-btn"
                    aria-label={muteLabel}
                    onClick={() => {
                      const v = mediaRef.current;
                      if (v) {
                        if (!v.volume) v.volume = 1;
                        v.muted = !silence;
                      }
                    }}
                  >
                    {silence ? <VolumeX /> : <Volume2 />}
                  </button>
                </Tooltip>
                {canSetVolume() && (
                  <input
                    type="range"
                    className="transport-range transport-volume"
                    aria-label={w("Volume", "Volume", "Volumen")}
                    min={0}
                    max={1}
                    step=".01"
                    value={muted ? 0 : volume}
                    onChange={(e) => {
                      const v = mediaRef.current;
                      if (v) {
                        v.muted = false;
                        v.volume = +e.target.value;
                      }
                    }}
                    style={{ "--progress": (muted ? 0 : volume * 100) + "%" } as React.CSSProperties}
                  />
                )}
              </>
            )}
            <Tooltip content={rateLabel}>
              <button
                type="button"
                className="transport-btn transport-rate"
                aria-label={rateLabel + " " + rateText(rate, separator)}
                onClick={() => {
                  const v = mediaRef.current;
                  if (v) v.playbackRate = rates[(rates.indexOf(rate) + 1) % rates.length];
                }}
              >
                {rateText(rate, separator)}
              </button>
            </Tooltip>
            {!editing && (
              <Tooltip content={loopLabel}>
                <button
                  type="button"
                  className="transport-btn"
                  aria-label={loopLabel}
                  aria-pressed={loop}
                  onClick={() => {
                    const v = mediaRef.current;
                    if (v) repeat((v.loop = !loop));
                  }}
                >
                  <Repeat />
                </button>
              </Tooltip>
            )}
            {!sound && (
              <Tooltip content={fullscreen}>
                <button
                  ref={expand}
                  type="button"
                  className="transport-btn"
                  aria-label={fullscreen}
                  onClick={() => enlarge(!full)}
                >
                  {full ? <Minimize2 /> : <Maximize2 />}
                </button>
              </Tooltip>
            )}
          </div>
        )}
        {error && !props.onError && (
          <small className="transport-alert" role="alert">
            {w("Prévia indisponível", "Preview unavailable", "Vista previa no disponible")}
          </small>
        )}
      </div>
    </div>
  );
}
