import {DateField} from "../../ui/DateField";
import {invoke as invokeQueue} from "@tauri-apps/api/core";
import {Windowed} from "../../ui/Windowed";
import {FileAudio2,FileVideo2,FileImage,Scissors} from "../../ui/icons";
import {ExchangePanel} from "../../app/ExchangePanel";
import {connectedPhones,useMobile} from "../../stores/mobileStore";
import {PlanButtons} from "./Planning";
import { launchStudio } from "../studio/launch";
import { ScheduleJob } from "../studio/ScheduleJob";
import { errorActions, studioSources } from "./errorActions";
import { Cover } from "../../ui/Cover";
import { moved, useReorder } from "./reorder";
import { useWords } from "../../i18n/words";
import { ShareButton } from "../../app/MobileChip";
import { Smartphone } from "../../ui/icons";
import React, { useMemo, useState } from "react";
import { forPlatform } from "../../lib/platform";
import { AnimatePresence, motion, PresenceContext } from "motion/react";
import * as ContextMenu from "@radix-ui/react-context-menu";
import {
  AlertCircle,
  ChevronDown,
  Copy,
  ExternalLink,
  FolderOpen,
  GripVertical,
  Minus,
  Pause,
  Play,
  Plus,
  RotateCcw,
  Trash2,
  X,
} from "../../ui/icons";
import { api, copyEquivalentCommand, Job, type SpeedUnit } from "../../lib/ipc";
import {
  formatBytes,
  formatEta,
  formatSpeedPrimary,
} from "../../lib/format";
import { useAppStore } from "../../stores/appStore";
import { attempt, useQueueStore } from "../../stores/queueStore";
import { useReduceMotion } from "../../app/motion";
import "./queue.css";
import { formatDateTime } from "../../i18n";
import { useFileActions } from "../../ui/useFileActions";
import { useSettingsStore } from "../../stores/settingsStore";
import { useT } from "../../i18n";
import {
  Button,
  Disclosure,
  PlatformIcon,
  SPRING_UI,
  StableLabel,
  StripeProgress,
  Tooltip,
} from "../../ui/Primitives";

/** Icon-only buttons are square: 28 × 28, the height of a small button. */
const ICON: React.CSSProperties = { width: "var(--icon-btn)", padding: 0 };

function formatJobBadge(job: Job): string {
  if(job.local)return job.local.format.toUpperCase();
  if (job.spec.mode === "audio") {
    return job.spec.audio_format.toUpperCase();
  }
  const h = job.spec.max_height ? `${job.spec.max_height}p ` : "";
  const c =
    job.spec.video_profile === "compatible"
      ? "MP4"
      : job.spec.video_profile === "max_quality"
      ? "MKV"
      : job.spec.custom_container.toUpperCase();
  return `${h}${c}`;
}

/**
 * Animated stroke-dashoffset checkmark when a download finishes. It sits on the
 * thumbnail's corner so a finished row keeps the same geometry as the others.
 */
const AnimatedDoneCheck: React.FC = () => (
  <span
    aria-hidden="true"
    style={{
      position: "absolute",
      right: 3,
      bottom: 3,
      width: 16,
      height: 16,
      borderRadius: "50%",
      background: "var(--surface-1)",
      boxShadow: "0 0 0 1px var(--line)",
      display: "grid",
      placeItems: "center",
    }}
  >
  <svg width="12" height="12" viewBox="0 0 24 24" fill="none">
    <motion.path
      d="M5 13l4 4L19 7"
      stroke="var(--ok)"
      strokeWidth="3.4"
      strokeLinecap="round"
      strokeLinejoin="round"
      initial={{ pathLength: 0 }}
      animate={{ pathLength: 1 }}
      transition={{ duration: 0.35, ease: "easeOut" }}
    />
  </svg>
  </span>
);

function queueFail(w: (pt: string, en: string, es: string) => string) {
return {
  pause:w("Não foi possível pausar.","Couldn't pause.","No se pudo pausar."),
  resume:w("Não foi possível retomar.","Couldn't resume.","No se pudo reanudar."),
  retry:w("Não foi possível repetir.","Couldn't retry.","No se pudo reintentar."),
  cancel:w("Não foi possível cancelar.","Couldn't cancel.","No se pudo cancelar."),
  remove:w("Não foi possível remover da lista.","Couldn't remove from the list.","No se pudo quitar de la lista."),
  order:w("Não foi possível mudar a ordem.","Couldn't change the order.","No se pudo cambiar el orden."),
  clear:w("Não foi possível limpar os concluídos.","Couldn't clear finished jobs.","No se pudieron quitar las completadas."),
  keep:w("Não foi possível manter o original.","Couldn't keep the original.","No se pudo conservar el original."),
  discard:w("Não foi possível descartar o original.","Couldn't discard the original.","No se pudo descartar el original."),
  start:w("Não foi possível iniciar agora.","Couldn't start now.","No se pudo iniciar ahora."),
  limit:w("Não foi possível mudar o limite de tarefas.","Couldn't change the job limit.","No se pudo cambiar el límite de tareas."),
  copy:w("Não foi possível copiar o comando.","Couldn't copy the command.","No se pudo copiar el comando."),
};
}

