import React from "react";
import { Files } from "lucide-react";
import { Disclosure } from "./Disclosure";
import "./output-summary.css";

export type OutputInfo = {
  name: string;
  format: string;
  seconds?: number;
  limit?: number;
  kbps?: number;
  codec?: string;
  extras: string[];
  artwork?: boolean;
  mute: boolean;
};

const NBSP = "\u00A0";

export function OutputSummary({
  outputs,
  w,
}: {
  outputs: OutputInfo[];
  w: (pt: string, en: string, es: string) => string;
}) {
  if (!outputs.length) return null;
  // Decimals in the app language; sizes in base 1000 (MB), with a non-breaking space before units.
  const separator = w(",", ".", ",");
  const decimal = (n: number) => String(Number(n.toFixed(2))).replace(".", separator);
  return (
    <Disclosure
      className="output-summary"
      summary={
        <>
          <Files size={13} aria-hidden="true" />
          {w("Conferir saídas", "Review outputs", "Revisar salidas")}
          <span className="ui-section-count">· {outputs.length}</span>
        </>
      }
    >
      <ol>
        {outputs.map((item, i) => (
          <li key={i}>
            <span>{item.name}</span>
            <small>
              {[
                item.limit ? "MP4" : item.format,
                item.codec?.toUpperCase(),
                item.artwork ? w("Capa", "Cover", "Portada") : "",
                item.mute ? w("Sem som", "Muted", "Sin sonido") : "",
                item.seconds != null ? "≈" + NBSP + decimal(item.seconds) + NBSP + "s" : "",
                item.limit ? "≤" + NBSP + decimal(item.limit / 1e6) + NBSP + "MB" : "",
                item.kbps != null ? "≈" + NBSP + item.kbps + NBSP + "kbps" : "",
                ...item.extras,
              ]
                .filter(Boolean)
                .join(" · ")}
            </small>
          </li>
        ))}
      </ol>
    </Disclosure>
  );
}
