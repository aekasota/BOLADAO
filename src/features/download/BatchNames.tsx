import React, { useMemo } from "react";
import { PenLine } from "../../ui/icons";
import { Button, Disclosure } from "../../ui/Primitives";
import { Windowed } from "../../ui/Windowed";
import { useWords } from "../../i18n/words";

type Item = { index: number; title: string };

/** "Nomes em lote": one pattern with {n} and {title}, plus a name per item when needed. */
export const BatchNames = React.memo(function BatchNames({ items, names, pattern, setPattern, custom, setCustom, links }: {
  items: Item[];
  names: string[] | undefined;
  pattern: string;
  setPattern: (v: string) => void;
  custom: Record<number, string>;
  setCustom: (v: Record<number, string>) => void;
  /** Pasted links have no title yet, so only {n} applies. */
  links: boolean;
}) {
  const w = useWords();
  const position = useMemo(() => new Map(items.map((item, i) => [item.index, i])), [items]);
  return (
    <Disclosure
      className="dl-section schedule-inline dl-names"
      summary={
        <>
          <PenLine size={13} aria-hidden="true" />
          {w("Nomes em lote", "Batch names", "Nombres en lote")}
          {names && <span className="dl-section-count">· {names.length}</span>}
        </>
      }
    >
      <div className="st-line">
        <input
          spellCheck={false}
          maxLength={120}
          aria-label={w("Modelo de nome", "Naming pattern", "Patrón de nombre")}
          value={pattern}
          onChange={(e) => setPattern(e.target.value)}
          placeholder={links ? "Mix - {n}" : "{n} - {title}"}
        />
        <Button size="sm" variant="ghost" disabled={!pattern && !Object.keys(custom).length} onClick={() => { setPattern(""); setCustom({}); }}>
          {w("Restaurar", "Reset", "Restaurar")}
        </Button>
      </div>
      <small>
        {w("Sem extensão · {n} usa a posição original", "No extension · {n} uses the original position", "Sin extensión · {n} usa la posición original")}
        {links ? "" : " · {title}"}
      </small>
      {names && (
        <div className="dl-names-list">
          <Windowed items={items} estimate={42} rowKey={(e) => e.index}>
            {(item) => {
              const preview = names[position.get(item.index) ?? 0];
              const own = custom[item.index];
              return (
                <div className="st-line batch-name" key={item.index}>
                  <small>#{item.index}</small>
                  <input
                    spellCheck={false}
                    aria-label={"#" + item.index}
                    placeholder={preview}
                    maxLength={120}
                    value={own ?? ""}
                    onChange={(e) => {
                      const next = { ...custom };
                      if (e.target.value) next[item.index] = e.target.value;
                      else delete next[item.index];
                      setCustom(next);
                    }}
                  />
                  {own && own !== preview && <small className="sanitized-name">{preview}</small>}
                </div>
              );
            }}
          </Windowed>
        </div>
      )}
    </Disclosure>
  );
});
