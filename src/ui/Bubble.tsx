import React from "react";
import "./bubble.css";

type Props = {
  /** "in" = from the phone (left), "out" = from the computer (right). */
  side: "in" | "out";
  /** Message text; kept as typed (line breaks preserved) and selectable. */
  children: React.ReactNode;
  /** Time shown inside the bubble, already formatted ("14:05"). */
  time: string;
  /** Machine-readable time for `<time dateTime>`. */
  dateTime?: string;
  /** Last bubble of a group: the corner by the tail gets a 4 px radius. */
  tail?: boolean;
  /** Not sent: the bubble dims; the failure line and the retry go below it. */
  failed?: boolean;
  className?: string;
};

/**
 * Text bubble of a phone conversation. Aligning it to its side and the space
 * between bubbles belong to the conversation; the bubble keeps the same box in every state.
 */
export function Bubble({ side, children, time, dateTime, tail, failed, className }: Props) {
  return (
    <div
      className={"ui-bubble" + (className ? " " + className : "")}
      data-side={side}
      data-tail={tail || undefined}
      data-failed={failed || undefined}
    >
      <span className="ui-bubble-text">
        {children}
        {/* Reserves the time's width at the end of the last line, so the text never runs under it */}
        <span className="ui-bubble-spacer" aria-hidden="true">
          {time}
        </span>
      </span>
      <time className="ui-bubble-time" dateTime={dateTime}>
        {time}
      </time>
    </div>
  );
}
