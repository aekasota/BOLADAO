import React, { useEffect, useLayoutEffect, useRef, useState } from "react";
import { motion } from "motion/react";
import * as PopoverPrimitive from "@radix-ui/react-popover";
import { Globe, FolderOpen } from "./icons";
import { getBrandSvgPath } from "../lib/format";
import { JobState, ThemeId } from "../lib/ipc";
import { useSettingsStore } from "../stores/settingsStore";
import { useReduceMotion } from "../app/motion";
import { getT } from "../i18n";
import { Tooltip } from "./Tooltip";
import { middlePath } from "./middlePath";
import "./controls.css";

// Own controls. The phone page imports them from their own files, because this
// one depends on the desktop stores.
export { Tooltip, TooltipProvider, TooltipKey, TOOLTIP_DELAY } from "./Tooltip";
export { Checkbox } from "./Checkbox";
export { NumberField } from "./NumberField";
export { TimeField } from "./TimeField";
export { Disclosure } from "./Disclosure";
export { Progress } from "./Progress";
export { StableLabel } from "./StableLabel";
export { SelectableCard } from "./SelectableCard";
export { Bubble } from "./Bubble";
// One slider for the whole app, in its own file so the phone page can use it too.
export { Slider } from "./Slider";

export const SPRING_UI = { type: "spring" as const, stiffness: 420, damping: 34 };
export const SPRING_PANEL = { type: "spring" as const, stiffness: 300, damping: 30 };

// Every action and selection control uses the same type: the label never changes metrics
// between states.
const ACTION_TYPE: React.CSSProperties = {
  fontFamily: "var(--font-sans)",
  fontWeight: "var(--fw-action)",
  fontStretch: "var(--stretch-action)",
};

interface ButtonProps extends React.ButtonHTMLAttributes<HTMLButtonElement> {
  variant?: "primary" | "secondary" | "ghost" | "warn";
  size?: "sm" | "md" | "lg";
}

export const Button: React.FC<ButtonProps> = ({
  variant = "secondary",
  size = "md",
  style,
  children,
  disabled,
  className,
  ...rest
}) => {
  const heights = { sm: 28, md: 36, lg: 44 };
  const paddings = { sm: "0 10px", md: "0 14px", lg: "0 20px" };
  const fontSizes = { sm: "var(--fs-sm)", md: "var(--fs-md)", lg: "var(--fs-base)" };

  // Colors come from --ui-btn-* (controls.css), so hover can change them while `style`
  // still overrides any of them.
  return (
    <button
      disabled={disabled}
      className={"ui-btn" + (className ? " " + className : "")}
      data-variant={variant}
      style={{
        height: heights[size],
        padding: paddings[size],
        fontSize: fontSizes[size],
        ...ACTION_TYPE,
        borderRadius: 8,
        display: "inline-flex",
        alignItems: "center",
        justifyContent: "center",
        gap: 6,
        cursor: disabled ? "not-allowed" : "pointer",
        opacity: disabled ? 0.45 : 1,
        whiteSpace: "nowrap",
        background: "var(--ui-btn-bg)",
        color: "var(--ui-btn-fg)",
        border: "1px solid var(--ui-btn-line)",
        transition:
          "background-color var(--dur-micro) var(--ease-out), border-color var(--dur-micro) var(--ease-out), color var(--dur-micro) var(--ease-out)",
        ...style,
      }}
      {...rest}
    >
      {children}
    </button>
  );
};

interface ChipProps extends React.ButtonHTMLAttributes<HTMLButtonElement> {
  active?: boolean;
  accentDot?: string;
}

export const Chip: React.FC<ChipProps> = ({ active, accentDot, children, style, className, ...rest }) => (
  <button
    type="button"
    className={"ui-chip" + (className ? " " + className : "")}
    data-active={active ? "true" : undefined}
    aria-pressed={active === undefined ? undefined : active}
    style={{
      height: 30,
      padding: "0 12px",
      borderRadius: "var(--radius-pill)",
      border: active ? "1px solid var(--accent)" : "1px solid var(--ui-chip-line)",
      background: active ? "var(--accent)" : "var(--surface-2)",
      color: active ? "var(--on-accent)" : "var(--text)",
      fontSize: "var(--fs-sm)",
      ...ACTION_TYPE,
      display: "inline-flex",
      alignItems: "center",
      gap: 6,
      cursor: rest.disabled ? "not-allowed" : "pointer",
      opacity: rest.disabled ? 0.45 : 1,
      whiteSpace: "nowrap",
      transition: "border-color var(--dur-micro) var(--ease-out)",
      ...style,
    }}
    {...rest}
  >
    {accentDot && (
      <span
        style={{
          width: 7,
          height: 7,
          borderRadius: "50%",
          background: active ? "var(--on-accent)" : accentDot,
          flexShrink: 0,
        }}
      />
    )}
    {children}
  </button>
);

