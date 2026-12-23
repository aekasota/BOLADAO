// Playback authorizations (`inspect_media` tokens) expire after 2 h without use. The `play`
// protocol then answers 404, which a <video> only reports as a load error, the same error an
// unsupported format gives. So the player renews once and, if it still fails, treats it as a
// format problem.

/** Earliest a second renewal may happen: an authorization only expires after 2 h idle. */
export const RENEW_AGAIN_AFTER_MS = 10 * 60_000;

export type LeaseState = { renewedAt: number | null };

/**
 * New token for `path` after a load error, or null when the error is not about the
 * authorization (just renewed, or the file can no longer be inspected).
 */
export async function renewOnce(
  state: LeaseState,
  path: string,
  inspect: (path: string) => Promise<{ token: string }>,
  now: number,
): Promise<string | null> {
  if (state.renewedAt !== null && now - state.renewedAt < RENEW_AGAIN_AFTER_MS) return null;
  state.renewedAt = now;
  try {
    return (await inspect(path)).token || null;
  } catch {
    return null;
  }
}

type Media = Pick<HTMLMediaElement, "currentTime" | "paused" | "ended" | "volume" | "muted" | "playbackRate" | "play">;

export type ResumePoint = { at: number; playing: boolean; volume: number; muted: boolean; rate: number };

/** Where the player was when the error came. */
export function resumePoint(v: Media): ResumePoint {
  return { at: v.currentTime, playing: !v.paused && !v.ended, volume: v.volume, muted: v.muted, rate: v.playbackRate };
}

/** Puts the new source where the old one stopped, playing again if it was playing. */
export function applyResume(v: Media, p: ResumePoint): void {
  v.currentTime = p.at;
  v.volume = p.volume;
  v.muted = p.muted;
  v.playbackRate = p.rate;
  if (p.playing) void v.play().catch(() => undefined);
}
