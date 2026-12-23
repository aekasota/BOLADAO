import React, { useState } from "react";
import { useSpin } from "../theme/nostalgia/spin";
import "./controls.css";

/** Decimal separator of the app language (`<html lang>`): comma in PT and ES, point in EN. */
export function decimalSeparator(lang = typeof document === "undefined" ? "" : document.documentElement.lang): string {
  return lang.toLowerCase().startsWith("en") ? "." : ",";
}

function decimalsOf(n: number | undefined): number {
  if (n === undefined || !Number.isFinite(n)) return 0;
  const text = String(n);
  const e = /e-(\d+)$/.exec(text);
  if (e) return Number(e[1]);
  const dot = text.indexOf(".");
  return dot < 0 ? 0 : text.length - dot - 1;
}

/** Decimal places kept by a field: those of its step and of its minimum. */
export function fieldPrecision(step = 1, min?: number): number {
  return Math.min(10, Math.max(decimalsOf(step), decimalsOf(min)));
}

/** Text the user may be in the middle of typing. Accepts both separators and both minus signs. */
export function isDraft(text: string, allowNegative: boolean): boolean {
  return (allowNegative ? /^[-\u2212]?\d*([.,]\d*)?$/ : /^\d*([.,]\d*)?$/).test(text);
}

/** Number typed in the field. `null` = empty, `undefined` = not a number yet ("-", ","). */
export function parseNumber(text: string): number | null | undefined {
  const t = text.trim().replace(/^\u2212/, "-");
  if (!t) return null;
  if (!/^-?(\d+([.,]\d*)?|[.,]\d+)$/.test(t)) return undefined;
  const n = Number(t.replace(",", "."));
  return Number.isFinite(n) ? n : undefined;
}

export function clampNumber(n: number, min?: number, max?: number): number {
  if (min !== undefined && n < min) return min;
  if (max !== undefined && n > max) return max;
  return n;
}

function round(n: number, precision: number): number {
  const f = 10 ** precision;
  return Math.round(n * f) / f;
}

/** Value after a key press: `dir` ±1, `factor` 1 for the arrows and 10 with Shift or PageUp/Down. */
export function stepNumber(
  value: number | null,
  dir: 1 | -1,
  { min, max, step = 1, factor = 1 }: { min?: number; max?: number; step?: number; factor?: number },
): number {
  const precision = fieldPrecision(step, min);
  const base = value ?? (dir > 0 ? (min ?? 0) - step * factor : (max ?? min ?? 0) + step * factor);
  return round(clampNumber(base + dir * step * factor, min, max), precision);
}

/** Value written when the field is left: clamped and rounded to the field's precision. */
export function commitNumber(
  text: string,
  { min, max, step = 1 }: { min?: number; max?: number; step?: number },
): number | null | undefined {
  const n = parseNumber(text);
  if (n === null || n === undefined) return n;
  return round(clampNumber(n, min, max), fieldPrecision(step, min));
}

/** Text shown for a value: no trailing zeros, the language's separator and a true minus (−14). */
export function formatNumber(value: number | null, precision: number, separator = decimalSeparator()): string {
  if (value === null || !Number.isFinite(value)) return "";
  return String(round(value, precision)).replace(".", separator).replace(/^-/, "\u2212");
}

type Props = {
  value: number | null;
  onChange(v: number | null): void;
  min?: number;
  max?: number;
  step?: number;
  unit?: string;
  /** Accessible name. The visible label stays with the screen. */
  label: string;
  /** What an empty field means ("Original", "Auto"). The unit hides while the field is empty. */
  placeholder?: string;
  /** "sm" for a dense row (32/8); a form field is 36/12. */
  size?: "sm";
  disabled?: boolean;
  className?: string;
  id?: string;
};

/**
 * Numeric field without the browser's arrows. Up/Down change by `step`, Shift or PageUp/PageDown
 * by 10 × step, Home/End go to the limits. The wheel never changes it. A valid number in range
 * is reported while typing; leaving the field (or Enter) clamps and rounds; Escape restores.
 */
