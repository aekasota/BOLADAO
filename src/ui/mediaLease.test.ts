import { describe, expect, it, vi } from "vitest";
import { RENEW_AGAIN_AFTER_MS, applyResume, renewOnce, resumePoint } from "./mediaLease";

describe("expired playback authorization", () => {
  it("asks inspect_media again once and returns the new token", async () => {
    const inspect = vi.fn().mockResolvedValue({ token: "new" });
    const state = { renewedAt: null };
    expect(await renewOnce(state, "C:/v.mkv", inspect, 1_000)).toBe("new");
    expect(inspect).toHaveBeenCalledWith("C:/v.mkv");
    // A second error right after is a real playback problem: no second request.
    expect(await renewOnce(state, "C:/v.mkv", inspect, 2_000)).toBeNull();
    expect(inspect).toHaveBeenCalledTimes(1);
  });

  it("renews again only after a new idle period", async () => {
    const inspect = vi.fn().mockResolvedValue({ token: "again" });
    const state = { renewedAt: 0 };
    expect(await renewOnce(state, "p", inspect, RENEW_AGAIN_AFTER_MS - 1)).toBeNull();
    expect(await renewOnce(state, "p", inspect, RENEW_AGAIN_AFTER_MS + 1)).toBe("again");
  });

  it("gives up without a token when the file can no longer be inspected", async () => {
    const inspect = vi.fn().mockRejectedValue(new Error("missing"));
    const state = { renewedAt: null };
    expect(await renewOnce(state, "p", inspect, 0)).toBeNull();
    expect(await renewOnce(state, "p", inspect, 1)).toBeNull();
    expect(inspect).toHaveBeenCalledTimes(1);
  });

  it("resumes at the same position, sound and speed, playing only if it was", () => {
    const play = vi.fn().mockResolvedValue(undefined);
    const old = { currentTime: 83.4, paused: false, ended: false, volume: 0.4, muted: true, playbackRate: 1.25, play };
    const point = resumePoint(old);
    expect(point).toEqual({ at: 83.4, playing: true, volume: 0.4, muted: true, rate: 1.25 });
    const fresh = { currentTime: 0, paused: true, ended: false, volume: 1, muted: false, playbackRate: 1, play };
    applyResume(fresh, point);
    expect(fresh).toMatchObject({ currentTime: 83.4, volume: 0.4, muted: true, playbackRate: 1.25 });
    expect(play).toHaveBeenCalledTimes(1);
    applyResume(fresh, { ...point, playing: false });
    expect(play).toHaveBeenCalledTimes(1);
  });
});
