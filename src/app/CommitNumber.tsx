import React, { useRef, useState } from "react";
import { NumberField } from "../ui/Primitives";

type Props = {
  value: number | null;
  /** Called once, when the field is left or with Enter, with the value already clamped. */
  commit(v: number): void;
  /** The typed number was out of range and became `v`. */
  onAdjust?(v: number): void;
  min?: number;
  max?: number;
  step?: number;
  unit?: string;
  label: string;
  disabled?: boolean;
  /** "sm" in a dense row, as in NumberField. */
  size?: "sm";
};

const typedNumber = (text: string) => Number(text.trim().replace(/^\u2212/, "-").replace(",", "."));

/**
 * NumberField for a value that is saved, not previewed: typing only changes the field, and the
 * value is written once when the field is left or Enter is pressed (no write per keystroke).
 */
export function CommitNumber({ value, commit, onAdjust, ...field }: Props) {
  const [draft, setDraft] = useState<number | null>(null);
  // NumberField reports the clamped value in its own blur, before this wrapper's blur runs.
  const latest = useRef<number | null>(null);
  const typed = useRef("");
  const write = () => {
    const next = latest.current;
    if (next === null) return;
    const raw = typedNumber(typed.current);
    if (typed.current && Number.isFinite(raw) && raw !== next) onAdjust?.(next);
    if (next !== value) commit(next);
  };
  return (
    <span
      className="commit-number"
      onInput={(e) => (typed.current = (e.target as HTMLInputElement).value)}
      onBlur={() => {
        write();
        latest.current = null;
        typed.current = "";
        setDraft(null);
      }}
      onKeyDown={(e) => {
        if (e.key === "Enter") write();
      }}
    >
      <NumberField
        {...field}
        value={draft ?? value}
        onChange={(v) => {
          latest.current = v;
          setDraft(v);
        }}
      />
    </span>
  );
}