type JobRowProps = {
  job: Job; selected: boolean; expanded: boolean; tail?: string[]; waitText?: string;
  discarding: boolean; copied: boolean; held: boolean; speedUnit: SpeedUnit; reduceMotion: boolean;
  onGrab(id: string, title: string, e: React.PointerEvent): void; onCopy(job: Job): void; onDiscardAsk(id: string | null): void;
};

/** The selection when the row is part of it, else just the row (read on demand: rows don't follow the selection list). */
function removalFor(id: string): string[] {
  const ids = useQueueStore.getState().selectedIds;
  return ids.includes(id) ? ids : [id];
}

/** One Queue row. Memoized: a progress event replaces only the job that moved, so only its row renders. */
const JobRow = React.memo(function JobRow({
  job, selected, expanded, tail, waitText, discarding, copied, held, speedUnit, reduceMotion,
  onGrab, onCopy, onDiscardAsk,
}: JobRowProps) {
  const t = useT();
  const w = useWords();
  const fail = queueFail(w);
  const files = useFileActions();
  const setActiveTab = useAppStore((s) => s.setActiveTab);
  const setPendingUrlToLoad = useAppStore((s) => s.setPendingUrlToLoad);
  const isSelected = selected;
  const isExpanded = expanded;
  const actions = errorActions(job);
  const primaryOut = job.outputs[0] ?? null;
  const waits = job.state === "queued" || job.state === "paused";
  const isActive =
    job.state === "downloading" ||
    job.state === "postprocessing" ||
    job.state === "workshop" ||
    job.state === "probing" ||
    job.state === "waiting_premiere";

  return (
    <ContextMenu.Root key={job.id}>
      <ContextMenu.Trigger asChild>
        <motion.div
          layout={!reduceMotion}
          data-job-row-id={job.id}
          data-held={held || undefined}
          data-selected={isSelected || undefined}
          initial={reduceMotion ? false : { opacity: 0, y: 8 }}
          animate={{ opacity: 1, y: 0 }}
          exit={reduceMotion ? { opacity: 0 } : { opacity: 0, scale: 0.98 }}
          transition={reduceMotion ? { duration: 0 } : SPRING_UI}
          onClick={(e) => useQueueStore.getState().toggleSelect(job.id, e.ctrlKey || e.metaKey)}
          className="op-panel"
          style={{
            contentVisibility: "auto", containIntrinsicSize:"auto 125px",
            padding: "10px 14px",
            borderColor:
              job.state === "failed"
                ? "var(--warn)"
                : isSelected
                ? "var(--text)"
                : "var(--line)",
            display: "flex",
            flexDirection: "column",
            gap: 8,
          }}
        >
          <div style={{ display: "flex", alignItems: "center", gap: 12 }}>
            {/* Reorder / Native File Drag-out Handle */}
            <Tooltip content={job.state === "done" && primaryOut ? forPlatform(t.queue.dragOut) : waits ? t.queue.dragReorder : null}>
            <div
              aria-hidden="true"
              onPointerDown={waits ? (e) => onGrab(job.id, job.title, e) : undefined}
              onMouseDown={(e) => {
                if (job.state === "done" && primaryOut) {
                  e.stopPropagation();
                  api.startFileDrag(primaryOut);
                }
              }}
              style={{
                color: "var(--text-3)",
                cursor: waits || (job.state === "done" && primaryOut) ? "grab" : "default",
                touchAction: waits ? "none" : undefined,
                display: "flex",
                alignItems: "center",
              }}
            >
              <GripVertical size={15} />
            </div>
            </Tooltip>

            {/* Thumbnail */}
            <div
              style={{
                width: 56,
                height: 36,
                borderRadius: 6,
                overflow: "hidden",
                background: "var(--surface-2)",
                border: "1px solid var(--line)",
                flexShrink: 0,
                position: "relative",
              }}
            >
              <Cover src={job.thumb_url} style={{ width: "100%", height: "100%", objectFit: "cover" }}>
                <div aria-hidden="true" style={{display:"grid",height:"100%",placeItems:"center",color:"var(--text-2)"}}>
                  {job.local&&["png","gif"].includes(job.local.format)?<FileImage size={17}/>:job.spec.mode==="audio"?<FileAudio2 size={17}/>:<FileVideo2 size={17}/>}
                </div>
              </Cover>
              {job.state === "done" && <AnimatedDoneCheck />}
            </div>

            {/* Title + Platform + Progress */}
            <div style={{ flex: 1, minWidth: 0, display: "flex", flexDirection: "column", gap: 5 }}>
              <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
                {job.local?<Scissors size={14} color="var(--accent-text)"/>:<PlatformIcon slug={job.source.icon_slug} color={job.source.brand_color} size={14}/>}
                <span
                  style={{
                    fontWeight: "var(--fw-action)",
                    fontSize: "var(--fs-base)",
                    overflow: "hidden",
                    textOverflow: "ellipsis",
                    whiteSpace: "nowrap",
                    flex: 1,
                  }}
                >
                  {job.playlist_index ? `${String(job.playlist_index).padStart(2, "0")} - ` : ""}
                  {job.delivery && <Smartphone size={12} style={{color:"var(--accent-text)",marginRight:5}}/>}{job.title}
                </span>
                <span className="queue-tag">
                  {formatJobBadge(job)}
                </span>
              </div>

              <StripeProgress
                pct={job.progress.pct}
                state={job.state}
                speedBps={job.progress.speed_bps}
                height={8}
              />

              <div
                style={{
                  display: "flex",
                  alignItems: "center",
                  justifyContent: "space-between",
                  fontSize: "var(--fs-sm)",
                  color: job.state === "failed" ? "var(--warn)" : "var(--text-2)",
                }}
              >
                <span>
                  {job.state === "failed"
                    ? job.error?.message_pt || t.queue.failedFallback
                    : job.progress.stage}
                </span>
                <div className="queue-figures">
                  {isActive && job.progress.speed_bps > 0 && (
                    <span>{formatSpeedPrimary(job.progress.speed_bps, speedUnit)}</span>
                  )}
                  {isActive && job.progress.eta_s !== null && (
                    <span>{t.queue.eta(formatEta(job.progress.eta_s))}</span>
                  )}
                  <span>
                    {job.progress.approximate ? "~" : ""}
                    {formatBytes(job.progress.total_bytes ?? job.estimated_bytes ?? job.progress.downloaded_bytes)}
                  </span>
                  <span className="queue-pct">{job.state === "done" ? 100 : Math.min(99, Math.floor(job.progress.pct * 100))}%</span>
                </div>
              </div>
              {["queued","paused"].includes(job.state)&&!!waitText&&<small style={{color:"var(--text-2)"}}>{waitText}</small>}
              {job.not_before && job.not_before>Date.now()/1000 && <small style={{color:"var(--text-2)",fontVariantNumeric:"tabular-nums"}}>{formatDateTime(job.not_before*1000)}</small>}
            </div>

            {/* Row Actions */}
            <div
              onClick={(e) => e.stopPropagation()}
              style={{ display: "flex", alignItems: "center", gap: 4, flexShrink: 0 }}
            >
              {(isActive || job.state === "queued") && (
                <Tooltip content={t.queue.pause}>
                  <Button size="sm" variant="secondary" style={ICON} aria-label={t.queue.pause} onClick={() => void attempt(() => api.pause(job.id), fail.pause)}>
                    <Pause size={13} />
                  </Button>
                </Tooltip>
              )}
              {job.state === "paused" && (
                <Tooltip content={t.queue.resume}>
                  <Button size="sm" variant="secondary" style={ICON} aria-label={t.queue.resume} onClick={() => void attempt(() => api.resume(job.id), fail.resume)}>
                    <Play size={13} />
                  </Button>
                </Tooltip>
              )}
              {job.state === "failed" && (
                <Tooltip content={t.queue.retry}>
                  <Button size="sm" variant="warn" style={ICON} aria-label={t.queue.retry} onClick={() => void attempt(() => api.retry(job.id), fail.retry)}>
                    <RotateCcw size={13} />
                  </Button>
                </Tooltip>
              )}
              {job.state === "done" && primaryOut && (
                <>
                  <ShareButton id={job.id} compact/>
                  {job.delivery?.temporary && <ShareButton id={job.id} save compact/>}
                  <Tooltip content={t.queue.openFile}>
                    <Button size="sm" variant="secondary" style={ICON} onClick={() => files.open(primaryOut)} aria-label={t.queue.openFile}>
                      <ExternalLink size={13} />
                    </Button>
                  </Tooltip>
                  <Tooltip content={t.queue.showInFolder}>
                    <Button
                      size="sm"
                      variant="secondary"
                      style={ICON}
                      aria-label={t.queue.showInFolder}
                      onClick={() => files.reveal(primaryOut)}
                    >
                      <FolderOpen size={13} />
                    </Button>
                  </Tooltip>
                </>
              )}
              {!["done", "canceled"].includes(job.state) && (
                <Tooltip content={t.queue.cancel}>
                  <Button size="sm" variant="ghost" style={ICON} aria-label={t.queue.cancel} onClick={() => void attempt(() => api.cancel(job.id), fail.cancel)}>
                    <X size={14} />
                  </Button>
                </Tooltip>
              )}
              <Tooltip content={t.queue.details}>
                <Button
                  size="sm"
                  variant="ghost"
                  style={ICON}
                  aria-label={t.queue.details}
                  aria-expanded={isExpanded}
                  onClick={() => useQueueStore.getState().setExpandedId(job.id)}
                >
                  {/* One chevron that turns, like every Disclosure in the app. */}
                  <ChevronDown size={14} className="queue-chevron" data-open={isExpanded} aria-hidden="true" />
                </Button>
              </Tooltip>
            </div>
          </div>

          {job.state==="failed"&&!!job.retained?.length&&<div className="retained-original" onClick={e=>e.stopPropagation()}>
            <small>{w("A Oficina falhou. O arquivo baixado foi guardado.","The Workshop failed. The downloaded file was kept.","El Taller falló. Se guardó el archivo descargado.")}</small>
            <Button size="sm" variant="secondary" onClick={()=>void attempt(()=>invokeQueue("keep_original",{jobId:job.id}),fail.keep)}>
              {w("Manter original","Keep original","Conservar original")}
            </Button>
            <Button size="sm" variant="ghost" onClick={()=>{
              if(!discarding){onDiscardAsk(job.id);return}
              onDiscardAsk(null);
              void attempt(()=>invokeQueue("discard_original",{jobId:job.id}),fail.discard);
            }}>
              <StableLabel options={[w("Descartar","Discard","Descartar"),w("Confirmar descarte","Confirm discard","Confirmar descarte")]}
                value={discarding?w("Confirmar descarte","Confirm discard","Confirmar descarte"):w("Descartar","Discard","Descartar")}/>
            </Button>
          </div>}
          {isExpanded && <div className="st-line" onClick={e=>e.stopPropagation()}>
          {["queued","paused"].includes(job.state)&&<><ScheduleJob job={job}/>{job.state==="queued"&&<Button size="sm" variant="ghost" onClick={()=>void attempt(()=>invokeQueue("start_once",{id:job.id}),fail.start)}>{w("Ignorar horário uma vez","Bypass schedule once","Omitir horario una vez")}</Button>}</>}
          {primaryOut&&job.state==="done"&&<Button size="sm" variant="secondary" onClick={()=>launchStudio([primaryOut])}>{w("Oficina","Workshop","Taller")}</Button>}
          </div>}
          {files.feedback(primaryOut)}
          {/* Expandable Details, Error Action & 300-line Monospace Log */}
          {isExpanded && (
            <div className="queue-details" onClick={(e) => e.stopPropagation()}>
              {job.error && (
                <div className="queue-error">
                  <div className="queue-error-text">
                    <AlertCircle size={16} aria-hidden="true" />
                    <div>
                      {/* A failed job already shows the message on its status line: here only the hint. */}
                      {job.state !== "failed" && <strong>{job.error.message_pt}</strong>}
                      {job.error.hint_pt && <span>{job.error.hint_pt}</span>}
                    </div>
                  </div>
                  <div className="queue-error-actions">
                    {actions.includes("cpu") && (
                      <Button
                        size="sm"
                        variant="warn"
                        onClick={() => void attempt(() => invokeQueue("retry_job_on_cpu", { id: job.id }), fail.retry)}
                      >
                        {w("Tentar na CPU", "Try on the CPU", "Intentar en la CPU")}
                      </Button>
                    )}
                    {actions.includes("login") && (
                      <Button
                        size="sm"
                        variant="warn"
                        onClick={() => setActiveTab("settings", "accounts")}
                      >
                        {t.queue.connectAccount}
                      </Button>
                    )}
                    {actions.includes("update_ytdlp") && (
                      <Button
                        size="sm"
                        variant="warn"
                        onClick={() =>
                          void attempt(async () => {
                            await api.updateYtdlp();
                            await api.retry(job.id);
                          }, fail.retry)
                        }
                      >
                        {t.queue.updateYtdlpRetry}
                      </Button>
                    )}
                    {/* A Workshop job has no link: it reopens the Workshop with its sources (errorActions).
                        Only one action gets the alert accent: "Try on the CPU" wins when it is there. */}
                    {(actions.includes("adjust") || actions.includes("studio")) && (
                      <Button
                        size="sm"
                        variant={actions.includes("cpu") ? "secondary" : "warn"}
                        onClick={() => {
                          if (actions.includes("studio")) {
                            launchStudio(studioSources(job));
                            return;
                          }
                          setPendingUrlToLoad(job.url);
                          setActiveTab("download");
                        }}
                      >
                        {t.queue.adjustOptions}
                      </Button>
                    )}
                    <Button size="sm" variant="secondary" onClick={() => void attempt(() => api.retry(job.id), fail.retry)}>
                      {t.queue.retry}
                    </Button>
                  </div>
                </div>
              )}

              <div className="queue-details-row">
                <span className="queue-path">
                  {t.queue.destination(job.outputs[0] || job.spec.output_root)}
                </span>
                <div className="queue-details-actions">
                  <Button size="sm" variant="secondary" onClick={() => onCopy(job)}>
                    <Copy size={13} aria-hidden="true" />
                    <StableLabel options={[t.queue.copyCommand, t.queue.copied]} value={copied ? t.queue.copied : t.queue.copyCommand} />
                  </Button>
                  <Button size="sm" variant="ghost" onClick={() => void attempt(() => api.removeJobs([job.id]), fail.remove)}>
                    <Trash2 size={13} aria-hidden="true" />
                    {t.queue.removeFromList}
                  </Button>
                </div>
              </div>

              {tail && tail.length > 0 && (
                <pre className="queue-log selectable">
                  {tail.join("\n")}
                </pre>
              )}
            </div>
          )}
        </motion.div>
      </ContextMenu.Trigger>

      <ContextMenu.Portal>
        <ContextMenu.Content className="op-panel queue-menu">
          {[
            primaryOut && {
              label: t.queue.openFile,
              onSelect: () => files.open(primaryOut),
            },
            primaryOut && {
              label: t.queue.showInFolder,
              onSelect: () => files.reveal(primaryOut),
            },
            {
              label: t.queue.copyCommand,
              onSelect: () => onCopy(job),
            },
            {
              label: t.queue.removeFromQueue,
              onSelect: () =>
                void attempt(() => api.removeJobs(removalFor(job.id)), fail.remove),
            },
          ]
            .filter(Boolean)
            .map((item: any) => (
              <ContextMenu.Item
                key={item.label}
                onSelect={item.onSelect}
                className="queue-menu-item"
              >
                {item.label}
              </ContextMenu.Item>
            ))}
        </ContextMenu.Content>
      </ContextMenu.Portal>
    </ContextMenu.Root>
  );
});

