import React, { createContext, useContext, useEffect, useId, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import "./controls.css";

/** The app's tooltip delay, in ms. */
export const TOOLTIP_DELAY = 250;
/** Moving from one tooltip to the next within this time opens the next at once. */
const SKIP_DELAY = 300;
/** Distance from the trigger, and the margin kept from the window edges. */
const GAP = 6;
const EDGE = 8;

const Delay = createContext<number | null>(null);
/** When the last tooltip closed (shared by all, like a provider would). */
let lastClosed = 0;

type ProviderProps = { delayDuration?: number; children?: React.ReactNode };

/** Sets the delay for the tooltips inside; moving from one to the next opens it at once. */
export function TooltipProvider({ delayDuration = TOOLTIP_DELAY, children }: ProviderProps) {
  return <Delay.Provider value={delayDuration}>{children}</Delay.Provider>;
}

type AnyProps = Record<string, unknown>;

function setRef<T>(ref: unknown, value: T) {
  if (typeof ref === "function") ref(value);
  else if (ref && typeof ref === "object") (ref as { current: T }).current = value;
}

/** Passes the tooltip's handlers on to the child, chained after the child's own. */
function Trigger({ children, ref, ...slot }: AnyProps & { children: React.ReactElement; ref?: unknown }) {
  const own = children.props as AnyProps;
  const merged: AnyProps = { ...slot, ...own };
  for (const key of Object.keys(slot)) {
    const a = own[key],
      b = slot[key];
    if (/^on[A-Z]/.test(key) && typeof a === "function" && typeof b === "function") {
      merged[key] = (...args: unknown[]) => {
        (a as (...x: unknown[]) => void)(...args);
        (b as (...x: unknown[]) => void)(...args);
      };
    } else if (key === "aria-describedby" && a && b) {
      merged[key] = a + " " + b;
    }
  }
  const childRef = own.ref;
  merged.ref = (node: unknown) => {
    setRef(ref, node);
    setRef(childRef, node);
  };
  return React.cloneElement(children, merged);
}

type Side = "top" | "bottom" | "left" | "right";
type Props = {
  content: React.ReactNode;
  side?: Side;
  children: React.ReactElement;
};

const OPPOSITE: Record<Side, Side> = { top: "bottom", bottom: "top", left: "right", right: "left" };

/** The tip, on `side` of the trigger, flipped when it does not fit there, kept 8 px inside. */
function Tip({ anchor, side, id, children }: { anchor: HTMLElement; side: Side; id: string; children: React.ReactNode }) {
  const ref = useRef<HTMLDivElement>(null);
  const [place, setPlace] = useState<{ left: number; top: number; side: Side } | null>(null);
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    const r = anchor.getBoundingClientRect();
    const w = el.offsetWidth,
      h = el.offsetHeight,
      vw = window.innerWidth,
      vh = window.innerHeight;
    const fits: Record<Side, boolean> = {
      top: r.top - GAP - h >= EDGE,
      bottom: r.bottom + GAP + h <= vh - EDGE,
      left: r.left - GAP - w >= EDGE,
      right: r.right + GAP + w <= vw - EDGE,
    };
    const s = fits[side] || !fits[OPPOSITE[side]] ? side : OPPOSITE[side];
    const left = s === "left" ? r.left - GAP - w : s === "right" ? r.right + GAP : r.left + r.width / 2 - w / 2;
    const top = s === "top" ? r.top - GAP - h : s === "bottom" ? r.bottom + GAP : r.top + r.height / 2 - h / 2;
    setPlace({
      left: Math.round(Math.min(Math.max(left, EDGE), vw - EDGE - w)),
      top: Math.round(Math.min(Math.max(top, EDGE), vh - EDGE - h)),
      side: s,
    });
  }, [anchor, side, children]);
  return createPortal(
    <div
      ref={ref}
      id={id}
      role="tooltip"
      className="ui-tooltip"
      data-side={place?.side ?? side}
      style={{ position: "fixed", left: place?.left ?? 0, top: place?.top ?? 0, visibility: place ? undefined : "hidden" }}
    >
      {children}
    </div>,
    document.body,
  );
}

