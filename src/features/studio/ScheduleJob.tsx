import { invoke } from "@tauri-apps/api/core";
import { DateField } from "../../ui/DateField";
import { Button } from "../../ui/Primitives";
import type { Job } from "../../lib/ipc";
import { useWords } from "../../i18n/words";

/** Start time of a Workshop job, in the Queue. */
export function ScheduleJob({ job }: { job: Job }) {
  const w = useWords();
  const t = job.not_before ? new Date(job.not_before * 1000) : null;
  return (
    <label className="st-line">
      {w("Iniciar a partir de", "Start from", "Iniciar a partir de")}
      <DateField
        w={w}
        value={t ? new Date(+t - t.getTimezoneOffset() * 60000).toISOString().slice(0, 16) : ""}
        set={(value) => void invoke("schedule_job", { id: job.id, at: value ? Math.floor(+new Date(value) / 1000) : null })}
      />
      {t && (
        <Button size="sm" variant="secondary" onClick={() => invoke("schedule_job", { id: job.id, at: null })}>
          {w("Remover horário", "Clear time", "Quitar horario")}
        </Button>
      )}
    </label>
  );
}
