import React, { useMemo, useEffect, useState } from "react";
import { Cut } from "./model";
import { useWords } from "../../i18n/words";
import { Disclosure, StableLabel } from "../../ui/Primitives";
import { applyMarks, draftId, marks, readDrafts, sources, writeDraft } from "./cutDraft";

export function CutDraftControls({ parts, restore }: { parts: Cut[]; restore: (parts: Cut[]) => void }) {
  const w = useWords();
  const assets = useMemo(() => sources(parts), [parts]);
  const revision = JSON.stringify(assets.map((x) => x.token));
  const [draft, setDraft] = useState<{ id: string; revision: string; cuts?: number[][] }>();
  const [message, report] = useState("");
  useEffect(() => {
    let active = true;
    report("");
    void draftId(assets)
      .then((id) => {
        if (active) setDraft({ id, revision, cuts: readDrafts().find((x) => x.id === id)?.cuts });
      })
      .catch(() => {
        if (active) setDraft(undefined);
      });
    return () => {
      active = false;
    };
  }, [revision]);
  if (!draft || revision !== draft.revision) return null;
  const current = marks(parts, assets);
  const prior = applyMarks(draft.cuts, assets);
  const same = !!prior && JSON.stringify(draft.cuts) === JSON.stringify(current);
  const store = (cuts?: number[][]) => {
    try {
      writeDraft(draft.id, cuts);
      setDraft({ ...draft, cuts });
      report("");
    } catch {
      report(
        w(
          "Não há espaço para guardar as marcas. Libere espaço e tente de novo.",
          "There is no room to save the marks. Free some space and try again.",
          "No hay espacio para guardar las marcas. Libera espacio e inténtalo de nuevo.",
        ),
      );
    }
  };
  return (
    <Disclosure className="cut-draft" summary={w("Marcações", "Cut marks", "Marcas")}>
      <small>
        {w(
          "Guarda só os tempos e a ordem. Para retomar, abra os mesmos arquivos. Restaurar substitui os trechos e suas edições. Você pode desfazer.",
          "Only timing and order are saved. Reopen the same files to resume. Restoring replaces the clips and their edits. You can undo this.",
          "Solo guarda los tiempos y el orden. Abre los mismos archivos para continuar. Restaurar sustituye los cortes y sus ediciones. Puedes deshacerlo.",
        )}
      </small>
      <div className="st-line">
        <button
          data-action="save-marks"
          disabled={same || !applyMarks(current, assets)}
          onClick={() => store(current)}
        >
          <StableLabel
            options={[
              w("Salvas", "Saved", "Guardadas"),
              w("Atualizar marcas", "Update marks", "Actualizar marcas"),
              w("Salvar marcas", "Save marks", "Guardar marcas"),
            ]}
            value={
              same
                ? w("Salvas", "Saved", "Guardadas")
                : prior
                  ? w("Atualizar marcas", "Update marks", "Actualizar marcas")
                  : w("Salvar marcas", "Save marks", "Guardar marcas")
            }
          />
        </button>
        {prior && (
          <button data-action="restore-marks" disabled={same} onClick={() => restore(prior)}>
            {w("Restaurar", "Restore", "Restaurar")}
          </button>
        )}
        {draft.cuts && (
          <button data-action="forget-marks" onClick={() => store()}>
            {w("Esquecer", "Forget", "Olvidar")}
          </button>
        )}
      </div>
      {message && <small role="alert">{message}</small>}
    </Disclosure>
  );
}
