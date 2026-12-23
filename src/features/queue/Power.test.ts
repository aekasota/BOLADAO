import { it, expect } from "vitest";
import { advance, settle, step, type PowerState } from "./Power";

// The rules of power.rs `tick_power`: a hold keeps the plan without a countdown (-2); without
// it the window must be on screen; -1 while jobs run; then 60..0.
function backend() {
  const state = { onScreen: true, countdown: null as number | null, calls: [] as { stop: boolean; hold: boolean }[] };
  const tick = async (a: { id: string; stop: boolean; hold: boolean }, finished: boolean, now: number) => {
    state.calls.push({ stop: a.stop, hold: a.hold });
    if (a.stop || (!a.hold && !state.onScreen)) throw "cancel";
    if (a.hold) {
      state.countdown = null;
      return -2;
    }
    if (!finished) return -1;
    state.countdown ??= now;
    return Math.max(0, 60 - Math.floor((now - state.countdown) / 1000));
  };
  return { state, tick };
}
it("minimizar com downloads rodando espera; a fila que termina fora da tela pede confirmação", async () => {
  const b = backend();
  const running = [{ id: "x", state: "downloading" }] as Job[];
  const done = [{ id: "x", state: "done" }] as Job[];
  let plan: PowerState = { id: "p", action: "sleep", ids: ["x"], known: ["x"], seconds: 60 };
  const run = (jobs: Job[], now: number, away: boolean) =>
    step(plan, jobs, now, { blocked: false, away }, (a) => b.tick(a, jobs.every((j) => j.state === "done"), now));
  // Minimized while downloading: the plan waits, it is not canceled.
  b.state.onScreen = false;
  plan = await run(running, 0, true);
  expect(plan.result).toBeUndefined();
  expect(plan).toMatchObject({ action: "sleep", seconds: 60, deadline: undefined });
  expect(b.state.calls.at(-1)).toEqual({ stop: false, hold: true });
  // Game Mode on screen: same.
  b.state.onScreen = true;
  plan = await run(running, 1000, true);
  expect(plan.result).toBeUndefined();
  // Back on screen, jobs still running: normal waiting.
  plan = await run(running, 2000, false);
  expect(plan).toMatchObject({ seconds: 60, deadline: undefined });
  expect(plan.held).toBeFalsy();
  // The queue ends while minimized: no countdown, a confirmation is needed.
  b.state.onScreen = false;
  plan = await run(done, 3000, true);
  expect(plan).toMatchObject({ held: true, deadline: undefined });
  b.state.onScreen = true;
  plan = await run(done, 4000, false);
  expect(plan.held).toBe(true);
  // Confirmed: the 60 s countdown starts on screen.
  plan = await step({ ...plan, held: false }, done, 5000, { blocked: false, away: false }, (a) => b.tick(a, true, 5000));
  expect(plan.held).toBeFalsy();
  expect(plan.deadline).toBe(65000);
  // A conflict still cancels.
  expect((await step(plan, done, 6000, { blocked: true, away: false }, (a) => b.tick(a, true, 6000))).result).toBe("cancel");
});
it("o fim da fila na tela começa a contagem sem pedir nada", async () => {
  const b = backend();
  const done = [{ id: "x", state: "done" }] as Job[];
  const plan = { id: "p", action: "off" as const, ids: ["x"], known: ["x"], seconds: 60 };
  const next = await step(plan, done, 0, { blocked: false, away: false }, (a) => b.tick(a, true, 0));
  expect(next).toMatchObject({ seconds: 60, deadline: 60000 });
  expect(next.held).toBeFalsy();
});
import type { Job } from "../../lib/ipc";
it("exige conclusão real do conjunto armado e revalida no segundo final", () => {
  const task = { id: "x", state: "done" } as Job;
  const plan = advance({ action: "sleep", ids: ["x"], known: ["x"], seconds: 60 }, [task], 500, false);
  expect(plan.seconds).toBe(60);
  expect(advance(plan, [task], 60500, false).result).toBe("simulated");
  expect(advance(plan, [task], 60500, true).result).toBe("cancel");
  for (const jobs of [
    [],
    [task, { ...task, id: "y" }],
    [{ ...task, state: "paused" }],
    [{ ...task, state: "failed" }],
  ])
    expect(advance(plan, jobs as Job[], 60500, false).result).toBe("cancel");
});
it("com a janela oculta ou em jogo, adia e pede confirmação em vez de cancelar", () => {
  const running = { id: "x", state: "downloading" } as Job;
  const done = { ...running, state: "done" } as Job;
  const armed = { action: "sleep" as const, ids: ["x"], known: ["x"], seconds: 60 };
  // Hiding the window while jobs run keeps the plan.
  const waiting = advance(armed, [running], 0, false, true);
  expect(waiting.result).toBeUndefined();
  expect(waiting.action).toBe("sleep");
  // Finishing while away does not start the countdown: it waits for the person.
  const held = advance(waiting, [done], 1000, false, true);
  expect(held).toMatchObject({ action: "sleep", held: true, seconds: 60, deadline: undefined });
  // Coming back is not enough; only a confirmation releases it.
  const back = advance(held, [done], 120000, false, false);
  expect(back).toMatchObject({ held: true, deadline: undefined });
  const confirmed = advance({ ...back, held: false }, [done], 130000, false, false);
  expect(confirmed.deadline).toBe(190000);
  // A countdown already running pauses if the window hides or a game starts.
  expect(advance(confirmed, [done], 140000, false, true)).toMatchObject({ held: true, deadline: undefined });
  // A conflict still cancels.
  expect(advance(held, [done], 1000, true, true).result).toBe("cancel");
});

it("fila que termina longe da tela só conta depois da confirmação, em consultas seguidas", async () => {
  const job = (state: string) => [{ id: "a", state }] as unknown as Job[];
  // The backend: held while asked to, -1 while jobs run, then a countdown.
  const tick = (finished: boolean) => async (args: { hold: boolean }) => (args.hold ? -2 : finished ? 60 : -1);
  let plan = { action: "off", id: "p", ids: ["a"], known: ["a"], seconds: 60 } as PowerState;
  const poll = async (state: string, isAway: boolean, during?: () => void) => {
    const current = plan;
    const next = await step(current, job(state), 0, { blocked: false, away: isAway }, tick(state === "done"));
    during?.();
    plan = settle(current, plan, next);
  };

  await poll("downloading", false);
  await poll("done", true);
  expect(plan.held).toBe(true);
  // Back at the screen: still no countdown until the person confirms.
  await poll("done", false);
  expect(plan.held).toBe(true);
  expect(plan.deadline).toBeUndefined();
  // Confirmed in the middle of a poll: the late held answer does not undo it.
  await poll("done", false, () => (plan = { ...plan, held: false }));
  expect(plan.held).toBe(false);
  await poll("done", false);
  expect(plan.deadline).toBeDefined();
});
