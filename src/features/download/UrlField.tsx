import React, { useEffect, useRef, useState } from "react";
import { AnimatePresence, motion } from "motion/react";
import { X } from "../../ui/icons";
import type { Classification } from "../../lib/ipc";
import { formatKind } from "../../lib/format";
import { useT } from "../../i18n";
import { useReduceMotion } from "../../app/motion";
import { PlatformIcon, SPRING_UI, Tooltip } from "../../ui/Primitives";
import { StudioButton } from "../studio/StudioButton";
import { commitDelay } from "./model";

type Props = {
  inputRef: React.RefObject<HTMLInputElement | null>;
  plateRef: React.RefObject<HTMLDivElement | null>;
  /** The link the screen is working with; changes from outside (drop, Library, clear) replace the text. */
  value: string;
  onCommit: (text: string) => void;
  onSubmit: (now: boolean) => void;
  classification: Classification | null;
  playlistCount: number | null;
  invalid: boolean;
};

/**
 * The link field keeps what is being typed to itself, so a key press renders only the field.
 * Pastes, drops and clears reach the screen at once; typed links after a short pause, so the
 * analysis (a yt-dlp process) does not start for every partial link.
 */
export const UrlField = React.memo(function UrlField({ inputRef, plateRef, value, onCommit, onSubmit, classification, playlistCount, invalid }: Props) {
  const t = useT();
  const reduce = useReduceMotion();
  const [text, setText] = useState(value);
  const committed = useRef(value);
  const timer = useRef<number | undefined>(undefined);

  useEffect(() => {
    if (value === committed.current) return;
    window.clearTimeout(timer.current);
    committed.current = value;
    setText(value);
  }, [value]);
  useEffect(() => () => window.clearTimeout(timer.current), []);

  const commit = (next: string) => {
    window.clearTimeout(timer.current);
    if (next === committed.current) return;
    committed.current = next;
    onCommit(next);
  };

  return (
    <div ref={plateRef} className="op-plate dl-plate" data-invalid={invalid || undefined}>
      <AnimatePresence mode="popLayout">
        {classification && (
          <motion.div
            key={classification.platform_id + classification.kind}
            className="dl-pill"
            initial={reduce ? false : { scale: 0.85, opacity: 0 }}
            animate={{ scale: 1, opacity: 1 }}
            exit={reduce ? { opacity: 0, transition: { duration: 0 } } : { scale: 0.85, opacity: 0 }}
            transition={reduce ? { duration: 0 } : SPRING_UI}
          >
            <PlatformIcon slug={classification.icon_slug} color={classification.brand_color} size={15} />
            <span className="dl-pill-name">{classification.platform_name}</span>
            <span className="dl-pill-kind">
              · {formatKind(classification.kind)}
              {playlistCount ? ` · ${playlistCount}` : ""}
            </span>
          </motion.div>
        )}
      </AnimatePresence>

      <input
        ref={inputRef}
        type="text"
        value={text}
        onChange={(e) => {
          const next = e.target.value;
          const delay = commitDelay(text, next, (e.nativeEvent as InputEvent).inputType);
          setText(next);
          window.clearTimeout(timer.current);
          if (delay === 0) commit(next);
          else timer.current = window.setTimeout(() => commit(next), delay);
        }}
        onKeyDown={(e) => {
          if (e.key === "Enter" && text.trim() && !classification?.is_drm) {
            e.preventDefault();
            commit(text);
            onSubmit(e.ctrlKey || e.metaKey);
          }
        }}
        placeholder={t.download.urlPlaceholder}
        aria-label={t.download.urlAria}
        aria-invalid={invalid || undefined}
        className="url-input"
        spellCheck={false}
        autoComplete="off"
      />

      {!text && <StudioButton />}
      {text && (
        <Tooltip content={t.download.clearField}>
          <button
            type="button"
            className="dl-clear"
            onClick={() => {
              setText("");
              commit("");
              inputRef.current?.focus();
            }}
            aria-label={t.download.clearField}
          >
            <X size={14} />
          </button>
        </Tooltip>
      )}
    </div>
  );
});
