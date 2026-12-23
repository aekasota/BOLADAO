// Moments shared by the canvas world and the greeting in the status bar: the opening (each
// start of the theme) and the chimes at midnight. One listener set, no state.

export type Moment = { kind: "opening" } | { kind: "chime"; rewrite: boolean };

const listeners = new Set<(m: Moment) => void>();

export function onMoment(listener: (m: Moment) => void): () => void {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

export function emitMoment(m: Moment): void {
  listeners.forEach((l) => l(m));
}
