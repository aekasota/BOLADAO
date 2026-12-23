import { useLayoutEffect, useRef, useState } from "react";
import { useLang } from "../../i18n";
import { christmasAvailable } from "./availability";
import { onMoment } from "./bus";
import {
  BLANK,
  ERASE_FRAMES,
  ERASE_MS,
  STROKE_FILL,
  WRITE_FRAMES,
  WRITTEN,
  GREETING,
  GREETING_HEIGHT,
  MARKS,
  WRITE_AT_MS,
  greetingSpot,
  writing,
  writingTotal,
  type Lang,
} from "./greeting";
import { useLeaving, useSystemReducedMotion } from "./motion";

type Props = {
  /** The theme is on (the date is checked here too). */
  enabled: boolean;
  /** The app's "Reduce motion" setting. The system preference is read here as well. */
  reduceMotion: boolean;
};

/**
 * "Feliz Natal" in the status bar, between the divider and the author's
 * signature, like a signed card. Hand-drawn monoline paths in the app's language; it writes itself
 * at the opening and on the Christmas chime, then stays still at no cost. Hidden when the bar has
 * no room for it, leaving the bar exactly as without the theme.
 */
export function Greeting({ enabled, reduceMotion }: Props) {
  const systemReduced = useSystemReducedMotion();
  const still = reduceMotion || systemReduced;
  const on = enabled && christmasAvailable(new Date());
  const { mounted, leaving } = useLeaving(on, still);
  const lang = useLang() as Lang;
  if (!mounted) return null;
  return <Lettering lang={GREETING[lang] ? lang : "pt"} still={still} leaving={leaving} />;
}

function Lettering({ lang, still, leaving }: { lang: Lang; still: boolean; leaving: boolean }) {
  const g = GREETING[lang];
  const ref = useRef<SVGSVGElement>(null);
  // Left edge in the bar, or null when there is no room: then nothing shows.
  const [spot, setSpot] = useState<number | null>(null);
  const stillRef = useRef(still);
  stillRef.current = still;
  const opened = useRef(false);

  // Out of the flow, in the free gap left of the chips: turning the theme on moves nothing.
  // Read where layout is already done (ResizeObserver) and when the summary's text changes.
  useLayoutEffect(() => {
    const svg = ref.current;
    const bar = svg?.closest("footer");
    if (!svg || !bar) return;
    const range = document.createRange();
    const measure = () => {
      const groups = Array.from(bar.children) as HTMLElement[];
      if (groups.length < 3) return;
      const summaryEl = groups[1];
      const chipsEl = groups[2];
      range.selectNodeContents(summaryEl);
      const text = range.getBoundingClientRect().width;
      setSpot(greetingSpot({ left: summaryEl.offsetLeft, width: summaryEl.clientWidth }, text, chipsEl.offsetLeft, g.width));
    };
    measure();
    const sizes = new ResizeObserver(measure);
    sizes.observe(bar);
    for (const child of Array.from(bar.children)) sizes.observe(child);
    // The summary's text changes without changing its box (it stretches): watch the text too.
    const texts = new MutationObserver(measure);
    if (bar.children[1]) texts.observe(bar.children[1], { characterData: true, childList: true, subtree: true });
    return () => {
      sizes.disconnect();
      texts.disconnect();
    };
  }, [g.width]);

  // Writing: at the opening (1.6 s after the theme starts) and again on the Christmas chime.
  // Before the first paint, so the greeting never flashes in full before it writes itself.
  useLayoutEffect(() => {
    const svg = ref.current;
    if (!svg) return;
    const paths = Array.from(svg.querySelectorAll("path"));
    let running: Animation[] = [];
    let timer: ReturnType<typeof setTimeout> | undefined;
    const stop = () => {
      running.forEach((a) => a.cancel());
      running = [];
      clearTimeout(timer);
    };
    const show = (state: typeof BLANK | typeof WRITTEN) =>
      paths.forEach((p) => {
        p.style.visibility = state.visibility;
        p.style.strokeDashoffset = state.strokeDashoffset;
      });
    const write = () => {
      stop();
      if (stillRef.current || typeof paths[0]?.animate !== "function") {
        show(WRITTEN);
        return;
      }
      const plan = writing(
        paths.map((p) => p.getTotalLength()),
        MARKS[lang],
      );
      // Every stroke waits hidden; each one appears only as its own pen stroke starts.
      show(BLANK);
      running = paths.map((p, i) =>
        p.animate(WRITE_FRAMES as unknown as Keyframe[], {
          delay: plan[i].delay,
          duration: plan[i].duration,
          easing: "linear",
          fill: STROKE_FILL,
        }),
      );
      // Once written it is a still drawing again, with nothing running.
      timer = setTimeout(() => {
        stop();
        show(WRITTEN);
      }, writingTotal(plan) + 50);
    };
    const erasedThenWritten = () => {
      stop();
      if (stillRef.current || typeof paths[0]?.animate !== "function") return;
      show(WRITTEN);
      const step = ERASE_MS / paths.length;
      // Backwards, last stroke first; each one is hidden again once it is gone.
      running = paths.map((p, i) =>
        p.animate(ERASE_FRAMES as unknown as Keyframe[], {
          delay: (paths.length - 1 - i) * step,
          duration: step,
          easing: "linear",
          fill: STROKE_FILL,
        }),
      );
      timer = setTimeout(write, ERASE_MS + 60);
    };
    // The first time it writes itself; after a language change it is simply there.
    if (opened.current || stillRef.current) show(WRITTEN);
    else {
      show(BLANK);
      timer = setTimeout(write, WRITE_AT_MS);
    }
    opened.current = true;
    const off = onMoment((m) => {
      if (m.kind === "opening") {
        stop();
        show(BLANK);
        timer = setTimeout(write, WRITE_AT_MS);
      } else if (m.rewrite) erasedThenWritten();
    });
    return () => {
      off();
      stop();
    };
  }, [lang]);

  return (
    <svg
      ref={ref}
      className="natal-greeting"
      data-leaving={leaving || undefined}
      role="img"
      aria-label={g.label}
      width={g.width}
      height={GREETING_HEIGHT}
      viewBox={`0 0 ${g.width} ${GREETING_HEIGHT}`}
      fill="none"
      style={spot === null ? { display: "none" } : { left: spot }}
    >
      {g.strokes.map((d, i) => (
        <path key={i} d={d} pathLength={1} />
      ))}
    </svg>
  );
}
