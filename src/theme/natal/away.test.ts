import { afterEach, describe, expect, it, vi } from "vitest";
import { RECHECK_MS, POLL_MS, watchMinimized, type WindowLike } from "./away";

afterEach(() => {
  vi.useRealTimers();
});

/** A window whose events the test fires by hand and whose minimized state it sets. */
function fakeWindow() {
  const handlers: Record<string, (e: { payload: boolean }) => void> = {};
  const state = { minimized: false, visible: true, focused: true, asks: 0 };
  const on = (name: string) => (cb: (e: { payload: boolean }) => void) => {
    handlers[name] = cb;
    return Promise.resolve(() => delete handlers[name]);
  };
  const win: WindowLike = {
    isMinimized: () => {
      state.asks++;
      return Promise.resolve(state.minimized);
    },
    isVisible: () => Promise.resolve(state.visible),
    onResized: on("resized"),
    onMoved: on("moved"),
    onFocusChanged: on("focus"),
  };
  return { win, state, fire: (name: string) => handlers[name]?.({ payload: state.focused }), handlers };
}

const flush = async () => {
  for (let i = 0; i < 5; i++) await Promise.resolve();
};

describe("minimized window", () => {
  it("pauses when Windows minimizes the window, even if the focus event came first", async () => {
    vi.useFakeTimers();
    const { win, state, fire } = fakeWindow();
    const seen: boolean[] = [];
    const stop = watchMinimized(win, (v) => seen.push(v));
    await flush();
    // Focus leaves before the window is iconic: the first answer is "not minimized".
    state.focused = false;
    fire("focus");
    await flush();
    state.minimized = true;
    // The second look, a moment later, catches it.
    await vi.advanceTimersByTimeAsync(RECHECK_MS);
    expect(seen.at(-1)).toBe(true);
    stop();
  });

  it("notices a minimize that sends no event at all", async () => {
    vi.useFakeTimers();
    const { win, state, fire } = fakeWindow();
    const seen: boolean[] = [];
    const stop = watchMinimized(win, (v) => seen.push(v));
    await flush();
    state.focused = false;
    fire("focus");
    await vi.advanceTimersByTimeAsync(RECHECK_MS);
    expect(seen.at(-1)).toBe(false);
    state.minimized = true;
    await vi.advanceTimersByTimeAsync(POLL_MS);
    expect(seen.at(-1)).toBe(true);
    stop();
  });

  it("asks nothing while minimized and comes back on restore", async () => {
    vi.useFakeTimers();
    const { win, state, fire } = fakeWindow();
    const seen: boolean[] = [];
    const stop = watchMinimized(win, (v) => seen.push(v));
    await flush();
    state.minimized = true;
    fire("resized");
    await vi.advanceTimersByTimeAsync(RECHECK_MS);
    expect(seen.at(-1)).toBe(true);
    const asks = state.asks;
    await vi.advanceTimersByTimeAsync(POLL_MS * 10);
    expect(state.asks).toBe(asks);
    state.minimized = false;
    fire("moved");
    await flush();
    expect(seen.at(-1)).toBe(false);
    stop();
  });

  it("pauses in the tray and comes back, even when neither sends an event", async () => {
    vi.useFakeTimers();
    const { win, state } = fakeWindow();
    const seen: boolean[] = [];
    const stop = watchMinimized(win, (v) => seen.push(v));
    await flush();
    expect(seen).toEqual([false]);
    state.visible = false;
    await vi.advanceTimersByTimeAsync(POLL_MS);
    expect(seen).toEqual([false, true]);
    state.visible = true;
    await vi.advanceTimersByTimeAsync(POLL_MS);
    expect(seen).toEqual([false, true, false]);
    stop();
  });

  it("stops every timer and listener when it is dropped", async () => {
    vi.useFakeTimers();
    const { win, state, fire, handlers } = fakeWindow();
    const stop = watchMinimized(win, () => undefined);
    await flush();
    state.focused = false;
    fire("focus");
    stop();
    await flush();
    expect(Object.keys(handlers)).toHaveLength(0);
    expect(vi.getTimerCount()).toBe(0);
  });
});
