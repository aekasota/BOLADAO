import React, { useId, useState } from "react";
import "./controls.css";

type Props = {
  /** Text of the header. Must not contain buttons or links: the whole header is one button. */
  summary: React.ReactNode;
  children: React.ReactNode;
  defaultOpen?: boolean;
  open?: boolean;
  onOpenChange?(v: boolean): void;
  className?: string;
};

/**
 * Collapsible section in place of `<details>`, with the app's chevron. The content stays mounted
 * while closed (like `<details>`), so its state survives. `data-state="open"|"closed"` on the root
 * replaces `details[open]` in CSS.
 */
export function Disclosure({ summary, children, defaultOpen = false, open, onOpenChange, className }: Props) {
  const [own, setOwn] = useState(defaultOpen);
  const isOpen = open ?? own;
  const id = useId();
  return (
    <div className={"ui-disclosure" + (className ? " " + className : "")} data-state={isOpen ? "open" : "closed"}>
      <button
        type="button"
        id={id + "summary"}
        className="ui-disclosure-summary"
        aria-expanded={isOpen}
        aria-controls={id}
        onClick={() => {
          if (open === undefined) setOwn(!isOpen);
          onOpenChange?.(!isOpen);
        }}
      >
        <span className="ui-disclosure-text">{summary}</span>
        <svg className="ui-disclosure-chevron" viewBox="0 0 16 16" fill="none" aria-hidden="true">
          <path
            d="m4 6 4 4 4-4"
            stroke="currentColor"
            strokeWidth="1.6"
            strokeLinecap="round"
            strokeLinejoin="round"
          />
        </svg>
      </button>
      <div id={id} className="ui-disclosure-body" role="region" aria-labelledby={id + "summary"} hidden={!isOpen}>
        {children}
      </div>
    </div>
  );
}
