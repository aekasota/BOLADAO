import type { Ref } from "react";
import { splitName } from "./model";

/**
 * A file name cut by the width it gets, never by a character count: the base takes the
 * ellipsis and the extension stays visible ("IMG_2026…festa.jpg"). The full name
 * goes in a Tooltip around it, which needs the `ref`.
 */
export function FileName({
  name,
  className = "phone-file-name",
  strong,
  ref,
  ...rest
}: {
  name: string;
  className?: string;
  strong?: boolean;
  ref?: Ref<HTMLElement>;
} & Record<`data-${string}` | `aria-${string}` | `on${string}`, unknown>) {
  const [base, ext] = splitName(name);
  const Tag = strong ? "strong" : "span";
  return (
    <Tag ref={ref as Ref<HTMLElement & HTMLSpanElement>} className={className} {...(rest as object)}>
      <span className="phone-file-base">{base}</span>
      {ext && <span className="phone-file-ext">{ext}</span>}
    </Tag>
  );
}
