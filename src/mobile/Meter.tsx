// The page's progress bar: the striped meter from phone.css, never the native <progress>.
// A failure is solid --warn with at least 12% shown, as the desktop StripeProgress.
export function Meter({ value, label, failed = false }: { value: number; label: string; failed?: boolean }) {
  return (
    <div
      className="meter"
      data-failed={failed || undefined}
      role="progressbar"
      aria-label={label}
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={value}
    >
      <div style={{ width: (failed ? Math.max(value, 12) : value) + "%" }} />
    </div>
  );
}
