import {DateField} from "../../ui/DateField";
import React, { useEffect, useState } from "react";
import { useLimiterStore } from "../../stores/limiterStore";
import { ChevronLeft, ChevronRight, Clock3, ListPlus, Rss } from "../../ui/icons";
import { Button, Disclosure, NumberField, Toggle } from "../../ui/Primitives";
import { CommitNumber } from "../../app/CommitNumber";
import { formatDate, formatDateTime, formatDecimal } from "../../i18n";
import { invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import { useQueueStore } from "../../stores/queueStore";
import { api, AppSettings, DownloadSpec, ProbeResult, PlaylistEntryPreview, safeListen } from "../../lib/ipc";
import { useWords } from "../../i18n/words";
import { rootFor, useSettingsStore } from "../../stores/settingsStore";
import { PLATFORM } from "../../lib/platform";

import {
  backfill,
  nextCheck,
  checkFollow,
  Follow,
  FollowFailure,
  followOf,
  identity,
  loadFollows,
  saveFollow,
  reviewFollow,
  useFollows,
} from "./follows";

export function showTools(screen: string) {
  window.dispatchEvent(new CustomEvent("tools-view", { detail: screen }));
}
export function FollowButton({ probe, spec }: { probe: ProbeResult; spec: DownloadSpec }) {
  const w = useWords(),
    state = useFollows(),
    id = probe.classification.platform_id + ":" + (probe.id || probe.url);
  return (
    <Button
      size="sm"
      variant="secondary"
      disabled={!state.loaded || !probe.entries.length}
      onClick={async () => {
        // A failed save is listed in Following, with "Try again".
        if (!state.items.some((f) => f.id === id))
          await saveFollow(id, followOf(probe, spec, Date.now())).catch(() => {});
        showTools("sources");
      }}
    >
      <Rss size={13} />
      {state.items.some((f) => f.id === id)
        ? w("Acompanhando", "Following", "Siguiendo")
        : w("Acompanhar", "Follow", "Seguir")}
    </Button>
  );
}
export function PlanButtons() {
  const w = useWords(),
    pending = useFollows((s) => s.items.reduce((n, f) => n + (f.pendingCount??f.pending.length), 0));
  return (
    <div className="st-line">
      <Button size="sm" variant="secondary" onClick={() => showTools("time")}>
        <Clock3 size={13} />
        {w("Agenda", "Schedule", "Horario")}
      </Button>
      <Button size="sm" variant="secondary" onClick={() => showTools("sources")}>
        <Rss size={13} />
        {w("Acompanhamentos", "Following", "Seguimiento")}
        {pending ? " · " + pending : ""}
      </Button>
    </div>
  );
}
export function useChecks() {
  useEffect(() => {
    void loadFollows();
    let mounted=true;
    // safeListen: outside Tauri (browser preview, QA) it returns a no-op instead of throwing.
    const off=safeListen("follow:changed",()=>{if(mounted)void loadFollows(true)});
    return ()=>{mounted=false;void off.then(dispose=>dispose()).catch(()=>{})};
  }, []);
}
function Weekdays({days=[],change}:{days?:number[];change:(days:number[])=>void}){
  const w=useWords();
  const labels=w("Dom Seg Ter Qua Qui Sex Sáb","Sun Mon Tue Wed Thu Fri Sat","Dom Lun Mar Mié Jue Vie Sáb").split(" ");
  return <div role="group" aria-label={w("Dias da semana","Days of the week","Días de la semana")} className="weekdays">
    {[1,2,3,4,5,6,0].map(d=><button type="button" key={d} aria-pressed={days.includes(d)}
     onClick={()=>change(days.includes(d)?days.filter(v=>v!==d):[...days,d])}>{labels[d]}</button>)}
  </div>;
}
function FollowRow({ f }: { f: Follow }) {
  const w = useWords(),
    busy = useFollows((s) => !!s.busy),
    [confirm, ask] = useState(false);
  const presets = useSettingsStore((s) => s.presets);
  const [since, from] = useState(f.since??""),
    [proposal, suggest] = useState<PlaylistEntryPreview[]>(),
    [checking, loading] = useState(false),
    [issue, problem] = useState(false);
  const [page,setPage]=useState<{start:number;count:number;next:number|null;anchor:string|null}>();
  const generation=React.useRef(0);
  const jobs=useQueueStore(s=>s.jobs);
  const future=jobs.filter(j=>j.collection_url===f.url&&j.state==="queued");
  const [hold,holdFuture]=useState(false);
  const remove=async()=>{
    if(!confirm){ask(true);return}
    // A failed removal is reported by saveFollow, with its own retry.
    if(!await saveFollow(f.id,null).then(()=>true,()=>false)||!hold)return;
    const pause=()=>Promise.all(future.map(j=>api.pause(j.id)));
    await pause().catch(()=>useFollows.setState({error:{kind:"save",retry:pause}}));
  };
  type Cursor=[number,number];
  type Page={items:PlaylistEntryPreview[];next?:Cursor;version?:string};
  const [cursors,turn]=useState<Cursor[]>([]);
  const [visible,setPendingPage]=useState<Page>();
  const [reviewChanged,showReviewChange]=useState(false);
  const total=f.pendingCount??f.pending.length;
  const pageCount=Math.ceil(total/30);
  const current=cursors.length;
  useEffect(()=>{
    let live=true;
    setPendingPage(undefined);
    if(!total||current>=pageCount){if(current)turn([]);return}
    void invoke<Page>("follow_page",{id:f.id,after:cursors[current-1]}).then(result=>{
      if(!live)return;
      if(!result.items.length&&current)turn([]);
      else setPendingPage({...result,version:f.reviewVersion});
    }).catch(()=>{if(live)problem(true)});
    return ()=>{live=false};
  },[cursors,f,total]);
  useEffect(()=>{
    generation.current++;
    setPage(undefined);suggest(undefined);loading(false);problem(false);
    return ()=>{generation.current++};
  },[f.id,f.url,f.include,f.exclude,f.shorts,f.live,f.premieres,f.max,f.min,since]);
  const review = async (start=1) => {
    const request=++generation.current;
    loading(true);
    problem(false);
    try {
      const p = await invoke<{entries:PlaylistEntryPreview[];count:number;first:string;anchor:string|null;next:number|null}>("refresh_collection", { url: f.url,start });
      if(request!==generation.current)return;
      if(start===page?.next && page.anchor!==p.first){
        setPage(undefined);suggest(undefined);throw Error("shifted");
      }
      const owned = await invoke<boolean[]>("owned_items", { urls: p.entries.map((v) => v.url),spec:f.spec });
      if(request!==generation.current)return;
      suggest(backfill(f, p.entries, owned, since));
      setPage({start,count:p.count,next:p.next,anchor:p.anchor});
    } catch {
      if(request===generation.current)problem(true);
    } finally {
      if(request===generation.current)loading(false);
    }
  };
  const save = (patch: Partial<Follow>) => void saveFollow(f.id, patch).catch(() => {});
  const schedule=(patch: Partial<Follow>)=>save({...patch,failures:0,failed:false,next:nextCheck({...f,...patch},Date.now())});
  const fields = [
    ["interval", w("Intervalo (min)", "Interval (min)", "Intervalo (min)")],
    ["min", w("Mínimo (s)", "Minimum (s)", "Mínimo (s)")],
    ["max", w("Máximo (s)", "Maximum (s)", "Máximo (s)")],
  ] as const;
  return (
    <div className="tools-row">
      <label>
        {w("Origem", "Source", "Origen")}
        <input spellCheck={false} autoCorrect="off" value={f.title} onChange={(e) => save({ title: e.target.value })} />
      </label>
      <small>
        {f.seenCount??f.seen.length} {w("vistos", "seen", "vistos")} · {f.spec.mode === "audio" ? w("Áudio", "Audio", "Audio") : w("Vídeo", "Video", "Video")} · {f.spec.output_root}
      </small>
      <small>
        {w("Última consulta", "Last check", "Última consulta")} · {f.last ? formatDateTime(f.last) : "—"} ·{" "}
        {f.paused
          ? w("Pausado", "Paused", "En pausa")
          : w("Próxima", "Next", "Próxima") + " " + formatDateTime(f.next)}
      </small>
      {f.cursor&&<small className="font-mono-num" role="status">{w("Salvo até o item","Saved through item","Guardado hasta el elemento")} {f.cursor.start-1} · {w("Próxima página","Next page","Página siguiente")} {1+(f.cursor.start-1)/100}</small>}
      {!f.cursor&&f.positions!==undefined&&<small>{f.positions} {w("posições conferidas","positions checked","posiciones revisadas")}</small>}
      {f.failed && (
        <span role="alert">
          {f.reason==="http_429"?w("Limite do serviço. Aguarde a próxima consulta.","Rate limited. Wait for the next check.","Límite del servicio. Espera la siguiente consulta."):
          f.reason==="auth_required"?w("Entre na conta em Ajustes → Contas e retome a origem.","Sign in under Settings → Accounts and resume the source.","Inicia sesión en Ajustes → Cuentas y reanuda el origen."):
          f.reason==="shifted"?w("A ordem mudou. A próxima consulta recomeça do início.","The order changed. The next check starts from the beginning.","Cambió el orden. La siguiente consulta empezará desde el principio."):
          f.reason==="timeout"?w("O site demorou para responder. A próxima consulta tenta de novo.","The site took too long to respond. The next check will try again.","El sitio tardó en responder. La próxima consulta lo intentará de nuevo."):
          w(
            "Falha na consulta. Histórico preservado.",
            "Check failed. History kept.",
            "Consulta fallida. Historial conservado.",
          )}
        </span>
      )}
      <div className="st-line">
        <button disabled={busy || f.paused || (f.retryAt??0)>Date.now()} onClick={() => checkFollow(f.id)}>
          {busy?"…":f.cursor?w("Continuar consulta","Continue check","Continuar consulta"):w("Verificar agora", "Check now", "Verificar ahora")}
        </button>
        <button onClick={() => save({ paused: !f.paused })}>
          {f.paused ? w("Retomar", "Resume", "Reanudar") : w("Pausar", "Pause", "Pausar")}
        </button>
        <button onClick={()=>void remove()}>
          {confirm
            ? w("Confirmar remoção", "Confirm removal", "Confirmar eliminación")
            : w("Remover", "Remove", "Quitar")}
        </button>
      </div>
      {confirm&&<div className="st-line">
        {future.length>0&&<Toggle checked={hold} onChange={holdFuture} label={w("Pausar tarefas na fila","Pause queued jobs","Pausar tareas en cola")+" · "+future.length}/>}
        <button onClick={()=>ask(false)}>{w("Cancelar","Cancel","Cancelar")}</button>
      </div>}
      {f.baseline&&<small>{w("Registrando itens existentes. Nenhum download será iniciado.","Recording existing items. No downloads will start.","Registrando los elementos existentes. No se iniciará ninguna descarga.")}</small>}
      {!!f.unknown&&<small>{f.unknown} · {w("Sem data ou duração para aplicar os filtros. Serão reavaliados.","Date or duration missing for the filters. These items will be checked again.","Faltan la fecha o la duración para los filtros. Se volverán a revisar.")}</small>}
      <FollowHistory id={f.id} pending={total}/>
      <Disclosure summary={w("Regras e filtros", "Rules and filters", "Reglas y filtros")}>
        <small>{w("Escolha dias para usar um horário semanal. Sem seleção, vale o intervalo.", "Select days for a weekly time. Leave empty to use the interval.", "Elige días para un horario semanal. Sin selección se usa el intervalo.")}</small>
        <Weekdays days={f.days} change={days=>schedule({days})}/>
        {!!f.days?.length && <label>{w("Hora local","Local time","Hora local")} <DateField w={w} kind="time" allowClear={false} value={display(f.at??540)} set={value=>schedule({at:minutes(value)??540})}/></label>}
        <div className="st-pair">
          {fields.filter(([k])=>k!=="interval" || !f.days?.length).map(([k, label]) => (
            <label key={k}>
              {label}
              <CommitNumber
                label={label}
                value={f[k]}
                min={k === "interval" ? 15 : 0}
                max={k === "interval" ? 10080 : 86400}
                commit={(n) => save({ [k]: n, ...(k === "interval" ? { next: Date.now() + n * 60000 } : {}) })}
              />
            </label>
          ))}
          <label>
            {w("Incluir termo", "Include term", "Incluir término")}
            <input spellCheck={false} value={f.include} onChange={(e) => save({ include: e.target.value })} />
          </label>
          <label>
            {w("Excluir termo", "Exclude term", "Excluir término")}
            <input spellCheck={false} value={f.exclude} onChange={(e) => save({ exclude: e.target.value })} />
          </label>
        </div>
        <Toggle checked={f.shorts} onChange={(shorts) => save({ shorts })} label="Shorts" />
        <Toggle
          checked={f.live}
          onChange={(live) => save({ live })}
          label={w("Ao vivo", "Live", "En vivo")}
        />
        <Toggle
          checked={f.premieres??f.live} onChange={premieres=>save({premieres})} label={w("Estreias","Premieres","Estrenos")}/>
        <Toggle
          checked={f.automatic}
          onChange={(automatic) => save({ automatic })}
          label={w(
            "Baixar pendentes e novidades na próxima consulta",
            "Download pending and new items on next check",
            "Descargar pendientes y novedades en la próxima consulta",
          )}
        />
      </Disclosure>
      <Disclosure summary={w("Destino e itens anteriores", "Destination and past items", "Destino y elementos anteriores")}>
        <button
          onClick={async () => {
            const dir = await open({ directory: true });
            if (dir) save({ spec: { ...f.spec, output_root: dir } });
          }}
        >
          {w("Alterar pasta", "Change folder", "Cambiar carpeta")}
        </button>
        <div className="st-line">
          {f.presetId&&!presets.some(p=>p.id===f.presetId)&&<small role="alert">{w("Preset removido. A configuração dele continua salva aqui. Escolha outro para atualizar.","Preset removed. Its settings are still saved here. Choose another to update.","Preset eliminado. Su configuración sigue guardada aquí. Elige otro para actualizar.")}</small>}
          {presets.map((p) => (
            <button
              key={p.id}
              aria-pressed={
                f.presetId ? f.presetId===p.id : p.spec.mode === f.spec.mode &&
                p.spec.audio_format === f.spec.audio_format &&
                p.spec.video_profile === f.spec.video_profile
              }
              onClick={() =>
                save({presetId:p.id, spec: { ...p.spec, output_root: f.spec.output_root, extra_ytdlp_args: [] } })
              }
            >
              {p.name}
            </button>
          ))}
        </div>
        <small>
          {w(
            "Por padrão, só novidades. A data exclui itens sem data conhecida.",
            "New items only by default. A date excludes undated entries.",
            "Solo novedades de forma predeterminada. Una fecha excluye los elementos sin fecha.",
          )}
        </small>
        <label>
          {w("Desde · histórico e novidades", "Since · history and new items", "Desde · historial y novedades")}
          <DateField w={w} kind="date"
            value={since}
            set={(value) => {
              from(value);
              save({since:value});
              suggest(undefined);
            }}
          />
        </label>
        <button disabled={checking || busy} onClick={()=>void review()}>
          {w("Buscar o que falta na Biblioteca", "Find what's missing from the Library", "Buscar lo que falta en la Biblioteca")}
        </button>
        {checking&&<small role="status">{w("Consultando página…","Checking page…","Consultando página…")}</small>}
        {page&&<div className="st-line">
          <Button size="sm" variant="secondary" aria-label={w("Página anterior","Previous page","Página anterior")} disabled={busy||checking||page.start===1} onClick={()=>void review(Math.max(1,page.start-100))}><ChevronLeft size={14}/></Button>
          <span className="font-mono-num">{page.start}–{page.start+page.count-1}</span>
          <Button size="sm" variant="secondary" aria-label={w("Próxima página","Next page","Página siguiente")} disabled={busy||checking||!page.next} onClick={()=>page.next&&void review(page.next)}><ChevronRight size={14}/></Button>
        </div>}
        {issue && (
          <small role="alert">
            {w("Consulta indisponível", "Check unavailable", "Consulta no disponible")}
          </small>
        )}
        {proposal && (
          <>
            <small>
              {proposal.length} ·{" "}
              {w(
                "Incluir para revisão desativa a automação.",
                "Adding for review disables automation.",
                "Añadir para revisar desactiva la automatización.",
              )}
            </small>
            <button
              disabled={busy || checking || !proposal.length}
              onClick={() => {
                void reviewFollow(f.id,proposal,"add");
                suggest(undefined);
              }}
            >
              {w("Incluir para revisão", "Add for review", "Añadir para revisar")}
            </button>
          </>
        )}
      </Disclosure>
      <b>
        {w("Para revisar", "To review", "Pendientes")} · {total}
      </b>
      {total > 0 && (
        <div className="st-line">
          <Button size="sm" variant="secondary" disabled={busy || f.paused || !visible?.version || visible.version!==f.reviewVersion} onClick={async () => {
            showReviewChange(false);
            if (await checkFollow(f.id,"all",visible?.version)==="review_changed") {
              turn([]);
              showReviewChange(true);
            }
          }}>
            {w("Enfileirar todos", "Queue all", "Encolar todos")}
          </Button>
          {!visible?.version && !f.paused && <small>{w("Carregando a lista…", "Loading the list…", "Cargando la lista…")}</small>}
          {f.paused && <small>{w("Retome a origem para enfileirar.", "Resume the source to queue.", "Reanuda el origen para encolar.")}</small>}
        </div>
      )}
      {reviewChanged && total > 0 && <small role="status">{w(
        "A lista mudou. Nada foi enfileirado. Confira os itens e tente de novo.",
        "The list changed. Nothing was queued. Review the items and try again.",
        "La lista cambió. No se añadió nada a la cola. Revisa los elementos e inténtalo de nuevo.",
      )}</small>}
      {pageCount>1&&<div className="st-line">
        <Button size="sm" variant="secondary" aria-label={w("Pendentes anteriores","Previous pending items","Pendientes anteriores")} disabled={!current} onClick={()=>turn(cursors.slice(0,-1))}><ChevronLeft size={14}/></Button>
        <span className="font-mono-num">{current+1} / {pageCount}</span>
        <Button size="sm" variant="secondary" aria-label={w("Próximos pendentes","Next pending items","Siguientes pendientes")} disabled={!visible?.next} onClick={()=>visible?.next&&turn([...cursors,visible.next])}><ChevronRight size={14}/></Button>
      </div>}
      {visible?.items.map((item) => (
        <div className="st-line" key={identity(item)}>
          <span style={{ flex: 1 }}>{item.title}</span>
          <button
            disabled={busy || f.paused}
            onClick={() => checkFollow(f.id, [item])}
            aria-label={w("Enfileirar", "Queue", "Encolar")}
          >
            <ListPlus size={15} />
          </button>
          <button
            disabled={busy}
            onClick={() => reviewFollow(f.id,[item],"skip")}
          >
            {w("Ignorar", "Skip", "Ignorar")}
          </button>
        </div>
      ))}
    </div>
  );
}
export function Following() {
  const { items, error } = useFollows(),
    w = useWords();
  return (
    <>
      <p>
        {w(
          "Acompanhe uma playlist na aba Baixar. Só as novidades entram em revisão. O app precisa estar aberto.",
          "Follow a playlist from Download. Only new items enter review. Keep the app open.",
          "Sigue una playlist desde Descargar. Solo se revisan las novedades. Mantén la app abierta.",
        )}
      </p>
      <NewCollection/>
      {error && <FollowError failure={error} />}
      {items.map((f) => (
        <FollowRow key={f.id} f={f} />
      ))}
    </>
  );
}
function FollowError({ failure }: { failure: FollowFailure }) {
  const w = useWords(),
    [trying, attempt] = useState(false);
  const text = {
    load: w("Não foi possível carregar os acompanhamentos.", "Couldn't load followed sources.", "No se pudieron cargar los seguimientos."),
    save: w("Não foi possível salvar a última alteração.", "Couldn't save the last change.", "No se pudo guardar el último cambio."),
    check: w("Não foi possível consultar a origem.", "Couldn't check the source.", "No se pudo consultar el origen."),
    review: w("Não foi possível atualizar a revisão.", "Couldn't update the review.", "No se pudo actualizar la revisión."),
  }[failure.kind];
  return (
    <div role="alert" className="st-line">
      <span>{text}</span>
      <Button
        size="sm"
        disabled={trying}
        onClick={() => {
          attempt(true);
          void failure
            .retry()
            .catch(() => {})
            .finally(() => attempt(false));
        }}
      >
        {w("Tentar de novo", "Try again", "Reintentar")}
      </Button>
    </div>
  );
}
const display = (n: number | null) =>
  n == null ? "" : [Math.floor(n / 60), n % 60].map((v) => String(v).padStart(2, "0")).join(":");
const minutes = (s: string) => (s ? Number(s.slice(0, 2)) * 60 + Number(s.slice(3)) : null);
export function Agenda() {
  const w = useWords(),
    store = useSettingsStore(),
    bps = useLimiterStore((s) => s.stats.limit_bps);
  const [rule, update] = useState<NonNullable<AppSettings["agenda"]>>(
    store.settings.agenda ?? { start: null, end: null, rate: 0, on_ac: false, wait: false },
  );
  const [saved, mark] = useState(false),
    [failed, fail] = useState(false);
  const [simulated, preview] = useState(false);
  useEffect(() => {
    let live = true;
    void invoke<boolean>("power_simulated")
      .then((v) => {
        if (live) preview(v);
      })
      .catch(() => {});
    return () => {
      live = false;
    };
  }, []);
  const save = async () => {
    fail(false);
    try {
      await store.updateSettings({ agenda: rule });
      mark(true);
    } catch {
      fail(true);
    }
  };
  const periods=rule.periods??[];
  const changeBand=(i:number,p:Partial<typeof periods[number]>)=>{update({...rule,periods:periods.map((v,j)=>j===i?{...v,...p}:v)});mark(false)};
  return (
    <div className="tools-row" onChange={() => mark(false)}>
      <p>
        {w(
          "Horário local. Trabalhos ativos podem terminar. A pausa manual continua valendo.",
          "Local time. Active jobs can finish. Manual pauses are preserved.",
          "Hora local. Las tareas activas pueden terminar. Se conservan las pausas manuales.",
        )}
      </p>
      <div className="st-pair">
        {(["start", "end"] as const).map((k, i) => (
          <label key={k}>
            {i ? w("Até", "Until", "Hasta") : w("De", "From", "Desde")}
            <DateField w={w} kind="time"
              label={i ? w("Até", "Until", "Hasta") : w("De", "From", "Desde")}
              value={display(rule[k])}
              set={(value) => update({ ...rule, [k]: minutes(value) })}
            />
          </label>
        ))}
      </div>
      <small>{w("Dias de início · vazio para todos", "Start days · empty for every day", "Días de inicio · vacío para todos")}</small>
      <Weekdays days={rule.days} change={days=>{mark(false);update({...rule,days})}}/>
      <Toggle
        checked={rule.wait}
        onChange={(wait) => {
          mark(false);
          update({ ...rule, wait });
        }}
        label={w(
          "Iniciar tarefas apenas nessa janela",
          "Start jobs only inside this window",
          "Iniciar tareas solo en este intervalo",
        )}
      />
      {PLATFORM === "windows" && (
        <Toggle
          checked={!!rule.stay_awake}
          onChange={(stay_awake) => {
            mark(false);
            update({ ...rule, stay_awake });
          }}
          label={
            w("Evitar suspensão durante tarefas", "Prevent sleep during jobs", "Evitar suspensión durante tareas") +
            (simulated ? w(" · simulado na prévia", " · simulated in preview", " · simulado en la vista previa") : "")
          }
        />
      )}
      {/* The backend cannot read the power source on macOS. */}
      {PLATFORM !== "macos" && (
        <Toggle
          checked={rule.on_ac}
          onChange={(on_ac) => {
            mark(false);
            update({ ...rule, on_ac });
          }}
          label={
            w("Esperar o computador estar na tomada", "Wait for AC power", "Esperar a que el equipo esté enchufado") +
            (PLATFORM === "windows" ? " (Windows)" : "")
          }
        />
      )}
      <label>
        {w(
          "Limite na janela em MB/s · 0 sem limite",
          "Window limit in MB/s · 0 unlimited",
          "Límite del intervalo en MB/s · 0 sin límite",
        )}
        <NumberField
          label={w("Limite na janela", "Window limit", "Límite en el intervalo")}
          min={0}
          max={10000}
          step={0.1}
          unit="MB/s"
          value={rule.rate / 1e6}
          onChange={(v) => {
            mark(false);
            update({ ...rule, rate: Math.max(0, Math.round((v ?? 0) * 1e6)) });
          }}
        />
      </label>
      <small>
        {w("A faixa mais restritiva prevalece.","The lowest active cap wins.","Prevalece el límite más bajo.")}
      </small>
      <Disclosure summary={<>{w("Faixas de banda","Bandwidth periods","Franjas de ancho de banda")} · {periods.length}</>}>
        {periods.map((p,i)=><div key={i} className="tools-row">
          <Weekdays days={p.days} change={days=>changeBand(i,{days})}/>
          <div className="st-pair">{(["start","end"] as const).map(key=><DateField key={key} w={w} kind="time" allowClear={false} label={key==="start"?w("De","From","Desde"):w("Até","Until","Hasta")} value={display(p[key])} set={value=>changeBand(i,{[key]:minutes(value)??0})}/>)}</div>
          <div className="st-line"><span style={{width:140}}><NumberField size="sm" label={w("Limite da faixa","Period limit","Límite de la franja")} step={0.1} min={0.1} max={10000} unit="MB/s" value={p.rate/1e6} onChange={v=>{if(v!==null)changeBand(i,{rate:Math.round(v*1e6)})}}/></span>
          <button onClick={()=>{mark(false);update({...rule,periods:periods.filter((_,j)=>j!==i)})}}>{w("Remover","Remove","Quitar")}</button></div>
        </div>)}
        <button disabled={periods.length>=24} onClick={()=>{mark(false);update({...rule,periods:[...periods,{start:1320,end:360,days:[],rate:1000000}]})}}>+ {w("Faixa","Period","Franja")}</button>
      </Disclosure>
      <Toggle checked={!!rule.pause_resumable} onChange={pause_resumable=>{mark(false);update({...rule,pause_resumable})}} label={PLATFORM === "macos"
        ? w("Pausar downloads retomáveis fora do horário","Pause resumable downloads outside the schedule","Pausar descargas reanudables fuera del horario")
        : w("Pausar downloads retomáveis fora do horário ou sem energia da tomada","Pause resumable downloads outside the schedule or on battery","Pausar descargas reanudables fuera del horario o con batería")}/>
      <Toggle checked={!!rule.skip_missed} onChange={skip_missed=>{mark(false);update({...rule,skip_missed})}} label={w("Pular consultas com mais de 5 min de atraso","Skip checks overdue by more than 5 min","Omitir consultas con más de 5 min de retraso")}/>
      <small>
        {w("Limite efetivo", "Effective limit", "Límite efectivo")} ·{" "}
        {bps ? formatDecimal(bps / 1e6, 2) + "\u00a0MB/s" : "∞"}
      </small>
      <Button
        variant="primary"
        size="sm"
        disabled={
          periods.some(p=>p.start===p.end||p.rate<=0)||(rule.wait || !!rule.rate) && (rule.start == null || rule.end == null || rule.start === rule.end)
        }
        onClick={save}
      >
        {saved ? w("Salvo", "Saved", "Guardado") : w("Salvar", "Save", "Guardar")}
      </Button>
      {failed && (
        <div role="alert" className="st-line">
          <span>
            {w(
              "Não foi possível salvar a agenda. Suas escolhas continuam aqui.",
              "Couldn't save the schedule. Your choices are still here.",
              "No se pudo guardar el horario. Tus opciones siguen aquí.",
            )}
          </span>
          <Button size="sm" onClick={save}>
            {w("Tentar de novo", "Try again", "Reintentar")}
          </Button>
        </div>
      )}
    </div>
  );
}

function NewCollection(){
  const w=useWords(),presets=useSettingsStore(s=>s.presets);
  const [url,type]=useState(""),[busy,wait]=useState(false),[issue,fail]=useState("");
  const begin=async()=>{
    const preset=presets[0];if(!preset||busy)return;
    wait(true);fail("");
    let stage="link";
    try{
      const link=url.trim();
      if(!/^https?:\/\//i.test(link))throw Error();
      const page=await invoke<{source:string;title:string;entries:PlaylistEntryPreview[];count:number;next?:number;anchor:string}>("refresh_collection",{url:link,start:1});
      if(useFollows.getState().items.some(f=>f.id===page.source||f.url===link)){
        fail(w("Já acompanhada.","Already followed.","Ya está en seguimiento."));return;
      }
      const now=Date.now();
      // The preset keeps the folder of the day it was saved; new items go to today's folder.
      // Platform rules apply as in Download and on the phone.
      const platform=await api.classifyUrl(link).then(c=>c.platform_id,()=>undefined);
      const spec={...preset.spec,output_root:rootFor(useSettingsStore.getState().settings,preset.spec.mode,platform),extra_ytdlp_args:[]};
      stage="save";
      await saveFollow(page.source,{id:page.source,title:page.title,url:link,spec,presetId:preset.id,
        seen:[...new Set(page.entries.map(identity))],pending:[],last:page.next?0:now,
        next:now+(page.next?15000:3600000),positions:page.next?undefined:page.count,interval:60,
        cursor:page.next?{start:page.next,anchor:page.anchor}:null,baseline:!!page.next,
        automatic:false,paused:false,failed:false,include:"",exclude:"",min:0,max:0,shorts:true,live:false,premieres:false});
      type("");
      if(page.next)await checkFollow(page.source);
    }catch{
      // A failed save shows in the list with "Try again"; only a bad link is explained here.
      if(stage==="link")fail(w("Não foi possível ler este link. Confira a playlist ou o canal e tente de novo.","Couldn't read this link. Check the playlist or channel and try again.","No se pudo leer este enlace. Revisa la playlist o el canal e inténtalo de nuevo."));
    }
    finally{wait(false)}
  };
  return <Disclosure className="tools-row" summary={w("Acompanhar por link","Follow by link","Seguir por enlace")}>
    <small>{w("Só novidades · consulta em páginas de 100 · sem baixar","New items only · 100 per page · no downloads","Solo novedades · páginas de 100 · sin descargar")}</small>
    <label>{w("Playlist ou canal","Playlist or channel","Playlist o canal")}<input type="url" spellCheck={false} placeholder="https://" value={url} disabled={busy} onChange={e=>type(e.target.value)}/></label>
    <button disabled={!url.trim()||busy||!presets.length} onClick={()=>void begin()}>{busy?"…":w("Acompanhar","Follow","Seguir")}</button>
    {issue&&<small role="alert">{issue}</small>}
  </Disclosure>
}
function FollowHistory({id,pending}:{id:string;pending:number}){
  const w=useWords(),[open,toggle]=useState(false),[offset,move]=useState(0);
  const [events,update]=useState<Array<{title:string;at:number;state:string}>>([]);
  const labels:Record<string,string>={ignored:w("Ignorado","Skipped","Omitido"),done:w("Concluído","Done","Completado"),failed:w("Falhou","Failed","Falló"),queued:w("Na fila","Queued","En cola"),paused:w("Pausado","Paused","En pausa"),canceled:w("Cancelado","Canceled","Cancelado")};
  useEffect(()=>{
    if(!open)return;
    let live=true;
    const sync=()=>void invoke<typeof events>("follow_history",{id,offset}).then(v=>{if(live)update(v)}).catch(()=>{if(live)update([])});
    sync();const timer=setInterval(sync,5000);
    return ()=>{live=false;clearInterval(timer)};
  },[id,pending,open,offset]);
  return <Disclosure open={open} onOpenChange={toggle} summary={w("Histórico de itens","Item history","Historial de elementos")}>
    {!events.length&&<small>{w("Nenhum registro","No entries","Sin registros")}</small>}
    {events.slice(0,30).map((v,i)=><div key={i} className="st-line"><small>{formatDate(v.at)} · {labels[v.state]||v.state}</small><span style={{overflowWrap:"anywhere"}}>{v.title}</span></div>)}
    {(offset>0||events.length>30)&&<div className="st-line"><Button size="sm" variant="secondary" aria-label={w("Página anterior","Previous page","Página anterior")} disabled={!offset} onClick={()=>move(offset-30)}><ChevronLeft size={14}/></Button><span className="font-mono-num">{1+offset/30}</span><Button size="sm" variant="secondary" aria-label={w("Próxima página","Next page","Página siguiente")} disabled={events.length<=30} onClick={()=>move(offset+30)}><ChevronRight size={14}/></Button></div>}
  </Disclosure>
}
