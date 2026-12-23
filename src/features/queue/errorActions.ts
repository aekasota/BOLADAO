import type { Job } from "../../lib/ipc";

/**
 * Actions in the error box of a failed job (besides "Try again", always there):
 * - `cpu`: the GPU encoder failed on this file; encode it again on the CPU (`retry_job_on_cpu`,
 *   only for a failed job, and not while the kept original waits for Keep or Discard);
 * - `adjust`: reopen the link in Download to change format or folder;
 * - `studio`: a Workshop job has no link, so it reopens the Workshop with its sources instead.
 * A local job never opens an empty Download.
 */
export type ErrorActionKind = "login" | "update_ytdlp" | "cpu" | "adjust" | "studio";

export function errorActions(job: Pick<Job, "error" | "local" | "state" | "retained">): ErrorActionKind[] {
  const error = job.error;
  if (!error) return [];
  const out: ErrorActionKind[] = [];
  if (error.code === "gpu_encoder_failed" && job.state === "failed" && !job.retained?.length) out.push("cpu");
  const type = error.action.type;
  if (type === "login") out.push("login");
  else if (type === "update_ytdlp") out.push("update_ytdlp");
  else if (type === "change_format" || type === "change_destination") {
    if (!job.local) out.push("adjust");
    else if (job.local.parts?.length) out.push("studio");
  }
  return out;
}

/** The source files of a Workshop job, once each, in plan order. */
export const studioSources = (job: Pick<Job, "local">) => [
  ...new Set((job.local?.parts ?? []).map((p) => p.asset.path)),
];