export const QueueTab: React.FC = () => {
  const t = useT();
  const w = useWords();
  // Transfers of every connected phone; the panel groups them by phone from two up.
  const paired=useMobile(s=>connectedPhones(s).length>0);
  const transfers=useMobile(s=>connectedPhones(s).reduce((n,p)=>n+(p.exchange?.batches.length??0),0));
  const jobs = useQueueStore((s) => s.jobs);
  const storageError=useQueueStore(s=>s.storageError);
  const issue=useQueueStore(s=>s.issue);
  const reduceMotion=useReduceMotion();
  const [discarding,confirmDiscard]=useState<string|null>(null);
  const fail = queueFail(w);
  const [waits,changeWaits]=React.useState<Record<string,string[]>>({});
  const waiting=jobs.some(j=>j.state==="queued"||j.state==="paused");
  React.useEffect(()=>{
    if(!waiting){changeWaits({});return}
    let live=true,timer:ReturnType<typeof setTimeout>;
    const update=async()=>{
      try{
        const reasons=await invokeQueue<Record<string,string[]>>("wait_reasons");
        if(live)changeWaits(reasons);
      }catch{/* The job state is still available when the IPC is offline. */}
      if(live)timer=setTimeout(update,2500);
    };
    void update();
    return ()=>{live=false;clearTimeout(timer)};
  },[waiting]);
  const [batchTime,setBatchTime]=useState("");
  // Bulk actions keep going past a failure and report what is left, with a retry for just those.
  const [bulkBusy,setBulkBusy]=useState(false);
  const runAll=async(ids:string[],run:(id:string)=>Promise<unknown>,text:string):Promise<void>=>{
    setBulkBusy(true);
    const failed:string[]=[];
    for(const id of ids){
      try{await run(id)}catch{failed.push(id)}
    }
    setBulkBusy(false);
    useQueueStore.setState({issue:failed.length?{text:text+" · "+failed.length,retry:()=>runAll(failed,run,text)}:null});
  };
  const selectedIds = useQueueStore((s) => s.selectedIds);
  const expandedId = useQueueStore((s) => s.expandedId);
  const expandedState=jobs.find(j=>j.id===expandedId)?.state;
  const [tail,setTail]=React.useState<{id:string;lines:string[]}>();
  React.useEffect(()=>{
    if(!expandedId||!expandedState)return;
    let alive=true;
    let timer:number|undefined;
    const refresh=async()=>{
      try{
        const lines=await invokeQueue<string[]>("job_log",{id:expandedId});
        if(alive)setTail({id:expandedId,lines});
      }catch{if(alive)setTail(undefined)}
      if(alive&&!["failed","done","canceled","paused","queued"].includes(expandedState))timer=window.setTimeout(refresh,1200);
    };
    void refresh();
    return ()=>{alive=false;window.clearTimeout(timer)};
  },[expandedId,expandedState]);

  const settings = useSettingsStore((s) => s.settings);
  const updateSettings = useSettingsStore((s) => s.updateSettings);
  const setActiveTab = useAppStore((s) => s.setActiveTab);
  const setPendingUrlToLoad = useAppStore((s) => s.setPendingUrlToLoad);

  const [copiedId, setCopiedId] = useState<string | null>(null);

  const sections = useMemo(() => {
    const active: Job[] = [];
    const waiting: Job[] = [];
    const doneToday: Job[] = [];
    const failed: Job[] = [];

    const startOfDay = new Date();
    startOfDay.setHours(0, 0, 0, 0);

    for (const j of jobs) {
      if (
        j.state === "downloading" ||
        j.state === "probing" ||
        j.state === "postprocessing" ||
        j.state === "workshop" ||
        j.state === "waiting_premiere"
      ) {
        active.push(j);
      } else if (j.state === "queued" || j.state === "paused") {
        waiting.push(j);
      } else if (j.state === "failed") {
        failed.push(j);
      } else if (j.state === "done" || j.state === "canceled") {
        const fin = j.finished_at ? new Date(j.finished_at) : new Date(j.created_at);
        if (fin >= startOfDay || doneToday.length < 30) {
          doneToday.push(j);
        }
      }
    }
    return { active, waiting, doneToday, failed };
  }, [jobs]);

  const playlistGroups = useMemo(() => {
    const map = new Map<string, { title: string; total: number; done: number; pctSum: number; paused:number; running:number; failed:number; canceled:number; local:boolean }>();
    for (const j of jobs) {
      if (!j.group_id) continue;
      const prev = map.get(j.group_id) || {
        title: j.group_title || t.queue.playlistFallback,
        total: 0,
        done: 0,
        pctSum: 0,paused:0,running:0,failed:0,canceled:0,local:!!j.local,
      };
      prev.total += 1;
      if (j.state === "done") prev.done += 1;
      else if(j.state==="paused")prev.paused++;
      else if(j.state==="failed")prev.failed++;
      else if(j.state==="canceled")prev.canceled++;
      else prev.running++;
      prev.pctSum += j.progress.pct;
      map.set(j.group_id, prev);
    }
    return map;
  }, [jobs, t]);

  const changeConcurrency = async (delta: number) => {
    const next = Math.max(1, Math.min(6, settings.global_concurrency + delta));
    await attempt(async () => {
      await api.setConcurrency(next);
      await updateSettings({ global_concurrency: next });
    }, fail.limit);
  };

  const scroller = React.useRef<HTMLDivElement>(null);
  const waitingIds = useMemo(() => sections.waiting.map((j) => j.id), [sections]);
  const reorder = useReorder(scroller, waitingIds, (id, before) => {
    const ids = moved(waitingIds, waitingIds, id, before) && moved(jobs.map((j) => j.id), waitingIds, id, before);
    if (ids) void attempt(() => api.reorder(ids), fail.order);
  });
  // The backend masks the command again: one saved before 2.0 can hold secrets.
  const copyCommand = React.useCallback(async (job: Job) => {
    if (!(await attempt(() => copyEquivalentCommand(job.id), fail.copy))) return;
    setCopiedId(job.id);
    setTimeout(() => setCopiedId(null), 1600);
  }, [fail.copy]);


  const rowFor = (job: Job) => (
    <JobRow key={job.id} job={job} selected={selectedIds.includes(job.id)} expanded={expandedId === job.id}
      tail={tail?.id === job.id ? tail.lines : undefined} waitText={waits[job.id]?.join(" · ") || undefined}
      discarding={discarding === job.id} copied={copiedId === job.id} held={reorder.heldId === job.id}
      speedUnit={settings.speed_unit} reduceMotion={reduceMotion}
      onGrab={reorder.grab} onCopy={copyCommand} onDiscardAsk={confirmDiscard} />
  );

  const renderGroupBlock = (title: string, items: Job[]) => {
    if (items.length === 0) return null;
    return (
      <div style={{ display: "flex", flexDirection: "column", gap: 8 }}>
        {/* Over the shader, the title sits on its own surface. */}
        <div className="font-display queue-group-title">
          {title} <span>({items.length})</span>
        </div>
        {items.length<24?<AnimatePresence initial={false} presenceAffectsLayout={false}>{items.map(rowFor)}</AnimatePresence>:
          // Cut off from the page's own presence: otherwise the page you left stays until every row has played its exit.
          <PresenceContext.Provider value={null}>
            <Windowed items={items} min={24} estimate={110} gap={8} rowKey={j=>j.id}>{rowFor}</Windowed>
          </PresenceContext.Provider>}
      </div>
    );
  };

  return (
    <div
      ref={scroller}
      style={{
        height: "100%",
        overflowY: "auto",
        padding: "18px 24px 24px",
        position: "relative",
        zIndex: 2,
      }}
    >
      {reorder.layer}
      <div data-natal-clear="" style={{ maxWidth: 940, margin: "0 auto", display: "flex", flexDirection: "column", gap: 14 }}>
        {storageError&&<div className="op-panel st-line" role="alert" style={{padding:12}}>
          <span>{w("A fila não pôde ser salva. Confira o espaço livre e a pasta do perfil.","The queue couldn't be saved. Check free space and the profile folder.","No se pudo guardar la cola. Revisa el espacio libre y la carpeta del perfil.")}</span>
          <Button size="sm" onClick={()=>void api.openDataFolder("roaming").catch(()=>{})}>{w("Mostrar pasta do perfil","Show profile folder","Mostrar carpeta del perfil")}</Button>
          <Button size="sm" variant="ghost" onClick={()=>useQueueStore.setState({storageError:false})}>{w("Fechar","Close","Cerrar")}</Button>
        </div>}
        {issue&&<div className="op-panel st-line" role="alert" style={{padding:12}}>
          <span>{issue.text}</span>
          <Button size="sm" disabled={bulkBusy} onClick={()=>void issue.retry()}>{w("Tentar de novo","Try again","Reintentar")}</Button>
          <Button size="sm" variant="ghost" onClick={()=>useQueueStore.setState({issue:null})}>{w("Fechar","Close","Cerrar")}</Button>
        </div>}
        <PlanButtons/>
        {selectedIds.length>1&&<Disclosure className="schedule-inline op-panel" summary={<>{w("Agendar seleção","Schedule selection","Programar selección")} · {selectedIds.length}</>}>
          <div className="st-line">
            <DateField w={w} value={batchTime} set={setBatchTime}/>
            <Button size="sm" disabled={bulkBusy||!!batchTime&&+new Date(batchTime)<=Date.now()} onClick={()=>{
              const at=batchTime?Math.floor(+new Date(batchTime)/1000):null;
              void runAll(jobs.filter(j=>selectedIds.includes(j.id)&&["paused","queued"].includes(j.state)).map(j=>j.id),
                id=>invokeQueue("schedule_job",{id,at}),
                w("Não foi possível agendar algumas tarefas.","Some jobs couldn't be scheduled.","No se pudieron programar algunas tareas."));
            }}><StableLabel options={[w("Aplicar","Apply","Aplicar"),w("Remover horário","Clear time","Quitar horario")]} value={batchTime?w("Aplicar","Apply","Aplicar"):w("Remover horário","Clear time","Quitar horario")}/></Button>
          </div>
        </Disclosure>}
        {paired&&<Disclosure className="op-panel queue-transfers" summary={<>{w("Transferências","Transfers","Transferencias")} · {transfers}</>}>
          <ExchangePanel/>
        </Disclosure>}
        {/* Queue Toolbar */}
        <div
          className="op-panel"
          style={{
            padding: "10px 14px",
            display: "flex",
            alignItems: "center",
            justifyContent: "space-between",
            flexWrap: "wrap",
            gap: 12,
          }}
        >
          <div className="queue-stepper">
            <span>{t.queue.concurrency}</span>
            <Button size="sm" variant="secondary" style={ICON} aria-label={w("Menos tarefas simultâneas","Fewer jobs at once","Menos tareas simultáneas")} onClick={() => changeConcurrency(-1)}>
              <Minus size={13} />
            </Button>
            <b aria-live="polite">
              {settings.global_concurrency}
            </b>
            <Button size="sm" variant="secondary" style={ICON} aria-label={w("Mais tarefas simultâneas","More jobs at once","Más tareas simultáneas")} onClick={() => changeConcurrency(1)}>
              <Plus size={13} />
            </Button>
          </div>

          <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
            <Button size="sm" variant="secondary" onClick={() => void attempt(api.pauseAll, fail.pause)}>
              <Pause size={13} aria-hidden="true" />
              {t.queue.pauseAll}
            </Button>
            <Button size="sm" variant="secondary" onClick={() => void attempt(api.resumeAll, fail.resume)}>
              <Play size={13} aria-hidden="true" />
              {t.queue.resumeAll}
            </Button>
            <Button size="sm" variant="ghost" onClick={() => void attempt(api.clearCompleted, fail.clear)}>
              <Trash2 size={13} aria-hidden="true" />
              {t.queue.clearDone}
            </Button>
          </div>
        </div>

        {/* Playlist Group Summary Headers */}
        {Array.from(playlistGroups.entries()).map(([gid, g]) => (
          <div
            key={gid}
            className="op-panel"
            style={{
              padding: "10px 14px",
              display: "flex",
              alignItems: "center",
              justifyContent: "space-between",
              gap: 14,
            }}
          >
            <div style={{ flex: 1, minWidth: 0 }}>
              <div style={{ fontSize: "var(--fs-md)", fontWeight: "var(--fw-strong)" }}>
                {g.local?w("Oficina","Workshop","Taller")+" · "+g.done+"/"+g.total:t.queue.playlistSummary(g.title, g.done, g.total)}
              </div>
              <div style={{ marginTop: 6 }}>
                {g.failed>0&&<small>{g.failed} · {w("Falhas","Failed","Fallidas")}</small>}
                {g.canceled>0&&<small> {g.canceled} · {w("Cancelados","Canceled","Canceladas")}</small>}
                <StripeProgress
                  pct={g.total > 0 ? g.pctSum / g.total : 0}
                  state={g.running?"downloading":g.paused?"paused":g.failed?"failed":g.canceled?"canceled":"done"}
                  speedBps={0}
                  height={6}
                />
              </div>
            </div>
            {g.failed>0&&<Button size="sm" variant="secondary" disabled={bulkBusy} onClick={()=>void runAll(
              jobs.filter(j=>j.group_id===gid && j.state==="failed").map(j=>j.id),api.retry,
              w("Não foi possível repetir algumas falhas.","Some failed jobs couldn't be retried.","No se pudieron reintentar algunos fallos."),
            )}>{w("Repetir falhas","Retry failed","Reintentar fallidos")} · {g.failed}</Button>}
            {(g.running>0||g.paused>0)&&<Button size="sm" variant="secondary"
              onClick={() => void attempt(() => (g.paused && !g.running ? api.resumeGroup(gid) : api.pauseGroup(gid)), g.paused && !g.running ? fail.resume : fail.pause)}>
              <StableLabel options={[t.queue.pauseGroup, t.queue.resumeGroup]} value={g.paused && !g.running ? t.queue.resumeGroup : t.queue.pauseGroup} />
            </Button>}
          </div>
        ))}

        {/* Empty State */}
        {jobs.length === 0 ? (
          <div
            className="op-panel"
            style={{
              padding: "56px 24px",
              textAlign: "center",
              display: "flex",
              flexDirection: "column",
              alignItems: "center",
              gap: 12,
            }}
          >
            <div style={{ fontSize: "var(--fs-lg)", color: "var(--text-2)" }}>
              {t.queue.empty}
            </div>
            <Button variant="primary" onClick={() => setActiveTab("download")}>
              {t.queue.goToDownload}
            </Button>
          </div>
        ) : (
          <>
            {renderGroupBlock(t.queue.groups.active, sections.active)}
            {renderGroupBlock(t.queue.groups.failed, sections.failed)}
            {renderGroupBlock(t.queue.groups.waiting, sections.waiting)}
            {renderGroupBlock(t.queue.groups.doneToday, sections.doneToday)}
          </>
        )}
      </div>
    </div>
  );
};
