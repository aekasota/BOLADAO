/**
 * The Christmas theme exists until 3 January 2027 at 00:00 on the computer's local clock. From
 * then on the setting is ignored, the switch disappears and nothing of the theme is mounted.
 * No server: moving the PC clock back brings it back, which is accepted. The code leaves in the
 * next version.
 */
export function christmasAvailable(now: Date): boolean {
  return now < new Date(2027, 0, 3, 0, 0, 0);
}

/**
 * Christmas Eve night: from 24 December at 18:00 to the end of
 * 25 December, local time. More snow and a warmer glow.
 */
export function silentNight(now: Date): boolean {
  const y = now.getFullYear();
  return now >= new Date(y, 11, 24, 18, 0, 0) && now < new Date(y, 11, 26, 0, 0, 0);
}

export type Chime = {
  at: Date;
  /** At Christmas the greeting writes itself again; at New Year it stays. */
  rewrite: boolean;
};

/**
 * The next chime after `now`: midnight of 25 December (the Brazilian supper) or of 1 January,
 * local time, while the theme still exists. None after that.
 */
export function nextChime(now: Date): Chime | null {
  const t = now.getTime();
  if (Number.isNaN(t)) return null;
  const y = now.getFullYear();
  const options: Chime[] = [
    { at: new Date(y, 11, 25, 0, 0, 0), rewrite: true },
    { at: new Date(y + 1, 0, 1, 0, 0, 0), rewrite: false },
    { at: new Date(y + 1, 11, 25, 0, 0, 0), rewrite: true },
  ];
  const next = options.find((c) => c.at.getTime() > t);
  return next && christmasAvailable(next.at) ? next : null;
}
