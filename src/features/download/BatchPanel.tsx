import React from "react";
import { motion } from "motion/react";
import { Film, ListPlus, Music } from "../../ui/icons";
import type { MediaMode } from "../../lib/ipc";
import { useT } from "../../i18n";
import { useReduceMotion } from "../../app/motion";
import { Button, Checkbox, Segmented, SPRING_PANEL } from "../../ui/Primitives";
import { useWords } from "../../i18n/words";

export type Review = { key: string; duplicates: number[]; repeat: number[] };

/** Several links pasted at once: mode, the links already in the Library, names, time and destination. */
export function BatchPanel({ urls, mode, onMode, review, onReview, onSubmit, destination, names, schedule, notice }: {
  urls: string[];
  mode: MediaMode;
  onMode: (m: MediaMode) => void;
  review: Review | undefined;
  onReview: (r: Review) => void;
  onSubmit: () => void;
  destination: React.ReactNode;
  names: React.ReactNode;
  schedule: React.ReactNode;
  notice: React.ReactNode;
}) {
  const t = useT();
  const w = useWords();
  const reduce = useReduceMotion();
  const count = urls.length - (review?.duplicates.length ?? 0) + (review?.repeat.length ?? 0);
  return (
    <motion.div initial={reduce ? false : { opacity: 0, y: 8 }} animate={{ opacity: 1, y: 0 }} transition={SPRING_PANEL} className="op-panel download-batch">
      <div className="batch-header">
        <div>
          <div className="dl-batch-title">{t.download.batchDetected(urls.length)}</div>
          <div className="dl-batch-sub">{w("Todos usam as escolhas abaixo.", "All of them use the choices below.", "Todos usan las opciones de abajo.")}</div>
        </div>
        <div className="batch-actions">
          <Segmented<MediaMode>
            id="batch-mode"
            label={w("Tipo de download", "Download type", "Tipo de descarga")}
            value={mode}
            onChange={onMode}
            options={[
              { value: "video", label: <><Film size={14} /> {t.download.modeVideo}</> },
              { value: "audio", label: <><Music size={14} /> {t.download.modeAudio}</> },
            ]}
          />
          <Button variant="primary" size="lg" disabled={count === 0} onClick={onSubmit}>
            <ListPlus size={16} />
            {count === 1
              ? w("Adicionar 1 link à fila", "Add 1 link to the queue", "Añadir 1 enlace a la cola")
              : w(`Adicionar ${count} links à fila`, `Add ${count} links to the queue`, `Añadir ${count} enlaces a la cola`)}
          </Button>
        </div>
      </div>
      {notice}
      {review && (
        <div className="dl-dups">
          <strong>
            {w("Já baixados", "Already downloaded", "Ya descargados")} · {review.duplicates.length}
          </strong>
          <small>{w("Marque só os links que deseja baixar de novo.", "Select only the links you want to download again.", "Marca solo los enlaces que quieras volver a descargar.")}</small>
          <div className="dl-dups-list">
            {review.duplicates.map((i) => (
              <Checkbox
                key={i}
                checked={review.repeat.includes(i)}
                label={"#" + (i + 1) + " · " + urls[i]}
                onCheckedChange={(v) => onReview({ ...review, repeat: v ? [...review.repeat, i] : review.repeat.filter((j) => j !== i) })}
              />
            ))}
          </div>
        </div>
      )}
      {destination}
      <div className="batch-options">
        {names}
        {schedule}
      </div>
    </motion.div>
  );
}
