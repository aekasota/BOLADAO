import { useEffect, useState, useRef } from "react";
import { ChevronDown, Check } from "lucide-react";
export function Picker({
  label,
  value,
  choices,
  change,
}: {
  label: string;
  value: string;
  /** [value, label, disabled]: a disabled choice stays listed, with its reason in the label. */
  choices: [string, string, boolean?][];
  change: (v: string) => void;
}) {
  const [opened, toggle] = useState(false);
  const root = useRef<HTMLDivElement>(null);
  const trigger = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    if (!opened) return;
    const outside = (e: PointerEvent) => {
      if (!root.current?.contains(e.target as Node)) toggle(false);
    };
    document.addEventListener("pointerdown", outside);
    root.current
      ?.querySelector<HTMLButtonElement>('[aria-selected="true"]')
      ?.focus({ preventScroll: true });
    return () => document.removeEventListener("pointerdown", outside);
  }, [opened]);
  return (
    <div
      className="phone-picker"
      ref={root}
      onBlur={(e) => {
        if (e.relatedTarget && !e.currentTarget.contains(e.relatedTarget)) toggle(false);
      }}
      onKeyDown={(e) => {
        if (e.key === "Escape") {
          toggle(false);
          trigger.current?.focus();
        }
        if (e.key === "ArrowUp" || e.key === "ArrowDown") {
          e.preventDefault();
          if (!opened) {
            toggle(true);
            return;
          }
          const options = Array.from(
            e.currentTarget.querySelectorAll<HTMLButtonElement>('[role="option"]'),
          );
          options[
            (options.indexOf(document.activeElement as HTMLButtonElement) +
              (e.key === "ArrowUp" ? -1 : 1) +
              options.length) %
              options.length
          ]?.focus();
        }
      }}
    >
      <button
        ref={trigger}
        aria-label={label + " · " + (choices.find(([k]) => k === value)?.[1] ?? value)}
        aria-haspopup="listbox"
        aria-expanded={opened}
        onClick={() => toggle(!opened)}
      >
        {choices.find(([k]) => k === value)?.[1] ?? value}
        <ChevronDown size={15} />
      </button>
      {opened && (
        <div role="listbox" aria-label={label}>
          {choices.map(([key, name, disabled]) => (
            <button
              role="option"
              aria-selected={key === value}
              aria-disabled={disabled || undefined}
              key={key}
              onClick={() => {
                if (disabled) return;
                change(key);
                toggle(false);
                trigger.current?.focus();
              }}
            >
              {name}
              {key === value && <Check size={14} />}
            </button>
          ))}
        </div>
      )}
    </div>
  );
}
