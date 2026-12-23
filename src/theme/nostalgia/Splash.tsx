import { useEffect, useState } from "react";

const HOLD_MS = 1500;
const FADE_MS = 250;
const HELD_KEYS = new Set(["Control", "Shift", "Alt", "AltGraph", "Meta"]);

/** The start-up screen: black, the name, three blue blocks running. A click or a key ends it. */
export function Splash({ onEnd }: { onEnd: () => void }) {
  const [leaving, leave] = useState(false);

  useEffect(() => {
    const fade = setTimeout(() => leave(true), HOLD_MS);
    const end = setTimeout(onEnd, HOLD_MS + FADE_MS);
    const key = (e: KeyboardEvent) => {
      // The key that skips does nothing else in the window behind; Ctrl + V and the like still arrive.
      if (!HELD_KEYS.has(e.key)) {
        e.preventDefault();
        e.stopPropagation();
      }
      onEnd();
    };
    window.addEventListener("keydown", key, true);
    return () => {
      clearTimeout(fade);
      clearTimeout(end);
      window.removeEventListener("keydown", key, true);
    };
  }, [onEnd]);

  return (
    <div className="nos-boot" data-leaving={leaving || undefined} aria-hidden="true" onPointerDown={onEnd}>
      <div className="nos-boot-body">
        <svg className="nos-boot-logo" viewBox="0 0 440 214" width="440" height="214">
          <defs>
            <radialGradient id="nos-boot-red" cx="0.36" cy="0.26" r="0.85">
              <stop offset="0" stopColor="#ff7d6b" />
              <stop offset="0.38" stopColor="#f0202f" />
              <stop offset="0.78" stopColor="#b00717" />
              <stop offset="1" stopColor="#6d0210" />
            </radialGradient>
            <linearGradient id="nos-boot-rim" x1="0.2" y1="0" x2="0.8" y2="1">
              <stop offset="0" stopColor="#ffffff" />
              <stop offset="0.5" stopColor="#e6e1d3" />
              <stop offset="1" stopColor="#8f8a7a" />
            </linearGradient>
            <linearGradient id="nos-boot-shine" x1="0" y1="0" x2="0" y2="1">
              <stop offset="0" stopColor="#fff" stopOpacity="0.85" />
              <stop offset="1" stopColor="#fff" stopOpacity="0.04" />
            </linearGradient>
            <linearGradient id="nos-boot-word" x1="0" y1="0" x2="0" y2="1">
              <stop offset="0.35" stopColor="#ffffff" />
              <stop offset="1" stopColor="#c3cbdc" />
            </linearGradient>
            <clipPath id="nos-boot-ball">
              <circle cx="128" cy="128" r="104" />
            </clipPath>
          </defs>
          <g transform="translate(273 -4) scale(0.39)">
            <circle cx="128" cy="128" r="118" fill="url(#nos-boot-rim)" />
            <circle cx="128" cy="128" r="105" fill="#4a0410" />
            <g clipPath="url(#nos-boot-ball)">
              <rect width="256" height="256" fill="url(#nos-boot-red)" />
              <g fill="#17060a">
                <path d="M68 20C52 62 58 84 92 81c34-3 70-4 71-33l-4-28-22 0c14 30 12 41-14 42-24 0-46 10-44-14 0-10 4-18 8-28z" />
                <path d="M79 116c-2-24 30-34 70-34 26 0 26 26 38 50 10 20 28 34 46 50l-8 16c-26-20-46-42-56-66-8-20-8-36-26-36-22 0-46 4-44 20 4 24 62 54 104 84l-10 14C142 186 82 156 79 116z" />
                <path d="M18 116c30-6 42 2 58 20 30 32 66 52 102 84l-18 14c-30-28-66-54-92-80-14-14-26-16-50-10z" />
                <path d="M26 164c20 26 46 42 82 68l-30 2c-26-14-44-30-54-52z" />
                <path d="M236 68c-34 2-54 22-48 48 6 24 26 36 50 44v-16c-18-8-32-18-34-34-2-14 12-26 32-28z" />
                <path d="M236 92c-14 0-22 10-18 20 4 8 10 12 20 12zM176 34l34 24c-14 4-24-2-34-24z" />
              </g>
              <path d="M34 112C38 60 78 28 128 28s90 32 94 84c-30-26-62-34-94-34s-64 8-94 34z" fill="url(#nos-boot-shine)" />
            </g>
          </g>
          <text x="220" y="184" textAnchor="middle" fill="url(#nos-boot-word)">
            BOLADÃO
          </text>
        </svg>
        <div className="nos-boot-bar">
          <span>
            <i />
            <i />
            <i />
          </span>
        </div>
      </div>
      <b>@aekasota</b>
    </div>
  );
}
