import { useState } from "react";
import { api } from "../lib/ipc";

/** Keep a failed desktop action visible next to the file that triggered it. */
export function useFileActions() {
  const [error, setError] = useState<{ path: string; message: string }>();

  async function run(path: string, action: (path: string) => Promise<void>) {
    setError(undefined);
    try {
      await action(path);
    } catch (cause) {
      setError({ path, message: cause instanceof Error ? cause.message : String(cause) });
    }
  }

  return {
    open: (path: string) => run(path, api.openFile),
    reveal: (path: string) => run(path, api.revealInExplorer),
    feedback: (path: string | null) =>
      error && error.path === path ? (
        <div role="alert" style={{ fontSize: "var(--fs-sm)", color: "var(--warn)", overflowWrap: "anywhere" }}>
          {error.message}
        </div>
      ) : null,
  };
}
