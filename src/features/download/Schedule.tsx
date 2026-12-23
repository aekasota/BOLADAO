import React, { useState } from "react";
import { Clock3 } from "../../ui/icons";
import { formatDateTime } from "../../i18n";
import { useWords } from "../../i18n/words";
import { DateField } from "../../ui/DateField";
import { Button, Disclosure } from "../../ui/Primitives";

/** "Agendar": the local time the request enters the queue. Memoized: the date field is heavy. */
export const Schedule = React.memo(function Schedule({ later, setLater }: { later: string; setLater: (v: string) => void }) {
  const w = useWords();
  // The date field mounts on first open: it is the heaviest control of the screen.
  const [open, setOpen] = useState(false);
  return (
    // Same drawing as Extras and Oficina above it: dl-section header with a leading icon and the
    // value as a count, and the open body in a dl-subpanel.
    <Disclosure
      open={open}
      onOpenChange={setOpen}
      className="dl-section schedule-inline schedule-clock"
      summary={
        <>
          <Clock3 size={13} aria-hidden="true" />
          {w("Agendar", "Schedule", "Programar")}
          {later && <span className="dl-section-count">· {formatDateTime(+new Date(later))}</span>}
        </>
      }
    >
      {open && (
        <div className="st-line dl-subpanel">
          <DateField w={w} value={later} set={setLater} />
          {later && (
            <Button size="sm" variant="ghost" onClick={() => setLater("")}>
              {w("Remover horário", "Clear time", "Quitar horario")}
            </Button>
          )}
          <small>{w("Para adicionar à fila · horário local", "When added to the queue · local time", "Para añadir a la cola · hora local")}</small>
        </div>
      )}
    </Disclosure>
  );
});
