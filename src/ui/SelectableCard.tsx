import React from "react";
import "./controls.css";

type Props = {
  selected: boolean;
  onSelect(): void;
  children: React.ReactNode;
  /** Accessible name of the card. */
  label: string;
  disabled?: boolean;
  className?: string;
};

/**
 * A card that can be chosen (theme, preset). The 1 px border never changes width: selection
 * shows through the border color and the mark in the corner, which takes no layout space.
 */
export function SelectableCard({ selected, onSelect, children, label, disabled, className }: Props) {
  return (
    <button
      type="button"
      className={"ui-card" + (className ? " " + className : "")}
      aria-pressed={selected}
      aria-label={label}
      disabled={disabled}
      onClick={onSelect}
    >
      {children}
      <span className="ui-card-mark" aria-hidden="true">
        <svg viewBox="0 0 12 12" fill="none">
          <path
            d="M2.5 6.2 5 8.6l4.6-5.2"
            stroke="currentColor"
            strokeWidth="1.8"
            strokeLinecap="round"
            strokeLinejoin="round"
          />
        </svg>
      </span>
    </button>
  );
}
