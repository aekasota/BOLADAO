import "./controls.css";

/** Options to lay out: each once, with `value` included even when it is not among them. */
export function stableOptions(options: string[], value: string): string[] {
  const all = [...new Set(options)];
  return all.includes(value) ? all : [...all, value];
}

/**
 * A label that switches between texts ("Selecionar"/"Cancelar") inside the width of the widest
 * one, so the control around it never changes size. All options share one grid cell; only the
 * current one is visible and read by screen readers.
 */
export function StableLabel({ options, value }: { options: string[]; value: string }) {
  return (
    <span className="ui-stable">
      {stableOptions(options, value).map((o) => (
        <span key={o} aria-hidden={o === value ? undefined : true}>
          {o}
        </span>
      ))}
    </span>
  );
}
