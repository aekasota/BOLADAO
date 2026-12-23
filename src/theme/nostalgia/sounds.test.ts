import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { JobState } from "../../lib/ipc";
import { useLimiterStore } from "../../stores/limiterStore";
import { heard, lengthOf, play, setSounds, SOUNDS, type SoundId, useSounds } from "./sounds";

const job = (id: string, state: JobState) => ({ id, state });

describe("what a change of the queue sounds like", () => {
  it("is silent for the jobs already there when the app opens", () => {
    const seen = new Map<string, JobState>();
    expect(heard(seen, [job("a", "done"), job("b", "failed"), job("c", "downloading")])).toBeNull();
    expect(heard(seen, [job("a", "done"), job("b", "failed"), job("c", "downloading")])).toBeNull();
  });

  it("rings when a download finishes and warns when it fails, once each", () => {
    const seen = new Map<string, JobState>([["a", "downloading"], ["b", "downloading"]]);
    expect(heard(seen, [job("a", "postprocessing"), job("b", "downloading")])).toBeNull();
    expect(heard(seen, [job("a", "done"), job("b", "downloading")])).toBe("done");
    expect(heard(seen, [job("a", "done"), job("b", "failed")])).toBe("error");
    expect(heard(seen, [job("a", "done"), job("b", "failed")])).toBeNull();
  });

  it("lets the failure win, in any order, and ignores pausing and cancelling", () => {
    const start = (): Map<string, JobState> => new Map([["a", "downloading"], ["b", "downloading"]]);
    expect(heard(start(), [job("a", "done"), job("b", "failed")])).toBe("error");
    expect(heard(start(), [job("a", "failed"), job("b", "done")])).toBe("error");
    expect(heard(start(), [job("a", "paused"), job("b", "canceled")])).toBeNull();
  });

  it("rings again for a job that was sent back to the queue", () => {
    const seen = new Map<string, JobState>([["a", "failed"]]);
    expect(heard(seen, [job("a", "queued")])).toBeNull();
    expect(heard(seen, [job("a", "done")])).toBe("done");
  });
});

describe("the sounds", () => {
  const opened = vi.fn();
  const saved = new Map<string, string>();
  beforeEach(() => {
    opened.mockReset();
    // No sound card: counting the attempts is enough here.
    vi.stubGlobal("AudioContext", class {
      constructor() {
        opened();
        throw new Error("no sound card");
      }
    });
    vi.stubGlobal("localStorage", {
      getItem: (key: string) => saved.get(key) ?? null,
      setItem: (key: string, value: string) => void saved.set(key, value),
    });
  });
  afterEach(() => {
    vi.unstubAllGlobals();
    useSounds.setState({ on: false });
    useLimiterStore.getState().setGameMode({ active: false, override_mode: "auto", reason: null });
  });

  it("are off until the person turns them on", async () => {
    expect(useSounds.getState().on).toBe(false);
    await play("done");
    expect(opened).not.toHaveBeenCalled();
  });

  it("answer when turned on, and remember the choice", () => {
    setSounds(true);
    expect(opened).toHaveBeenCalledTimes(1);
    expect(saved.get("boladao.nostalgia.sounds")).toBe("on");
    setSounds(false);
    expect(opened).toHaveBeenCalledTimes(1);
    expect(saved.get("boladao.nostalgia.sounds")).toBe("off");
  });

  it("never play while a game is running", async () => {
    useSounds.setState({ on: true });
    useLimiterStore.getState().setGameMode({ active: true, override_mode: "auto", reason: "jogo.exe" });
    await play("startup");
    expect(opened).not.toHaveBeenCalled();
  });

  it("are short and quiet", () => {
    for (const id of Object.keys(SOUNDS) as SoundId[]) {
      expect(lengthOf(id)).toBeLessThan(id === "startup" ? 3.5 : 1.5);
      // Every note at full level at once still stays under full scale.
      expect(SOUNDS[id].reduce((sum, n) => sum + n.level, 0) * 0.5).toBeLessThan(0.7);
    }
    expect(lengthOf("click")).toBeLessThan(0.05);
  });
});
