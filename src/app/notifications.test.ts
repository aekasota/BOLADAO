import { it, expect } from "vitest";
import {
  Notice,
  addNotice,
  restore,
  maxAge,
  shouldShowNews,
  newsDue,
  newsMoment,
  importJobs,
  NEWS_WAIT,
  NEWS_GIVE_UP,
} from "./notifications";
const t = Date.now(),
  done: Notice = { kind: "download", at: t, read: false, n: 1 };
it("agrupa só conclusões próximas e não lidas", () => {
  const second = addNotice([done], { ...done, at: t + 14999 });
  expect(second).toHaveLength(1);
  expect(second[0].n).toBe(2);
  expect(addNotice([{ ...done, read: true }], done)).toHaveLength(2);
  expect(addNotice([done], { ...done, at: t + 15001 })).toHaveLength(2);
  expect(addNotice([done], { ...done, kind: "failure" })).toHaveLength(2);
});
it("ao concluir uma repetição, marca só a falha relacionada como lida", () => {
  const failure: Notice = { ...done, kind: "failure", ref: "one" };
  const list = addNotice([failure, { ...failure, ref: "two" }], { ...done, ref: "one" });
  expect(list.map((x) => x.read)).toEqual([false, true, false]);
  expect(failure.read).toBe(false);
});
it("limita e descarta campos privados ou inválidos", () => {
  const raw = JSON.stringify({ ...done, ref: "/file/private", pin: "1234", url: "https://example.org" });
  expect(restore("[" + raw + "]", t)).toEqual([done]);
  expect(restore("[" + raw + "]", t + maxAge)).toHaveLength(0);
  expect(restore("bad")).toEqual([]);
  expect(restore(JSON.stringify(Array(231).fill(done)))).toHaveLength(200);
});
it("guarda o nome do celular que conectou ou desconectou", () => {
  const ref = "0b8e6f4a-1c2d-4e5f-8a9b-0c1d2e3f4a5b";
  const gone: Notice = { kind: "disconnected", at: t, read: false, n: 1, ref, name: "Celular da Ana" };
  const raw = JSON.stringify([gone, { ...gone, kind: "connected", name: "  " }, { ...gone, name: "x".repeat(200) }]);
  const [first, second, third] = restore(raw, t);
  expect(first).toEqual(gone);
  expect(second).toEqual({ kind: "connected", at: t, read: false, n: 1, ref });
  expect(third.name).toHaveLength(80);
  // Each session is a notice of its own: nothing groups them.
  expect(addNotice([gone], { ...gone, at: t + 10 })).toHaveLength(2);
});
it("novidades só entre versões em ordem crescente", () => {
  expect(shouldShowNews(null, "1.4.0", null)).toBe(false);
  expect(shouldShowNews("1.1.0", "1.4.0", "1.1.0")).toBe(true);
  expect(shouldShowNews("1.1.0", "1.4.0", "1.4.0")).toBe(false);
  expect(shouldShowNews("1.4.1", "1.4.0", null)).toBe(false);
  expect(shouldShowNews("1.4.0", "1.4.0", null)).toBe(false);
});

it("novidades pela versão anterior do backend, inclusive para quem vem da 1.3.0", () => {
  const from130 = { current: "2.0.0", previous: "1.3.0", first_run: false };
  expect(newsDue(from130, null, null)).toBe(true);
  expect(newsDue(from130, "2.0.0", null)).toBe(false);
  expect(newsDue({ current: "2.0.0", previous: null, first_run: true }, null, null)).toBe(false);
  expect(newsDue({ current: "2.0.0", previous: "2.0.0", first_run: false }, null, null)).toBe(false);
  // Second run: the backend already recorded 2.0.0, but the screen never opened.
  expect(newsDue({ current: "2.0.0", previous: "2.0.0", first_run: false }, null, "2.0.0")).toBe(true);
  expect(newsDue({ current: "2.0.0", previous: "2.0.0", first_run: false }, "2.0.0", "2.0.0")).toBe(false);
  expect(newsDue({ current: "2.0.0", previous: "2.1.0", first_run: false }, null, null)).toBe(false);
});

it("uma versão só de correção não reabre as novidades que a pessoa já viu", () => {
  const fix = { current: "2.1.1", previous: "2.1.0", first_run: false };
  expect(newsDue(fix, "2.1.0", null, "2.1.0")).toBe(false);
  // Installed at 2.1.0: there was nothing new to tell, and a fix does not change that.
  expect(newsDue(fix, null, null, "2.1.0")).toBe(false);
  // Marked in 2.1.0 and never opened, or straight from 2.0.0: still owed.
  expect(newsDue(fix, null, "2.1.0", "2.1.0")).toBe(true);
  expect(newsDue({ ...fix, previous: "2.0.0" }, "2.0.0", null, "2.1.0")).toBe(true);
  expect(newsDue({ ...fix, previous: "2.1.1" }, "2.1.0", null, "2.1.0")).toBe(false);
});

it("espera um momento livre, mas não para sempre", () => {
  const calm = { hidden: false, dialog: false, busy: false };
  expect(newsMoment(calm, 0)).toBe("show");
  expect(newsMoment({ ...calm, busy: true }, 60_000)).toBe("wait");
  expect(newsMoment({ ...calm, busy: true }, NEWS_WAIT)).toBe("show");
  expect(newsMoment({ ...calm, dialog: true }, NEWS_WAIT)).toBe("wait");
  expect(newsMoment({ ...calm, hidden: true }, NEWS_GIVE_UP)).toBe("stop");
});

it("o histórico importado na primeira sincronização entra como lido", () => {
  const now = Date.parse("2026-12-21T12:00:00Z");
  const yesterday = new Date(now - 86400000).toISOString();
  const jobs = [
    { id: "a", state: "done", attempts: 1, finished_at: yesterday, created_at: yesterday },
    { id: "b", state: "failed", attempts: 2, finished_at: yesterday, created_at: yesterday },
    { id: "c", state: "downloading", attempts: 1, finished_at: null, created_at: yesterday },
    { id: "d", state: "done", attempts: 1, finished_at: new Date(now - maxAge - 1).toISOString(), created_at: yesterday },
  ] as unknown as Parameters<typeof importJobs>[0];
  const first = importJobs(jobs, new Map(), true, true, now);
  expect(first.entries.map((e) => [e.ref, e.kind, e.read])).toEqual([
    ["a", "download", true],
    ["b", "failure", true],
  ]);
  expect(first.entries[0].at).toBe(now - 86400000);
  // A history that already exists does not re-import the queue.
  expect(importJobs(jobs, new Map(), true, false, now).entries).toHaveLength(0);
  // Later changes arrive unread, once.
  const running = importJobs(jobs, first.state, false, false, now);
  expect(running.entries).toHaveLength(0);
  const finished = jobs.map((j) => (j.id === "c" ? { ...j, state: "done" } : j)) as typeof jobs;
  const later = importJobs(finished, running.state, false, false, now + 5000);
  expect(later.entries.map((e) => [e.ref, e.read, e.at])).toEqual([["c", false, now + 5000]]);
  expect(importJobs(finished, later.state, false, false, now + 9000).entries).toHaveLength(0);
});

it("counts separate arrival events once even when the review count stays flat", () => {
  const event: Notice = {
    kind: "newItems",
    ref: "11111111-1111-4111-8111-111111111111",
    read: false,
    at: Date.now(),
    n: 2,
  };
  const log = addNotice([], event);
  expect(addNotice(log, event)).toBe(log);
  expect(addNotice(log, { ...event, ref: "22222222-2222-4222-8222-222222222222" })).toHaveLength(2);
});
