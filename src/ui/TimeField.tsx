import React, { useState } from "react";
import { clockTime, isClockDraft, parseClock, stepClock } from "./clock";
import { decimalSeparator } from "./NumberField";
import { useSpin } from "../theme/nostalgia/spin";
import "./controls.css";

/**
 * Value to write when the field is left or Enter is pressed; undefined = write nothing.
 * Untouched text never rewrites the value (12,345678 s shown as "0:12,35" stays 12,345678 s),
 * unless the value is outside the limits; typed text is clamped to them.
 */
export function commitTime(
  draft: string,
  value: number | null,
  min: number,
  max: number,
  separator: string,
): number | null | undefined {
  const clamp = (t: number) => Math.min(max, Math.max(min, t));
  const untouched = draft === (value === null ? "" : clockTime(value, 2, separator));
  if (untouched) return value !== null && clamp(value) !== value ? clamp(value) : undefined;
  const t = parseClock(draft);
  if (t === undefined) return undefined;
  return t === null ? null : clamp(t);
}

type Props = {
  /** Seconds; null = empty. */
  value: number | null;
  onChange(v: number | null): void;
  min?: number;
  max?: number;
  /** Accessible name. The visible label stays with the screen. */
  label: string;
  /** "sm" for a dense row (32/8), like NumberField; a form field is 36/12. */
  size?: "sm";
  placeholder?: string;
  disabled?: boolean;
  className?: string;
  id?: string;
};

/**
 * Time field of the editors: shows and reads "1:05,25" (h:mm:ss,cc or m:ss,cc, the language's
 * separator); plain seconds ("65,25") and pasted times work too. Up/Down move 0,01 s, Shift
 * 1 s; Home/End go to the limits. The value is written when the field is left or on Enter
 * (clamped to the limits), so a half-typed time never reaches the cut. Same box as NumberField.
 */
export function TimeField({ value, onChange, min = 0, max, label, size, placeholder, disabled, className, id }: Props) {
  const [draft, setDraft] = useState<string | null>(null);
  const separator = decimalSeparator();
  const limit = max ?? Infinity;
  const show = (v: number | null) => (v === null ? "" : clockTime(v, 2, separator));
  const shown = draft ?? show(value);
  const parsed = draft === null ? value : parseClock(draft);
  const invalid =
    draft !== null && draft.trim() !== "" && (parsed === undefined || (parsed !== null && (parsed < min || parsed > limit)));

  function emit(next: number | null) {
    if (next !== value) onChange(next);
  }
  /** Writes the typed time; returns what the field holds afterwards. */
  function commit(): number | null {
    if (draft === null) return value;
    const next = commitTime(draft, value, min, limit, separator);
    if (next === undefined) return value;
    emit(next);
    return next;
  }
  function stepBy(dir: 1 | -1, big: boolean) {
    const typed = draft === null ? undefined : parseClock(draft);
    const next = stepClock(typed === undefined ? value : typed, dir, big, min, limit);
    emit(next);
    setDraft(show(next));
  }
  const { spin, press } = useSpin(stepBy, disabled);

  return (
    <div
      className={"ui-number ui-time" + (className ? " " + className : "")}
      data-size={size}
      data-spin={spin}
      data-invalid={invalid || undefined}
      data-disabled={disabled || undefined}
      data-empty={shown === "" || undefined}
      onMouseDown={(e) => {
        const input = e.currentTarget.querySelector("input");
        if (input && e.target !== input) {
          e.preventDefault();
          input.focus();
        }
        press(e);
      }}
    >
      <input
        id={id}
        type="text"
        role="spinbutton"
        autoComplete="off"
        autoCorrect="off"
        autoCapitalize="off"
        spellCheck={false}
        enterKeyHint="done"
        aria-label={label}
        aria-valuenow={typeof parsed === "number" ? parsed : undefined}
        aria-valuemin={min}
        aria-valuemax={max}
        aria-valuetext={typeof parsed === "number" ? clockTime(parsed, 2, separator) : undefined}
        aria-invalid={invalid || undefined}
        placeholder={placeholder}
        disabled={disabled}
        value={shown}
        onFocus={() => setDraft(show(value))}
        onBlur={() => {
          commit();
          setDraft(null);
        }}
        onChange={(e) => {
          const text = e.currentTarget.value;
          if (isClockDraft(text)) setDraft(text);
        }}
        onPaste={(e) => {
          // A pasted time replaces the field when it reads as one ("00:01:05.250", "65.25 s").
          const t = parseClock(e.clipboardData.getData("text"));
          if (typeof t === "number") {
            e.preventDefault();
            setDraft(show(t));
          }
        }}
        onKeyDown={(e) => {
          if (e.nativeEvent.isComposing) return;
          if (e.key === "ArrowUp" || e.key === "ArrowDown") {
            e.preventDefault();
            stepBy(e.key === "ArrowUp" ? 1 : -1, e.shiftKey);
          } else if ((e.key === "Home") || (e.key === "End" && max !== undefined)) {
            e.preventDefault();
            const next = e.key === "Home" ? min : limit;
            emit(next);
            setDraft(show(next));
          } else if (e.key === "Enter") {
            setDraft(show(commit()));
          } else if (e.key === "Escape" && draft !== null && draft !== show(value)) {
            e.preventDefault();
            e.stopPropagation();
            setDraft(show(value));
          }
        }}
      />
    </div>
  );
}
