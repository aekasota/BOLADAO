import { Maximize2, Minimize2 } from "../../ui/icons";
import { Tooltip } from "../../ui/Tooltip";
import { usePhone } from "./context";

/** Expands the panel to the large size and back (the choice is remembered). */
export function SizeToggle() {
  const { t, large, toggleSize } = usePhone();
  if (!toggleSize) return null;
  const label = large ? t("shrink") : t("expand");
  return (
    <Tooltip content={label}>
      <button type="button" className="phone-icon phone-icon-28" aria-label={label} aria-pressed={!!large} onClick={toggleSize}>
        {large ? <Minimize2 size={14} aria-hidden /> : <Maximize2 size={14} aria-hidden />}
      </button>
    </Tooltip>
  );
}
