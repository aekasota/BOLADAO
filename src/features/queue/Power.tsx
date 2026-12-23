import React, { useEffect } from "react";
import { invoke } from "@tauri-apps/api/core";
import { create } from "zustand";
import { useQueueStore } from "../../stores/queueStore";
import { useLimiterStore } from "../../stores/limiterStore";
import { connectedPhones, useMobile } from "../../stores/mobileStore";
import { useWords } from "../../i18n/words";
import { useT } from "../../i18n";
import { Button, Disclosure, StableLabel } from "../../ui/Primitives";
import "./power.css";
import { Job } from "../../lib/ipc";
export type Action = "sleep" | "off";
export type PowerState = State;
type State = {
  action?: Action;
  id?: string;
  simulated?: boolean;
  ids: string[];
  known: string[];
  deadline?: number;
  result?: "cancel" | "simulated";
  seconds: number;
  /** The queue finished while nobody could see the countdown: waits for a confirmation. */
  held?: boolean;
};
const empty: State = {
  ids: [],
  id: undefined,
  simulated: true,
  known: [],
  seconds: 60,
  deadline: undefined,
  action: undefined,
  result: undefined,
  held: undefined,
};
const usePower = create<State>(() => empty);
/**
 * `blocked` is a conflict (phone transfer) and cancels. `away` (hidden window, Game Mode) never
 * cancels and never counts down silently: the plan waits, and a finished queue asks first.
 */
export function advance(plan: State, jobs: Job[], now: number, blocked: boolean, away = false): State {
  if (!plan.action) return plan;
  const linked = jobs.filter((j) => plan.ids.includes(j.id));
  if (
    blocked ||
    !linked.length ||
    linked.length !== plan.ids.length ||
    jobs.some((j) => !plan.known.includes(j.id)) ||
    linked.some((j) => ["failed", "paused", "canceled"].includes(j.state))
  )
    return { ...empty, result: "cancel" };
  if (linked.some((j) => j.state !== "done")) return { ...plan, deadline: undefined, seconds: 60 };
  if (away || plan.held) return { ...plan, held: true, deadline: undefined, seconds: 60 };
  const deadline = plan.deadline ?? now + 60000;
  if (now >= deadline) return { ...empty, result: "simulated" };
  return { ...plan, deadline, seconds: Math.ceil((deadline - now) / 1000) };
}
/** An open phone connection, with any number of phones, holds the plan: a transfer may start at any time. */
function blocked() {
  return !!useMobile.getState().url;
}
/** `tick_power` answer while the plan is held: no countdown runs (power.rs). */
const HELD = -2;
type Tick = (args: { id: string; stop: boolean; hold: boolean }) => Promise<number>;
/**
 * One poll of the backend. Away from the screen (hidden, minimized, Game Mode) the plan is always
 * held, so the backend keeps it without a countdown; a queue that finished away from the screen
 * stays held until the person confirms.
 */