/**
 * The app's tooltip, in place of every `title=`. Opens on hover after the delay (at once when
 * another closed less than 300 ms ago) and on keyboard focus, never on touch; closes on leave,
 * blur, press, Escape, a scroll of its list and when the window loses focus. While open, the
 * trigger is `aria-describedby` the tip. Empty `content` renders the child alone. The child must
 * take a ref (a DOM element or a component that passes `ref` on); a disabled button gets no
 * pointer events, so wrap it.
 *
 * Closed, it is one component and a few handlers on the child: a Queue row has five tooltips,
 * and the Radix tree (Root, Popper, Trigger, Portal, Presence) was most of the cost of mounting
 * a list.
 */
export function Tooltip({ content, side = "top", children }: Props) {
  const delay = useContext(Delay) ?? TOOLTIP_DELAY;
  const [open, setOpen] = useState(false);
  const anchor = useRef<HTMLElement | null>(null);
  const timer = useRef<number | undefined>(undefined);
  const pressed = useRef(false);
  const openRef = useRef(false);
  openRef.current = open;
  const id = useId();

  useEffect(() => () => window.clearTimeout(timer.current), []);
  useEffect(() => {
    if (!open) return;
    const key = (e: KeyboardEvent) => {
      if (e.key === "Escape") hide();
    };
    const scroll = (e: Event) => {
      if (e.target instanceof Node && anchor.current && e.target.contains(anchor.current)) hide();
    };
    document.addEventListener("keydown", key, true);
    window.addEventListener("scroll", scroll, { capture: true, passive: true });
    window.addEventListener("blur", hide);
    // The tip is placed once, against the trigger: a new window size closes it.
    window.addEventListener("resize", hide);
    return () => {
      document.removeEventListener("keydown", key, true);
      window.removeEventListener("scroll", scroll, { capture: true });
      window.removeEventListener("blur", hide);
      window.removeEventListener("resize", hide);
    };
  }, [open]);

  if (content === undefined || content === null || content === false || content === "") return children;

  function show(now: boolean) {
    window.clearTimeout(timer.current);
    if (now || performance.now() - lastClosed < SKIP_DELAY) setOpen(true);
    else timer.current = window.setTimeout(() => setOpen(true), delay);
  }
  function hide() {
    window.clearTimeout(timer.current);
    if (openRef.current) lastClosed = performance.now();
    setOpen(false);
  }

  return (
    <>
      <Trigger
        ref={(node: HTMLElement | null) => {
          anchor.current = node;
        }}
        aria-describedby={open ? id : undefined}
        onPointerEnter={(e: React.PointerEvent) => {
          if (e.pointerType !== "touch") show(false);
        }}
        onPointerLeave={hide}
        onPointerDown={() => {
          pressed.current = true;
          hide();
        }}
        onFocus={(e: React.FocusEvent<HTMLElement>) => {
          // Keyboard focus only: a click, or focus given back by a closing menu after a click,
          // does not pop the tip.
          let keyboard = true;
          try {
            keyboard = e.currentTarget.matches(":focus-visible");
          } catch {
            // Engines without :focus-visible keep the keyboard behaviour.
          }
          if (!pressed.current && keyboard) show(true);
        }}
        onBlur={() => {
          pressed.current = false;
          hide();
        }}
      >
        {children}
      </Trigger>
      {open && anchor.current && (
        <Tip anchor={anchor.current} side={side} id={id}>
          {content}
        </Tip>
      )}
    </>
  );
}

/** `Tooltip.Provider` keeps working where the app already uses it. */
Tooltip.Provider = TooltipProvider;

/** Shortcut hint inside a tooltip: `<>Play<TooltipKey>Space</TooltipKey></>`. */
export function TooltipKey({ children }: { children: React.ReactNode }) {
  return <kbd className="ui-tooltip-key">{children}</kbd>;
}
