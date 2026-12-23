import { createContext, useContext } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { MobileStatus, PhoneSession } from "../../lib/ipc";
import type { Lang } from "../../i18n";
import type { PhoneText } from "./text";

export type PhoneCtx = {
  t: PhoneText;
  lang: Lang;
  status: MobileStatus;
  /**
   * The live session this subtree shows and acts on: the open conversation's phone, or the
   * phone of a group of live cards. Cards, transfers and `exchange_action` use it, never
   * "the first phone". Undefined while that phone is not connected.
   */
  phone?: PhoneSession;
  /** Recomputed once a minute, for relative times. */
  now: number;
  /** Closes the panel (opening Download or the Queue, for instance). */
  close: () => void;
  /** The panel's size: compact by default, large on request (kept in localStorage). */
  large?: boolean;
  toggleSize?: () => void;
};
export const PhoneContext = createContext<PhoneCtx | null>(null);
export function usePhone(): PhoneCtx {
  const ctx = useContext(PhoneContext);
  if (!ctx) throw new Error("PhoneContext missing");
  return ctx;
}

/** `exchange_action` for the session `device`. Rejects with the error code in text. */
export function exchange(device: string | undefined, action: string, args: Record<string, unknown> = {}) {
  if (!device) return Promise.reject("offline");
  return invoke<unknown>("exchange_action", { device, action, ...args });
}