/** Exclusive choice between a few values: a radio group with arrow keys and roving focus. */
export function Segmented<T extends string>({
  id,
  options,
  value,
  onChange,
  label,
  disabled,
}: {
  id: string;
  options: { value: T; label: React.ReactNode }[];
  value: T;
  onChange: (v: T) => void;
  /** Accessible name of the group. */
  label?: string;
  /** Off like the other controls (dimmed, no choice); the caller says why next to it. */
  disabled?: boolean;
}) {
  const reduceMotion = useReduceMotion();
  const current = options.findIndex((o) => o.value === value);
  return (
    <div
      role="radiogroup"
      className="ui-seg"
      aria-label={label}
      aria-disabled={disabled || undefined}
      onKeyDown={(e) => {
        const keys: Record<string, number> = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 };
        const move = keys[e.key];
        if (disabled || !move || !options.length) return;
        e.preventDefault();
        const next = (Math.max(0, current) + move + options.length) % options.length;
        onChange(options[next].value);
        e.currentTarget.querySelectorAll<HTMLButtonElement>("[role=radio]")[next]?.focus();
      }}
      style={{
        display: "inline-flex",
        background: "var(--surface-2)",
        border: "1px solid var(--line)",
        borderRadius: 8,
        padding: 3,
        gap: 2,
        opacity: disabled ? 0.45 : 1,
      }}
    >
      {options.map((opt, i) => {
        const selected = opt.value === value;
        return (
          <button
            key={opt.value}
            role="radio"
            aria-checked={selected}
            tabIndex={selected || (current < 0 && i === 0) ? 0 : -1}
            type="button"
            className="ui-seg-option"
            disabled={disabled}
            onClick={() => onChange(opt.value)}
            style={{
              position: "relative",
              // 28 px tall; an option wider than a narrow column wraps its text and grows.
              minHeight: 28,
              padding: "4px 12px",
              border: "none",
              borderRadius: 6,
              background: "transparent",
              color: selected ? "var(--on-accent)" : "var(--ui-seg-fg)",
              fontSize: "var(--fs-md)",
              ...ACTION_TYPE,
              transition: "color var(--dur-micro) var(--ease-out)",
              cursor: disabled ? "not-allowed" : "pointer",
              zIndex: 1,
              display: "inline-flex",
              alignItems: "center",
              gap: 6,
            }}
          >
            {selected && (
              <motion.span
                layoutId={`seg-${id}`}
                transition={reduceMotion ? { duration: 0 } : SPRING_UI}
                style={{
                  position: "absolute",
                  inset: 0,
                  borderRadius: 6,
                  background: "var(--accent)",
                  zIndex: -1,
                }}
              />
            )}
            {opt.label}
          </button>
        );
      })}
    </div>
  );
}

export const Toggle: React.FC<{
  checked: boolean;
  onChange: (next: boolean) => void;
  label?: string;
  disabled?: boolean;
}> = ({ checked, onChange, label, disabled }) => (
  <label
    style={{
      display: "inline-flex",
      alignItems: "center",
      gap: 8,
      cursor: disabled ? "not-allowed" : "pointer",
      opacity: disabled ? 0.45 : 1,
      fontSize: "var(--fs-md)",
      color: "var(--text)",
    }}
  >
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      disabled={disabled}
      onClick={() => !disabled && onChange(!checked)}
      style={{
        width: 36,
        height: 20,
        borderRadius: 999,
        padding: 2,
        border: checked ? "1px solid var(--accent)" : "1px solid var(--line)",
        background: checked ? "var(--accent)" : "var(--surface-2)",
        display: "flex",
        alignItems: "center",
        justifyContent: checked ? "flex-end" : "flex-start",
        cursor: disabled ? "not-allowed" : "pointer",
      }}
    >
      <span
        style={{
          width: 14,
          height: 14,
          borderRadius: "50%",
          background: checked ? "var(--on-accent)" : "var(--text-2)",
        }}
      />
    </button>
    {label && <span>{label}</span>}
  </label>
);

