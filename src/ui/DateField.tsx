import React, { useRef, useState } from "react";
import * as Popover from "@radix-ui/react-popover";
import { CalendarDays, Clock3, ChevronLeft, ChevronRight, Minus, Plus } from "lucide-react";
import {
  DateKind,
  DateLang,
  clockText,
  dateText,
  dayCaption,
  dayPlaceholder,
  isClock,
  localSlot,
  moveMonth,
  parseDay,
  readTypedDay,
  typedDay,
} from "./localDate";
import { Tooltip } from "./Tooltip";
import "./date-field.css";

type Props = {
  w: (p: string, e: string, s: string) => string;
  kind?: DateKind;
  value: string;
  set: (value: string) => void;
  label?: string;
  allowClear?: boolean;
};
export function DateField({ w, kind = "datetime", value, set, label, allowClear = true }: Props) {
  const [open, change] = useState(false);
  const [day, choose] = useState(""),
    [typed, type] = useState(""),
    [hour, time] = useState("");
  const [month, display] = useState(() => new Date());
  const grid = useRef<HTMLDivElement>(null);
  const [narrow, setNarrow] = useState(false);
  // A trigger in the middle of a small screen leaves less than one calendar
  // above or below it. Anchor the sheet to the visible bottom edge instead.
  const edge = useRef({
    getBoundingClientRect() {
      const v = window.visualViewport;
      return new DOMRect(
        (v?.offsetLeft ?? 0) + (v?.width ?? innerWidth) / 2,
        (v?.offsetTop ?? 0) + (v?.height ?? innerHeight) - 8,
        0,
        0,
      );
    },
  });
  const hasDate = kind !== "time",
    hasTime = kind !== "date";
  const zone = Intl.DateTimeFormat().resolvedOptions().timeZone;
  const locale = w("pt-BR", "en-US", "es-ES");
  const lang = w("pt", "en", "es") as DateLang;
  const title =
    label ?? (hasTime ? w("Horário local", "Local time", "Hora local") : w("Data", "Date", "Fecha"));
  const chosen = parseDay(day);
  const slot = localSlot(day, hour);
  const valid =
    kind === "datetime" ? !!slot && +slot.value > Date.now() : hasDate ? !!chosen : isClock(hour);
  const today = dateText(new Date());
  const current = kind === "time" ? undefined : parseDay(value.slice(0, 10));
  // "21 de dez. às 14:05", "Dec 21 at 14:05", "21 dic a las 14:05"
  const caption = current
    ? hasTime && isClock(value.slice(11, 16))
      ? dayCaption(current, locale) + w(" às ", " at ", " a las ") + value.slice(11, 16)
      : dayCaption(current, locale)
    : value || [hasDate ? dayPlaceholder(lang) : "", hasTime ? "hh:mm" : ""].join(" ").trim();
  // Empty, the field shows the format, never its own label again; the screen
  // reader hears the label and the value.
  const empty = !current && !value;
  function select(d: Date) {
    choose(dateText(d));
    type(typedDay(dateText(d), lang));
    display(d);
  }
  function toggle(next: boolean) {
    if (next) {
      setNarrow(window.matchMedia("(pointer:coarse), (max-width: 760px)").matches);
      const soon = new Date(Date.now() + 3600000);
      select(current ?? soon);
      const t = value.slice(-5);
      time(isClock(t) ? t : clockText(soon));
    }
    change(next);
  }
  function apply() {
    if (!valid) return;
    set(kind === "time" ? hour : kind === "date" ? day : day + "T" + hour);
    change(false);
  }
  function step(n: number) {
    const t = new Date("2000-01-01T" + (isClock(hour) ? hour : "00:00") + "Z");
    t.setUTCMinutes(t.getUTCMinutes() + n);
    time(t.toISOString().slice(11, 16));
  }
  function focusDay(d: Date) {
    select(d);
    requestAnimationFrame(() =>
      grid.current?.querySelector<HTMLButtonElement>('button[tabindex="0"]')?.focus(),
    );
  }
  const first = new Date(month.getFullYear(), month.getMonth(), 1, 12);
  const dayOne = 1 - first.getDay();
  const selected =
    chosen && chosen.getMonth() === month.getMonth() && chosen.getFullYear() === month.getFullYear()
      ? day
      : dateText(first);
  const next = (n: number) => display(moveMonth(month, n));
  return (
    <Popover.Root open={open} onOpenChange={toggle}>
      {narrow && <Popover.Anchor virtualRef={edge} />}
      <Tooltip content={empty ? undefined : caption}>
        <Popover.Trigger asChild>
          <button
            data-calendar={kind}
            type="button"
            className="bd-calendar-toggle"
            aria-label={title + ", " + (empty ? w("vazio", "empty", "vacío") : caption)}
          >
            {hasDate ? <CalendarDays size={15} /> : <Clock3 size={15} />}
            <span data-empty={empty || undefined}>{caption}</span>
          </button>
        </Popover.Trigger>
      </Tooltip>
      <Popover.Portal>
        <Popover.Content
          className="op-panel bd-calendar"
          side={narrow ? "top" : hasDate ? "right" : "bottom"}
          sideOffset={narrow ? 0 : 6}
          collisionPadding={8}
          aria-label={title}
          onClick={(e) => e.stopPropagation()}
          onOpenAutoFocus={(e) => {
            if (hasDate) {
              e.preventDefault();
              grid.current?.querySelector<HTMLButtonElement>('button[tabindex="0"]')?.focus();
            }
          }}
          onKeyDown={(e) => {
            if (e.key === "Enter" && e.target instanceof HTMLInputElement) {
              e.preventDefault();
              apply();
            }
            e.stopPropagation();
          }}
        >
          <div className="bd-clock-row">
            <strong>{title}</strong>
            <small>{zone}</small>
          </div>
          {hasDate && (
            <>
              <div className="bd-clock-row">
                <button
                  type="button"
                  aria-label={w("Mês anterior", "Previous month", "Mes anterior")}
                  onClick={() => next(-1)}
                >
                  <ChevronLeft size={16} />
                </button>
                <strong aria-live="polite">
                  {month.toLocaleDateString(locale, { month: "long", year: "numeric" })}
                </strong>
                <button
                  type="button"
                  aria-label={w("Próximo mês", "Next month", "Mes siguiente")}
                  onClick={() => next(1)}
                >
                  <ChevronRight size={16} />
                </button>
              </div>
              <div
                className="bd-days"
                ref={grid}
                role="group"
                aria-label={w("Calendário", "Calendar", "Calendario")}
              >
                {Array.from({ length: 7 }, (_, i) => (
                  <small key={i}>
                    {new Date(2023, 0, i + 1).toLocaleDateString(locale, { weekday: "short" }).slice(0, 2)}
                  </small>
                ))}
                {Array.from({ length: 42 }, (_, i) => {
                  const d = new Date(first);
                  d.setDate(dayOne + i);
                  const s = dateText(d);
                  return (
                    <button
                      type="button"
                      key={s}
                      aria-pressed={s === day}
                      tabIndex={s === selected ? 0 : -1}
                      aria-current={s === today ? "date" : undefined}
                      data-outside={d.getMonth() !== month.getMonth()}
                      aria-label={d.toLocaleDateString(locale, { dateStyle: "full" })}
                      onClick={() => select(d)}
                      onKeyDown={(e) => {
                        const shift: Record<string, number> = {
                          ArrowRight: 1,
                          ArrowLeft: -1,
                          ArrowUp: -7,
                          ArrowDown: 7,
                          Home: -d.getDay(),
                          End: 6 - d.getDay(),
                        };
                        if (e.key === "PageUp" || e.key === "PageDown") {
                          e.preventDefault();
                          focusDay(moveMonth(d, (e.key === "PageUp" ? -1 : 1) * (e.shiftKey ? 12 : 1)));
                          return;
                        }
                        if (e.key in shift) {
                          e.preventDefault();
                          const v = new Date(d);
                          v.setDate(d.getDate() + shift[e.key]);
                          focusDay(v);
                        }
                      }}
                    >
                      {d.getDate()}
                    </button>
                  );
                })}
              </div>
              <div className="bd-clock-row">
                <input
                  className="bd-date-value"
                  aria-label={w("Data", "Date", "Fecha")}
                  value={typed}
                  maxLength={10}
                  inputMode="numeric"
                  autoComplete="off"
                  spellCheck={false}
                  placeholder={dayPlaceholder(lang)}
                  onChange={(e) => {
                    const text = e.target.value;
                    type(text);
                    const iso = readTypedDay(text, lang);
                    choose(iso ?? "");
                    const d = iso ? parseDay(iso) : undefined;
                    if (d) display(d);
                  }}
                />
                <button type="button" onClick={() => select(new Date())}>
                  {w("Hoje", "Today", "Hoy")}
                </button>
              </div>
            </>
          )}
          {hasTime && (
            <div className="bd-clock-row">
              <button
                type="button"
                aria-label={w("Menos 5 minutos", "Subtract 5 minutes", "Restar 5 minutos")}
                onClick={() => step(-5)}
              >
                <Minus size={15} />
              </button>
              <input
                className="bd-time-value"
                value={hour}
                maxLength={5}
                inputMode="numeric"
                autoComplete="off"
                spellCheck={false}
                aria-label={w("Hora", "Time", "Hora")}
                placeholder="hh:mm"
                onChange={(e) => time(e.target.value)}
                onKeyDown={(e) => {
                  if (["ArrowUp", "ArrowDown"].includes(e.key)) {
                    e.preventDefault();
                    step((e.key === "ArrowUp" ? 1 : -1) * (e.shiftKey ? 60 : 1));
                  }
                }}
              />
              <button
                type="button"
                aria-label={w("Mais 5 minutos", "Add 5 minutes", "Sumar 5 minutos")}
                onClick={() => step(5)}
              >
                <Plus size={15} />
              </button>
            </div>
          )}
          {!valid && (
            <small role="status">
              {slot && kind === "datetime"
                ? w("Escolha um horário futuro.", "Choose a future time.", "Elige una hora futura.")
                : w(
                    "Confira a data e a hora local.",
                    "Check the date and local time.",
                    "Revisa la fecha y la hora local.",
                  )}
            </small>
          )}
          {kind === "datetime" && slot?.repeat && (
            <small>
              {w(
                "Hora repetida. Será usada a primeira ocorrência.",
                "Repeated time. Using the earlier occurrence.",
                "Hora repetida. Se usará la primera.",
              )}
            </small>
          )}
          <div className="bd-clock-row">
            {value && allowClear && (
              <button
                type="button"
                onClick={() => {
                  set("");
                  change(false);
                }}
              >
                {w("Limpar", "Clear", "Limpiar")}
              </button>
            )}
            <Popover.Close asChild>
              <button type="button">{w("Cancelar", "Cancel", "Cancelar")}</button>
            </Popover.Close>
            <button type="button" className="bd-apply" disabled={!valid} onClick={apply}>
              {w("Aplicar", "Apply", "Aplicar")}
            </button>
          </div>
        </Popover.Content>
      </Popover.Portal>
    </Popover.Root>
  );
}