export function NumberField({
  value,
  onChange,
  min,
  max,
  step = 1,
  unit,
  label,
  placeholder,
  size,
  disabled,
  className,
  id,
}: Props) {
  const [draft, setDraft] = useState<string | null>(null);
  const precision = fieldPrecision(step, min);
  const separator = decimalSeparator();
  const shown = draft ?? formatNumber(value, precision, separator);
  const parsed = draft === null ? value : parseNumber(draft);
  // Out of range while typing. Unfinished text ("-", ",") is not flagged: leaving the field restores it.
  const invalid = typeof parsed === "number" && parsed !== clampNumber(parsed, min, max);
  const allowNegative = min === undefined || min < 0;

  function emit(next: number | null) {
    if (next !== value) onChange(next);
  }
  /** Writes the typed value; returns what the field holds afterwards. */
  function commit(): number | null {
    if (draft === null) return value;
    const next = commitNumber(draft, { min, max, step });
    if (next === undefined) return value;
    emit(next);
    return next;
  }
  function stepBy(dir: 1 | -1, factor: number) {
    const typed = draft === null ? undefined : parseNumber(draft);
    const next = stepNumber(typed === undefined ? value : typed, dir, { min, max, step, factor });
    emit(next);
    setDraft(formatNumber(next, precision, separator));
  }
  const { spin, press } = useSpin((dir, fast) => stepBy(dir, fast ? 10 : 1), disabled);

  return (
    <div
      className={"ui-number" + (className ? " " + className : "")}
      data-invalid={invalid || undefined}
      data-disabled={disabled || undefined}
      data-empty={shown === "" || undefined}
      data-size={size}
      data-spin={spin}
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
        inputMode={precision > 0 || allowNegative ? "decimal" : "numeric"}
        enterKeyHint="done"
        autoComplete="off"
        autoCorrect="off"
        autoCapitalize="off"
        spellCheck={false}
        aria-label={label}
        aria-valuenow={typeof parsed === "number" ? parsed : undefined}
        aria-valuemin={min}
        aria-valuemax={max}
        aria-valuetext={shown ? shown + (unit ? " " + unit : "") : undefined}
        aria-invalid={invalid || undefined}
        placeholder={placeholder}
        disabled={disabled}
        value={shown}
        onFocus={() => setDraft(formatNumber(value, precision, separator))}
        onBlur={() => {
          commit();
          setDraft(null);
        }}
        onChange={(e) => {
          const text = e.currentTarget.value;
          if (!isDraft(text, allowNegative)) return;
          setDraft(text);
          const n = parseNumber(text);
          if (typeof n === "number" && n === clampNumber(n, min, max)) emit(n);
        }}
        onKeyDown={(e) => {
          if (e.nativeEvent.isComposing) return;
          const factor = e.shiftKey ? 10 : 1;
          if (e.key === "ArrowUp" || e.key === "ArrowDown") {
            e.preventDefault();
            stepBy(e.key === "ArrowUp" ? 1 : -1, factor);
          } else if (e.key === "PageUp" || e.key === "PageDown") {
            e.preventDefault();
            stepBy(e.key === "PageUp" ? 1 : -1, 10);
          } else if ((e.key === "Home" && min !== undefined) || (e.key === "End" && max !== undefined)) {
            e.preventDefault();
            const next = e.key === "Home" ? min! : max!;
            emit(next);
            setDraft(formatNumber(next, precision, separator));
          } else if (e.key === "Enter") {
            setDraft(formatNumber(commit(), precision, separator));
          } else if (e.key === "Escape" && draft !== null && draft !== formatNumber(value, precision, separator)) {
            e.preventDefault();
            e.stopPropagation();
            setDraft(formatNumber(value, precision, separator));
          }
        }}
      />
      {unit && (
        <span className="ui-number-unit" aria-hidden="true">
          {unit}
        </span>
      )}
    </div>
  );
}
