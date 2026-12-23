// Reordering the waiting jobs by their handle. Pointer events, not the browser's drag and drop: the
// Tauri window takes every system drag on Windows and macOS, and the page never hears of it.
import React, { useCallback, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";

/** The row the pointer would land before: the first one whose middle is below it. Null is the end. */
export function dropBefore(rows: { id: string; top: number; height: number }[], y: number): string | null {
  return rows.find((r) => y < r.top + r.height / 2)?.id ?? null;
}

/** `ids` with `id` right before `before` (null: after the last waiting one). Null when nothing changes. */
export function moved(ids: string[], waiting: string[], id: string, before: string | null): string[] | null {
  if (before === id || !waiting.includes(id)) return null;
  const rest = ids.filter((x) => x !== id);
  const last = waiting.filter((x) => x !== id).pop();
  const at = before !== null ? rest.indexOf(before) : last !== undefined ? rest.indexOf(last) + 1 : -1;
  if (at < 0) return null;
  rest.splice(at, 0, id);
  return rest.every((x, i) => x === ids[i]) ? null : rest;
}

type Held = { id: string; title: string; x: number; y: number; pointer: number };
type Drop = (id: string, before: string | null) => void;

/** Close to the top or bottom of the list, it scrolls by itself. */
const EDGE = 48;

/**
 * `grab` goes on the handle's pointer down; `layer` is the title under the pointer and the line where
 * the job will land. Both are drawn over the page, so a long list can unmount the row being held.
 */
export function useReorder(scroller: React.RefObject<HTMLElement | null>, waiting: string[], drop: Drop) {
  const [held, setHeld] = useState<Held | null>(null);
  const grab = useCallback((id: string, title: string, e: React.PointerEvent) => {
    if (e.button !== 0 || !e.isPrimary) return;
    const { clientX: x, clientY: y, pointerId: pointer } = e;
    const stop = (other?: PointerEvent) => {
      if (other && other.pointerId !== pointer) return;
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", stop);
      window.removeEventListener("pointercancel", stop);
    };
    // A click with a shaky hand is still a click.
    const move = (m: PointerEvent) => {
      if (m.pointerId !== pointer || Math.hypot(m.clientX - x, m.clientY - y) < 4) return;
      stop();
      setHeld({ id, title, x: m.clientX, y: m.clientY, pointer });
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", stop);
    window.addEventListener("pointercancel", stop);
  }, []);
  const layer = held && <Layer held={held} scroller={scroller} waiting={waiting} drop={drop} end={() => setHeld(null)} />;
  return { grab, heldId: held?.id ?? null, layer };
}

const Layer: React.FC<{ held: Held; scroller: React.RefObject<HTMLElement | null>; waiting: string[]; drop: Drop; end(): void }> = (props) => {
  const { held } = props;
  const now = useRef(props);
  now.current = props;
  const veil = useRef<HTMLDivElement>(null);
  const tag = useRef<HTMLDivElement>(null);
  const line = useRef<HTMLDivElement>(null);

  useLayoutEffect(() => {
    const at = { x: held.x, y: held.y };
    let frame = 0;
    let before: string | null = held.id;

    const paint = () => {
      frame = requestAnimationFrame(paint);
      const { scroller, waiting } = now.current;
      const list = scroller.current;
      if (!list || !tag.current || !line.current) return;
      const box = list.getBoundingClientRect();
      const over = Math.min(0, at.y - box.top - EDGE) + Math.max(0, at.y - box.bottom + EDGE);
      if (over) list.scrollTop += Math.max(-16, Math.min(16, over / 3));

      const rows = Array.from(list.querySelectorAll<HTMLElement>("[data-job-row-id]"))
        .filter((el) => waiting.includes(el.dataset.jobRowId!))
        .map((el) => ({ id: el.dataset.jobRowId!, ...rect(el) }))
        .sort((a, b) => a.top - b.top);
      before = dropBefore(rows, at.y);

      tag.current.style.transform = `translate(${at.x + 14}px, ${at.y - 16}px)`;
      const next = rows.find((r) => r.id === before);
      const last = rows[rows.length - 1];
      const y = next ? next.top - 5 : last ? last.top + last.height + 3 : 0;
      const shown = moved(waiting, waiting, held.id, before) !== null && y >= box.top && y <= box.bottom - 2;
      line.current.style.opacity = shown ? "1" : "0";
      if (shown) {
        const { left, width } = next ?? last;
        line.current.style.transform = `translate(${left}px, ${y}px)`;
        line.current.style.width = `${width}px`;
      }
    };
    // Another finger on the screen neither moves nor drops it.
    const move = (e: PointerEvent) => {
      if (e.pointerId !== held.pointer) return;
      at.x = e.clientX;
      at.y = e.clientY;
    };
    const finish = (e: PointerEvent) => {
      if (e.pointerId !== held.pointer) return;
      now.current.drop(held.id, before);
      now.current.end();
    };
    const cancel = () => now.current.end();
    const lost = (e: PointerEvent) => {
      if (e.pointerId === held.pointer) cancel();
    };
    const key = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.preventDefault();
      e.stopPropagation();
      cancel();
    };
    const wheel = (e: WheelEvent) => now.current.scroller.current?.scrollBy({ top: e.deltaY });

    paint();
    const el = veil.current!;
    el.addEventListener("wheel", wheel, { passive: true });
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", finish);
    window.addEventListener("pointercancel", lost);
    window.addEventListener("blur", cancel);
    window.addEventListener("keydown", key, true);
    return () => {
      cancelAnimationFrame(frame);
      el.removeEventListener("wheel", wheel);
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", finish);
      window.removeEventListener("pointercancel", lost);
      window.removeEventListener("blur", cancel);
      window.removeEventListener("keydown", key, true);
    };
  }, [held]);

  return createPortal(
    // The veil keeps the rows from reacting to the pointer, and the release from counting as a click on one.
    <div ref={veil} className="queue-held" aria-hidden="true">
      <div ref={line} className="queue-held-line" />
      <div ref={tag} className="queue-held-tag">{held.title}</div>
    </div>,
    document.body,
  );
};

function rect(el: HTMLElement) {
  const { top, left, width, height } = el.getBoundingClientRect();
  return { top, left, width, height };
}