/**
 * Op-Art Diagonal Striped Progress Bar:
 * Stripes shift smoothly with velocity proportional to `speedBps`, freeze when paused, and turn amber (`--warn`) on failure!
 */
/** Horizontal period of the 16 px stripes at −45°, which is also the background tile (22.6 px). */
const STRIPE_PERIOD = 16 * Math.SQRT2;

export const StripeProgress: React.FC<{
  pct: number;
  state: JobState;
  speedBps: number;
  height?: number;
}> = ({ pct, state, speedBps, height = 10 }) => {
  const fillRef = useRef<HTMLDivElement | null>(null);
  // Read by the loop, so a new speed does not restart it on every progress event.
  const speedRef = useRef(speedBps);
  speedRef.current = speedBps;
  const reduceMotion = useReduceMotion();

  const isFailed = state === "failed";
  const isPaused = state === "paused" || state === "canceled";
  const isMoving =
    !reduceMotion &&
    (state === "downloading" || state === "postprocessing" || state === "workshop");

  useEffect(() => {
    if (!isMoving) return;
    let raf = 0;
    let offset = 0;
    let prev = performance.now();

    const tick = (now: number) => {
      const dt = Math.min(0.05, (now - prev) / 1000);
      prev = now;
      const mbs = speedRef.current / (1024 * 1024);
      const pxPerSec = state === "downloading" ? 18 + Math.log1p(mbs) * 28 : 24;
      offset = (offset + pxPerSec * dt) % STRIPE_PERIOD;
      if (fillRef.current) {
        fillRef.current.style.backgroundPosition = `${offset.toFixed(1)}px 0px`;
      }
      raf = requestAnimationFrame(tick);
    };
    raf = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(raf);
  }, [isMoving, state]);

  const clampedPct = Math.max(0, Math.min(100, (isFailed ? Math.max(pct, 0.12) : pct) * 100));

  // Color and stripes go in separate properties: the `background` shorthand would reset
  // `backgroundSize` on every update that switches between a solid fill and the stripes.
  const fillColor = isFailed
    ? "var(--warn)"
    : state === "done"
    ? "var(--ok)"
    : isPaused
    ? "var(--text-3)"
    : "transparent";
  const fillStripes =
    isFailed || state === "done" || isPaused
      ? "none"
      : `repeating-linear-gradient(
        -45deg,
        var(--stripe-fg) 0px,
        var(--stripe-fg) 9px,
        var(--stripe-bg) 9px,
        var(--stripe-bg) 16px
      )`;

  return (
    <div
      style={{
        width: "100%",
        height,
        borderRadius: 999,
        background: "var(--surface-2)",
        border: "1px solid var(--line)",
        overflow: "hidden",
        position: "relative",
      }}
    >
      <div
        ref={fillRef}
        style={{
          width: "100%",
          height: "100%",
          backgroundColor: fillColor,
          backgroundImage: fillStripes,
          backgroundSize: "22.6px 22.6px",
        }}
      />
      {/* The empty part slides over the fill: a transform runs on the compositor, while a
          width transition laid out the whole row on every frame of a running download. */}
      <div
        aria-hidden="true"
        style={{
          // Read by the Nostalgia theme, which shows whole blocks only.
          "--p": `${clampedPct.toFixed(1)}%`,
          position: "absolute",
          inset: 0,
          background: "var(--surface-2)",
          transform: `translateX(${clampedPct.toFixed(1)}%)`,
          transition: "transform 160ms linear",
        } as React.CSSProperties}
      />
    </div>
  );
};

// Monochrome marks follow the theme's text color: a fixed light or dark tone would vanish into
// the background of one of the themes (X's cream on Papel, for instance).
const MONOCHROME_BRANDS = new Set(["x"]);

// Light themes: a brand color too pale for the paper background (TikTok cyan, Kick green) is
// darkened, keeping its hue, until the mark reaches 3:1 against the darkest Papel surface, the
// WCAG minimum for meaningful graphics.
const LIGHT_THEMES = new Set<ThemeId>(["papel", "nostalgia"]);
const MAX_LUMINANCE_ON_PAPER = 0.197; // 3:1 against #DFD8CA (relative luminance ~0.691)
const legibleColors = new Map<string, string>();