export async function step(
  current: State,
  jobs: Job[],
  now: number,
  env: { blocked: boolean; away: boolean },
  tick: Tick,
): Promise<State> {
  const id = current.id ?? "";
  const validate = advance(current, jobs, now, env.blocked, env.away);
  const stop = validate.result === "cancel";
  const hold = !stop && (!!validate.held || env.away);
  let seconds: number;
  try {
    seconds = await tick({ id, stop, hold });
  } catch {
    return { ...empty, result: "cancel" };
  }
  if (stop) return { ...empty, result: "cancel" };
  if (seconds === HELD) return { ...current, held: !!validate.held, seconds: 60, deadline: undefined };
  if (hold) {
    // A backend that ignored the hold would count down unseen: stop instead of ever suspending.
    await tick({ id, stop: true, hold: false }).catch(() => {});
    return { ...empty, result: "cancel" };
  }
  if (seconds === 0) return { ...empty, result: current.simulated ? "simulated" : undefined };
  return {
    ...current,
    held: false,
    seconds: seconds < 0 ? 60 : seconds,
    deadline: seconds < 0 ? undefined : now + seconds * 1000,
  };
}
/** What stays after a poll that began at `current`, when the plan is now `latest`. */
export function settle(current: State, latest: State, next: State): State {
  // A confirmation pressed during the poll wins over the held answer. It only exists if the poll
  // began held: `held` is also false in every ordinary poll before the queue ends.
  return current.held && latest.held === false && next.held ? { ...next, held: false } : next;
}
function away() {
  return document.hidden || useLimiterStore.getState().gameMode.active;
}
async function cancel() {
  const id = usePower.getState().id;
  usePower.setState(empty);
  if (id) await invoke("tick_power", { id, stop: true }).catch(() => {});
}
export function PowerChoices() {
  const [simulated, mode] = React.useState<boolean>();
  const [arming, busy] = React.useState(false);
  useEffect(() => {
    void invoke<boolean>("power_simulated")
      .then(mode)
      .catch(() => {});
  }, []);
  const w = useWords(),
    plan = usePower(),
    jobs = useQueueStore((s) => s.jobs),
    phones = useT().phones;
  // Read here so the choice updates when the connection opens or closes, or a phone joins.
  const connected = useMobile((s) => (s.url ? connectedPhones(s).length : -1));
  const waiting = jobs.filter((j) => !["done", "failed", "canceled"].includes(j.state));
  const eligible =
    waiting.length > 0 &&
    waiting.every((j) => !j.delivery && !j.not_before && j.state !== "paused") &&
    connected < 0 &&
    !away();
  const why = !waiting.length
    ? w("Inicie uma fila para escolher.", "Start a queue to choose.", "Inicia una cola para elegir.")
    : connected >= 0
      ? phones.powerBlocked(connected)
      : useLimiterStore.getState().gameMode.active
        ? w("Saia do Modo Jogo para escolher.", "Leave Game Mode to choose.", "Sal del Modo Juego para elegir.")
        : !eligible
          ? w(
              "Retome as tarefas pausadas e tire os horários e envios ao celular para escolher.",
              "Resume paused jobs and clear schedules and phone deliveries to choose.",
              "Reanuda las tareas pausadas y quita los horarios y envíos al teléfono para elegir.",
            )
          : "";
  return (
    <Disclosure
      summary={
        !simulated
          ? w("Ao concluir", "When finished", "Al terminar")
          : w("Ao concluir · simulação", "When finished · simulation", "Al terminar · simulación")
      }
    >
      <p>
        {!simulated
          ? w(
              "Vale só para esta fila. A ação começa depois de 60 s e pode ser cancelada aqui ou na bandeja.",
              "Only for this queue. Cancel the 60-second countdown here or in the tray.",
              "Solo para esta cola. Cancela los 60 segundos aquí o en la bandeja.",
            )
          : w(
              "Esta prévia testa a contagem de 60 segundos sem alterar a energia. Inicie uma fila local e feche a conexão com o celular.",
              "This preview tests a 60-second countdown without changing power. Start a local queue and close the phone connection.",
              "La vista previa prueba 60 segundos sin cambiar la energía. Inicia una cola local y cierra la conexión con el teléfono.",
            )}
      </p>
      <div className="st-line">
        {(["sleep", "off"] as const).map((action) => (
          <button
            key={action}
            aria-pressed={plan.action === action}
            disabled={!eligible || arming || simulated === undefined}
            onClick={async () => {
              const ids = waiting.map((j) => j.id);
              busy(true);
              try {
                const id = await invoke<string>("arm_power", { action, ids });
                usePower.setState({ ...empty, id, action, simulated, known: jobs.map((j) => j.id), ids });
              } catch {
                usePower.setState({ ...empty, result: "cancel" });
              } finally {
                busy(false);
              }
            }}
          >
            {action === "off" ? w("Desligar", "Shut down", "Apagar") : w("Suspender", "Sleep", "Suspender")}
          </button>
        ))}
        <button aria-pressed={!plan.action} onClick={cancel}>{w("Não fazer nada", "Do nothing", "No hacer nada")}</button>
      </div>
      {why && <small>{why}</small>}
    </Disclosure>
  );
}
export function PowerNotice() {
  const plan = usePower(),
    w = useWords();
  useEffect(() => {
    if (!plan.id || !plan.action) return;
    const id = plan.id;
    let polling = false;
    const tick = async () => {
      const current = usePower.getState();
      if (current.id !== id || polling) return;
      polling = true;
      try {
        const next = await step(
          current,
          useQueueStore.getState().jobs,
          Date.now(),
          { blocked: blocked(), away: away() },
          (args) => invoke<number>("tick_power", args),
        );
        const latest = usePower.getState();
        if (latest.id === id) usePower.setState(settle(current, latest, next));
      } finally {
        polling = false;
      }
    };
    const timer = setInterval(tick, 1000);
    document.addEventListener("visibilitychange", tick);
    void tick();
    return () => {
      clearInterval(timer);
      document.removeEventListener("visibilitychange", tick);
    };
  }, [plan.id, plan.action]);
  if (!plan.action && !plan.result) return null;
  const label = plan.result === "simulated"
    ? w("Simulação concluída", "Simulation finished", "Simulación finalizada")
    : plan.result === "cancel"
      ? w("Contagem cancelada", "Countdown canceled", "Cuenta cancelada")
      : (plan.simulated ? w("Simulação", "Simulation", "Simulación") : w("Ao concluir", "When finished", "Al terminar")) +
        " · " +
        (plan.action === "sleep" ? w("Suspender", "Sleep", "Suspender") : w("Desligar", "Shut down", "Apagar")) +
        (plan.held ? " · " + w("aguardando sua confirmação", "waiting for your confirmation", "esperando tu confirmación") : "");
  // Screen readers hear the state when it changes, not every second of the countdown.
  const counting = !plan.result && !plan.held && !!plan.deadline;
  return (
    <div className="op-panel st-line power-notice">
      <span role="status">{label + (counting ? " · " + w("contagem de 60 s", "60 s countdown", "cuenta de 60 s") : "")}</span>
      {counting && (
        <span className="font-mono-num" aria-hidden="true">
          {plan.seconds}{"\u00a0"}s
        </span>
      )}
      {plan.held && !plan.result && (
        <Button variant="primary" size="sm" onClick={() => usePower.setState({ held: false })}>
          {w("Continuar", "Continue", "Continuar")}
        </Button>
      )}
      <Button variant="secondary" size="sm" onClick={cancel}>
        <StableLabel options={[w("Fechar", "Close", "Cerrar"), w("Cancelar", "Cancel", "Cancelar")]} value={plan.result ? w("Fechar", "Close", "Cerrar") : w("Cancelar", "Cancel", "Cancelar")} />
      </Button>
    </div>
  );
}
