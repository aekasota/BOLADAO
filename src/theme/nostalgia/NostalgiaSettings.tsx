import { useId, useRef } from "react";
import { useWords } from "../../i18n/words";
import { AlertCircle, FileImage } from "../../ui/icons";
import { Button, Toggle } from "../../ui/Primitives";
import { Tooltip } from "../../ui/Tooltip";
import { choosePicture, resetPicture, usePicture } from "./picture";
import { setSounds, useSounds } from "./sounds";
import { DesktopPicture } from "./Wallpaper";

/** The monitor of the display settings of the time, with the desktop picture on its screen. */
function Monitor() {
  return (
    <div className="nos-monitor" aria-hidden="true">
      <svg viewBox="0 0 184 158" width="184" height="158">
        <defs>
          <linearGradient id="nos-crt-case" x1="0" y1="0" x2="1" y2="1">
            <stop offset="0" stopColor="#fbfaf4" />
            <stop offset="0.45" stopColor="#e4e1d3" />
            <stop offset="1" stopColor="#b9b5a1" />
          </linearGradient>
          <linearGradient id="nos-crt-lip" x1="0" y1="0" x2="1" y2="1">
            <stop offset="0" stopColor="#8d8a78" />
            <stop offset="1" stopColor="#f6f4ea" />
          </linearGradient>
          <linearGradient id="nos-crt-neck" x1="0" x2="1">
            <stop offset="0" stopColor="#8f8b78" />
            <stop offset="0.35" stopColor="#d9d6c6" />
            <stop offset="1" stopColor="#9b9783" />
          </linearGradient>
          <linearGradient id="nos-crt-foot" x1="0" y1="0" x2="0" y2="1">
            <stop offset="0" stopColor="#f4f2e8" />
            <stop offset="1" stopColor="#b4b09b" />
          </linearGradient>
        </defs>
        <ellipse cx="92" cy="153" rx="52" ry="4.5" fill="#000" opacity="0.13" />
        <path d="M71 131h42l5 14H66z" fill="url(#nos-crt-neck)" stroke="#7d7a68" />
        <path d="M71 131h42l1.2 3.4H69.8z" fill="#000" opacity="0.22" />
        <path d="M58.5 143.5h67c5 0 9 3 9.500 8.500h-86c.5-5.500 4.500-8.500 9.500-8.500z" fill="url(#nos-crt-foot)" stroke="#7d7a68" />
        <rect x="8.500" y="1.500" width="167" height="131" rx="7" fill="url(#nos-crt-case)" stroke="#7d7a68" />
        <path d="M10 125.500V8.500a5.500 5.500 0 0 1 5.500-5.500h152a5.500 5.500 0 0 1 5.500 5" fill="none" stroke="#fff" opacity="0.9" />
        <rect x="16.500" y="9.500" width="151" height="108" rx="3" fill="#3a392f" stroke="url(#nos-crt-lip)" strokeWidth="2" />
        <rect x="152.500" y="123.500" width="7" height="4" rx="1" fill="#45dd3f" stroke="#5c7a46" />
        <path d="M140 124v3m-3-3v3m-3-3v3" stroke="#8d8a78" />
      </svg>
      <div className="nos-screen">
        <DesktopPicture />
      </div>
    </div>
  );
}

/** The theme's own options in Settings, Appearance. */
export function NostalgiaSettings() {
  const w = useWords();
  const { name, busy, error } = usePicture();
  const sounds = useSounds((s) => s.on);
  const file = useRef<HTMLInputElement>(null);
  const id = useId();

  return (
    <>
      <div className="settings-group nos-desktop" role="group" aria-labelledby={id}>
        <span className="settings-label" id={id}>
          {w("Papel de parede", "Desktop background", "Fondo de escritorio")}
        </span>
        <Monitor />
        <div className="nos-desktop-side">
          <div className="nos-desktop-name" aria-live="polite">
            <FileImage size={16} aria-hidden="true" />
            <Tooltip content={busy ? null : name}>
              <span>
                {busy
                  ? w("Preparando a imagem…", "Preparing the picture…", "Preparando la imagen…")
                  : (name ?? w("Colina (padrão)", "Hill (default)", "Colina (predeterminado)"))}
              </span>
            </Tooltip>
          </div>
          <div className="nos-desktop-actions">
            <Button size="sm" disabled={busy} onClick={() => file.current?.click()}>
              {w("Escolher foto…", "Choose photo…", "Elegir foto…")}
            </Button>
            <Button size="sm" disabled={busy || name === null} onClick={() => void resetPicture()}>
              {w("Usar o padrão", "Use default", "Usar el predeterminado")}
            </Button>
          </div>
          <input
            ref={file}
            type="file"
            accept="image/*"
            hidden
            onChange={(e) => {
              const chosen = e.target.files?.[0];
              // Emptied, so the same file can be chosen again.
              e.target.value = "";
              if (chosen) void choosePicture(chosen);
            }}
          />
          {error ? (
            <p className="nos-desktop-error" role="alert">
              <AlertCircle size={16} aria-hidden="true" />
              <span>
                {error === "invalid"
                  ? w(
                      "Este arquivo não abriu como imagem. Escolha uma foto em JPG, PNG, WebP, BMP ou GIF.",
                      "This file did not open as a picture. Choose a JPG, PNG, WebP, BMP or GIF photo.",
                      "Este archivo no se abrió como imagen. Elige una foto en JPG, PNG, WebP, BMP o GIF.",
                    )
                  : w(
                      "Não foi possível guardar a foto neste computador. O papel de parede continua o mesmo.",
                      "The photo could not be saved on this computer. The background stays the same.",
                      "No se pudo guardar la foto en este equipo. El fondo sigue siendo el mismo.",
                    )}
              </span>
            </p>
          ) : (
            <small>
              {w(
                "A foto fica guardada só neste computador.",
                "The photo is kept only on this computer.",
                "La foto se guarda solo en este equipo.",
              )}
            </small>
          )}
        </div>
      </div>

      <div className="settings-group nos-sounds" role="group" aria-label={w("Sons", "Sounds", "Sonidos")}>
        <span className="settings-label" aria-hidden="true">
          {w("Sons", "Sounds", "Sonidos")}
        </span>
        <Toggle
          checked={sounds}
          onChange={setSounds}
          label={w("Tocar os sons do tema", "Play the theme's sounds", "Reproducir los sonidos del tema")}
        />
        <small>
          {w(
            "Na abertura, nos menus e quando um download termina ou falha. No Modo Jogo, nenhum som toca.",
            "On opening, in the menus and when a download finishes or fails. Nothing plays in Game Mode.",
            "Al abrir, en los menús y cuando una descarga termina o falla. En el Modo Juego no suena nada.",
          )}
        </small>
      </div>
    </>
  );
}