function relativeLuminance(r: number, g: number, b: number): number {
  const channel = (c: number) => {
    const v = c / 255;
    return v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4;
  };
  return 0.2126 * channel(r) + 0.7152 * channel(g) + 0.0722 * channel(b);
}

function legibleOnPaper(hex: string): string {
  const cached = legibleColors.get(hex);
  if (cached) return cached;
  const m = /^#([0-9a-f]{6})$/i.exec(hex);
  if (!m) return hex;
  const [r, g, b] = [0, 2, 4].map((i) => parseInt(m[1].slice(i, i + 2), 16));
  let f = 1;
  while (f > 0.05 && relativeLuminance(r * f, g * f, b * f) > MAX_LUMINANCE_ON_PAPER) f -= 0.025;
  const out = f === 1 ? hex : `rgb(${Math.round(r * f)}, ${Math.round(g * f)}, ${Math.round(b * f)})`;
  legibleColors.set(hex, out);
  return out;
}

export const PlatformIcon: React.FC<{
  slug: string;
  color?: string;
  size?: number;
}> = ({ slug, color = "currentColor", size = 15 }) => {
  const theme = useSettingsStore((s) => s.settings.theme);
  const path = getBrandSvgPath(slug);
  const fill = MONOCHROME_BRANDS.has(slug)
    ? "var(--text)"
    : LIGHT_THEMES.has(theme)
    ? legibleOnPaper(color)
    : color;
  if (!path) {
    return <Globe size={size} color={fill} />;
  }
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill={fill}
      aria-hidden="true"
      style={{ flexShrink: 0 }}
    >
      <path d={path} />
    </svg>
  );
};

let measure: CanvasRenderingContext2D | null | undefined;
/** Width of a text in a font, on one shared canvas. */
function textWidth(text: string, font: string): number {
  if (measure === undefined) measure = document.createElement("canvas").getContext("2d");
  if (!measure) return 0;
  measure.font = font;
  return measure.measureText(text).width;
}

/** A path cut in the middle to its box, keeping the last folder and the name. */
function PathText({ path }: { path: string }) {
  const ref = useRef<HTMLSpanElement>(null);
  const [shown, setShown] = useState(path);
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    let live = true;
    const fit = () => {
      if (!live) return;
      const css = getComputedStyle(el);
      const font = css.font || css.fontWeight + " " + css.fontSize + " " + css.fontFamily;
      const room = el.clientWidth - 1;
      setShown(room > 0 ? middlePath(path, (t) => textWidth(t, font) <= room) : path);
    };
    fit();
    const sizes = new ResizeObserver(fit);
    sizes.observe(el);
    // The width changes once the local font has loaded.
    void document.fonts?.ready.then(fit);
    return () => {
      live = false;
      sizes.disconnect();
    };
  }, [path]);
  return (
    <span
      ref={ref}
      className="font-mono-num"
      style={{ overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap", flex: 1, minWidth: 0 }}
    >
      {shown}
    </span>
  );
}

export const PathPreview: React.FC<{
  path: string;
  onClick?: () => void;
}> = ({ path, onClick }) => (
  <Tooltip content={path}>
    <button
      type="button"
      className="ui-path"
      data-static={onClick ? undefined : ""}
      aria-label={onClick ? getT().primitives.pickFolder + ": " + path : path}
      onClick={onClick}
    >
      <FolderOpen size={14} style={{ flexShrink: 0, color: "var(--accent-text)" }} />
      <PathText path={path} />
      {onClick && (
        <span
          style={{ color: "var(--text)", fontSize: "var(--fs-xs)", fontWeight: "var(--fw-action)", flexShrink: 0 }}
        >
          {getT().primitives.change}
        </span>
      )}
    </button>
  </Tooltip>
);

export const Kbd: React.FC<{ children: React.ReactNode }> = ({ children }) => (
  <kbd
    className="font-mono-num"
    style={{
      display: "inline-flex",
      alignItems: "center",
      padding: "1px 5px",
      fontSize: "var(--fs-xs)",
      borderRadius: 4,
      background: "var(--surface-2)",
      border: "1px solid var(--line)",
      color: "var(--text-2)",
    }}
  >
    {children}
  </kbd>
);

export const Popover = PopoverPrimitive;
