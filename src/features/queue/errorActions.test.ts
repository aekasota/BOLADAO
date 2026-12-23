import { it, expect } from "vitest";
import { errorActions } from "./errorActions";
import type { Job, JobError } from "../../lib/ipc";

const error = (code: string, type: string): JobError =>
  ({ code, message_pt: "", hint_pt: null, action: { type }, transient: false, suggest_impersonate: false }) as unknown as JobError;
const link = (e: JobError) => ({ error: e, url: "https://example.org/v", state: "failed" }) as unknown as Job;
const local = (e: JobError, parts = [{ asset: { path: "C:\\v\\a.mp4" } }]) =>
  ({ error: e, url: "", state: "failed", local: { format: "mp4", parts } }) as unknown as Job;

it("um job local nunca abre o Baixar vazio: reabre a Oficina com as origens", () => {
  expect(errorActions(link(error("format_unavailable", "change_format")))).toEqual(["adjust"]);
  expect(errorActions(local(error("format_unavailable", "change_format")))).toEqual(["studio"]);
  expect(errorActions(local(error("folder_denied", "change_destination")))).toEqual(["studio"]);
  // Without its sources the Workshop cannot reopen: no action, never an empty Download.
  expect(errorActions(local(error("format_unavailable", "change_format"), []))).toEqual([]);
});

it("encoder de GPU que falhou oferece tentar na CPU", () => {
  expect(errorActions(local(error("gpu_encoder_failed", "change_format")))).toEqual(["cpu", "studio"]);
  expect(errorActions(link(error("gpu_encoder_failed", "change_format")))).toEqual(["cpu", "adjust"]);
  // Only a failed job, and not while its kept original waits for Keep or Discard (the backend refuses both).
  const gpu = local(error("gpu_encoder_failed", "change_format"));
  expect(errorActions({ ...gpu, state: "queued" })).toEqual(["studio"]);
  expect(errorActions({ ...gpu, retained: ["C:\\tmp\\a.mp4"] })).toEqual(["studio"]);
  expect(errorActions(link(error("auth_required", "login")))).toEqual(["login"]);
  expect(errorActions(link(error("extractor", "update_ytdlp")))).toEqual(["update_ytdlp"]);
  expect(errorActions({ error: null } as unknown as Job)).toEqual([]);
});
