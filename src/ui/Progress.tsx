import type { CSSProperties } from "react";
import "./controls.css";

type Props = {
  /** 0..1; null = indeterminate (the stripes move, unless motion is reduced). */
  value: number | null;
  label: string;
  /** Rail height in px; 6 by default (cards and transfers). */
  height?: number;
  /** Waiting for the other side: the fill stays where it is, in --text-3. */
  paused?: boolean;
  className?: string;
};

/** Progress rail in place of `<progress>`, drawn like StripeProgress. */
export function Progress({ value, label, height, paused, className }: Props) {
  const known = value !== null && Number.isFinite(value);
  const pct = known ? Math.max(0, Math.min(1, value)) * 100 : 0;
  return (
    <div
      role="progressbar"
      aria-label={label}
      aria-valuemin={known ? 0 : undefined}
      aria-valuemax={known ? 100 : undefined}
      aria-valuenow={known ? Math.floor(pct) : undefined}
      className={"ui-progress" + (className ? " " + className : "")}
      data-state={known ? "determinate" : "indeterminate"}
      data-paused={paused || undefined}
      style={height ? { height } : undefined}
    >
      <div className="ui-progress-fill" />
      {/* The empty part slides over the fill by transform, never by width (no layout per frame).
          --p is for the Nostalgia theme, which shows whole blocks only. */}
      {known && <div className="ui-progress-rest" style={{ "--p": pct.toFixed(1) + "%", transform: "translateX(" + pct.toFixed(1) + "%)" } as CSSProperties} />}
    </div>
  );
}
