import { FolderOpen } from "../../ui/icons";
import { Button } from "../../ui/Primitives";
import { useWords } from "../../i18n/words";
import { launchStudio } from "./launch";

/** "Open files" in Download: opens the Workshop with the file picker. */
export function StudioButton() {
  const w = useWords();
  return (
    <Button variant="secondary" size="sm" onClick={() => launchStudio()}>
      <FolderOpen size={14} />
      {w("Abrir arquivos", "Open files", "Abrir archivos")}
    </Button>
  );
}
