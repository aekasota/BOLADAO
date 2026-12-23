import React from "react";
import "./controls.css";

export type CheckState = boolean | "mixed";

/** The value a click produces: a mixed box becomes checked, like the native control. */
export function nextChecked(checked: CheckState): boolean {
  return checked !== true;
}

type Props = {
  checked: CheckState;
  onCheckedChange(v: boolean): void;
  /** Visible text beside the box. Without it, pass `aria-label`. */
  label?: string;
  disabled?: boolean;
  "aria-label"?: string;
  className?: string;
  id?: string;
};

/** The app's checkbox. The box keeps its size in every state; only fill and mark change. */
export function Checkbox({ checked, onCheckedChange, label, disabled, className, id, ...aria }: Props) {
  return (
    <button
      type="button"
      role="checkbox"
      id={id}
      className={"ui-check" + (className ? " " + className : "")}
      aria-checked={checked === "mixed" ? "mixed" : checked}
      aria-label={aria["aria-label"]}
      disabled={disabled}
      onClick={(e) => {
        e.stopPropagation();
        onCheckedChange(nextChecked(checked));
      }}
    >
      <span className="ui-check-box" aria-hidden="true">
        <svg className="ui-check-tick" viewBox="0 0 12 12" fill="none">
          <path
            d="M2.5 6.2 5 8.6l4.6-5.2"
            stroke="currentColor"
            strokeWidth="1.8"
            strokeLinecap="round"
            strokeLinejoin="round"
          />
        </svg>
        <svg className="ui-check-dash" viewBox="0 0 12 12" fill="none">
          <path d="M3 6h6" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" />
        </svg>
      </span>
      {label && <span className="ui-check-label">{label}</span>}
    </button>
  );
}
