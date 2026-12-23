import { create } from "zustand";
import { phoneApi, safeListen, type ConversationSummary } from "../../lib/ipc";

/**
 * Conversation summaries, shared by the footer chip (unread mark) and the panel.
 * `ticks` counts `phone:conversation` events per phone, so an open conversation
 * reloads only when its own history changed (no polling).
 */
export const usePhones = create<{
  list?: ConversationSummary[];
  failed: boolean;
  ticks: Record<string, number>;
  /** History database: "ok", "read_only" (nothing of this session is saved) or "unavailable". */
  history: string;
}>(() => ({
  failed: false,
  ticks: {},
  history: "ok",
}));

let inflight: Promise<void> | null = null;
let again = false;
export function reloadPhones(): Promise<void> {
  if (inflight) {
    again = true;
    return inflight;
  }
  void phoneApi
    .historyState()
    .then((history) => usePhones.setState({ history }))
    .catch(() => {});
  inflight = phoneApi
    .conversations()
    .then((list) => usePhones.setState({ list, failed: false }))
    // The backend answers "unavailable" when the history database can't open.
    .catch(() => usePhones.setState({ failed: true }))
    .finally(() => {
      inflight = null;
      if (again) {
        again = false;
        void reloadPhones();
      }
    });
  return inflight;
}

/** Listens to `phone:conversation` for the lifetime of the app. Returns the unsubscribe. */
export function watchPhones() {
  let timer: number | undefined;
  const off = safeListen<{ device_id: string }>("phone:conversation", (payload) => {
    const id = payload?.device_id;
    if (id) usePhones.setState((s) => ({ ticks: { ...s.ticks, [id]: (s.ticks[id] ?? 0) + 1 } }));
    window.clearTimeout(timer);
    timer = window.setTimeout(() => void reloadPhones(), 150);
  });
  void reloadPhones();
  return () => {
    window.clearTimeout(timer);
    void off.then((f) => f());
  };
}
