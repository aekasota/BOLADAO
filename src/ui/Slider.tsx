import * as SliderPrimitive from "@radix-ui/react-slider";
import "./controls.css";

/**
 * The app's only slider (Radix), on its own so the phone page can use it without
 * Primitives.tsx, which pulls the desktop stores and Tauri. The Transport's range inputs follow
 * the same drawing.
 *
 * `ariaLabel` is required: every thumb is a `role="slider"` that needs a name. A range with two
 * thumbs can name each one with `thumbLabels` ("Início", "Fim").
 */
export function Slider({
  value,
  min,
  max,
  step = 1,
  onValueChange,
  ariaLabel,
  thumbLabels,
  disabled,
}: {
  value: number[];
  min: number;
  max: number;
  step?: number;
  onValueChange: (val: number[]) => void;
  ariaLabel: string;
  thumbLabels?: string[];
  disabled?: boolean;
}) {
  return (
    <SliderPrimitive.Root
      className="ui-slider"
      value={value}
      min={min}
      max={max}
      step={step}
      disabled={disabled}
      onValueChange={onValueChange}
      aria-label={ariaLabel}
    >
      <SliderPrimitive.Track className="ui-slider-track">
        <SliderPrimitive.Range className="ui-slider-range" />
      </SliderPrimitive.Track>
      {value.map((_, i) => (
        <SliderPrimitive.Thumb key={i} className="ui-slider-thumb" aria-label={thumbLabels?.[i] ?? ariaLabel} />
      ))}
    </SliderPrimitive.Root>
  );
}
