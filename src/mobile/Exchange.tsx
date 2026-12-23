import { lazy, memo, Suspense, useEffect, useRef, useState } from "react";
import { AlertCircle, Upload, Plus, X } from "lucide-react";
import {
  base,
  binary,
  bytes,
  clock,
  codeOf,
  failure,
  insist,
  limited,
  message,
  patient,
  progress,
  request,
  speed,
  uploadFailure,
  type Status,
} from "./api";
import { decimal, fileCount, outputs, parseDecimal, requestId } from "./order";
import { Meter } from "./Meter";
import { mobileText } from "../i18n/mobile";
import { sizeBytes } from "../features/studio/model";
import { Disclosure } from "../ui/Disclosure";
import { words } from "./words";
import "./exchange.css";

export { words };
// The player only loads when a picked media file gets a conversion with clips.
const Transport = lazy(() => insist(() => import("../ui/Transport")).then((m) => ({ default: m.Transport })));

export type Batch = {
  request: {
    id: string;
    items: { name: string; size: number }[];
    formats: string[];
    limit?: number;
    cuts: [number, number][];
  };
  approved: boolean;
  files: { id: string; offset: number; canceled?:boolean; processing?:boolean; done: boolean }[];
};
export type ExchangeData = {
  /** Desktop only: the folder of the automatic receiving, when it is on. */
  destination?: string | null;
  automatic?: boolean;
  received?: number;
  reserved?: number;
  closed?: string[];
  text?: string | null;
  /** The last 50 messages of this connection. */
  messages?: import("./Messages").Message[];
  /** Desktop only: requests whose default folder had to be recreated. */
  recreated?: { batch: string; path: string }[];
  batches: Batch[];
};
// Seconds typed with a comma or a point. A text field: no native number spinner.
function Seconds({
  lang,
  label,
  value,
  change,
}: {
  lang: string;
  label: string;
  value: number;
  change: (v: number) => void;
}) {
  const [text, setText] = useState(() => decimal(value, lang));
  // Follow outside changes ("Set start") without rewriting what is being typed.
  useEffect(() => {
    setText((current) => (Object.is(parseDecimal(current), value) ? current : decimal(value, lang)));
  }, [value, lang]);
  return (
    <input
      className="op-input"
      aria-label={label}
      inputMode="decimal"
      autoComplete="off"
      spellCheck={false}
      value={text}
      onChange={(e) => {
        setText(e.target.value);
        change(parseDecimal(e.target.value));
      }}
      onKeyDown={(e) => {
        if (e.key !== "ArrowUp" && e.key !== "ArrowDown") return;
        e.preventDefault();
        const delta = (e.key === "ArrowUp" ? 1 : -1) * (e.shiftKey ? 1 : 0.1);
        const next = Math.max(0, Math.round(((Number.isFinite(value) ? value : 0) + delta) * 100) / 100);
        setText(decimal(next, lang));
        change(next);
      }}
    />
  );
}
type Props = Pick<Status, "lang" | "exchange" | "limits" | "formats"> & { online: boolean };
/** "Send to computer". Takes only its part of the status, so a tick elsewhere skips it. */
export const Exchange = memo(function Exchange({ lang, online, exchange, limits, formats: offered }: Props) {
  const view = { lang, exchange, limits, formats: offered };
  const t = mobileText(lang);
  const w = words(lang),
    [files, setFiles] = useState<File[]>([]),
    [formats, choose] = useState<string[]>([]),
    [cuts, setCuts] = useState<[number, number][]>([]);
  const [batch, setBatch] = useState<Batch>(),
    [error, fail] = useState(""),
    [busy, setBusy] = useState(false),
    [amount, size] = useState("");
  const running = useRef<AbortController | null>(null),
    picker = useRef<HTMLInputElement>(null);
  const [rate,measure]=useState(0);
  const [playerUrl, preview] = useState(""),
    [duration, durationSet] = useState(0);
  const seconds=cuts.length?cuts.reduce((n,[a,b])=>n+(b>a?b-a:0),0):duration;
  const player = useRef<HTMLVideoElement>(null);
  const media =
    files.length === 1 &&
    (/^(audio|video)\//.test(files[0].type) ||
      /\.(mov|mkv|mp4|mp3|flac|opus|avi|webm|m4a|ogg|wav|aac)$/i.test(files[0].name));
  useEffect(() => {
    durationSet(0);
    preview("");
    if (!media || batch) return;
    const url = URL.createObjectURL(files[0]);
    preview(url);
    return () => URL.revokeObjectURL(url);
  }, [files, media, !!batch]);
  const invalidCuts =
    !!formats.length &&
    cuts.some(
      ([from, to]) =>
        !Number.isFinite(from) ||
        !Number.isFinite(to) ||
        from < 0 ||
        from >= to ||
        to > 21600 ||
        (duration > 0 && to > duration + 0.05),
    );
  const curr = view.exchange?.batches.find((b) => b.request.id === batch?.request.id);
  const remaining=files.reduce((n,file,i)=>{
    const state=curr?.files[i];
    if(state?.done||state?.canceled)return n;
    return n+Math.max(0,file.size-(state?.offset??0));
  },0);
  const bad = w(
    "Falha no envio. Confira a conexão, o formato e o espaço livre.",
    "Transfer failed. Check the connection, format and free space.",
    "Error de envío. Revisa la conexión, el formato y el espacio libre.",
  );
  const canceled=useRef(new Set<string>());
  const [failed,failures]=useState<string[]>([]);
  const cancelItem=async(id:string)=>{
    try{
      await request("/upload/"+id,undefined,"DELETE");
      canceled.current.add(id);
      failures(ids=>ids.filter(v=>v!==id));
    }catch(e){fail(t(message(e)))}
  };
  const over=limits&&(files.some(file=>file.size>limits.file)||files.reduce((n,f)=>n+f.size,0)>limits.batch);
  const reset = () => {
    failures([]);
    canceled.current.clear();
    measure(0);
    drop(0);
    setBatch(undefined);
    setFiles([]);
    choose([]);
    setCuts([]);
    fail("");
    size("");
    if (picker.current) picker.current.value = "";
  };
  useEffect(() => () => running.current?.abort(), []);
  useEffect(() => {
    if (batch && view.exchange?.closed?.includes(batch.request.id)) {
      running.current?.abort();
      reset();
      fail(
        w("O computador encerrou o pedido.", "The computer closed the request.", "El equipo cerró la solicitud."),
      );
    }
  }, [view.exchange?.closed, batch]);
  useEffect(()=>{
    if(!curr)return;
    for(const item of curr.files)if(item.canceled)canceled.current.add(item.id);
    // An item removed on the computer is no longer a failure to retry.
    const left=failed.filter(id=>!canceled.current.has(id));
    if(left.length!==failed.length){
      failures(left);
      if(!left.length)fail("");
    }
    if(!busy&&curr.files.every(f=>f.done||f.canceled))reset();
  },[curr,busy]);
  const verify=useRef(new Set<string>());
  // game_mode holds the upload: it resumes on its own every 10 s.
  const [held, hold] = useState(false);
  // already_received: the computer had the file; the item counts as sent.
  const [already, knew] = useState<string[]>([]);
  // The action of the last failure, when it is not "Try again".
  const [fix, setFix] = useState<"chooseFile">();
  const [open, setOpen] = useState(false);
  // A locked screen, a sleeping tab (Safari on iOS above all) or a lost Wi-Fi: the upload failed
  // only for lack of network. How many times in a row, zero once a block goes through.
  const [dropped, drop] = useState(0);
  async function attempt<T>(run: () => Promise<T>, signal: AbortSignal): Promise<T> {
    for (;;) {
      try {
        const value = await patient(run, undefined, signal);
        hold(false);
        return value;
      } catch (error) {
        if (codeOf(error) !== "game_mode" || signal.aborted) {
          hold(false);
          throw error;
        }
        hold(true);
        await new Promise((resolve) => setTimeout(resolve, 10000));
        if (signal.aborted) throw error;
      }
    }
  }
  const upload = async (b: Batch,only?:string) => {
    if (running.current) return;
    const controller = new AbortController();
    running.current = controller;
    setBusy(true);
    fail("");
    setFix(undefined);
    const pending=only?failed.filter(id=>id!==only):[];
    let issue="";
    try {
      for (const [i, item] of b.files.entries()) {
        if (item.done || item.canceled || canceled.current.has(item.id) || (only&&only!==item.id)) continue;
        try {
        const path = "/upload/" + item.id;
        for (let offset = verify.current.has(item.id)?0:item.offset; offset < files[i].size; ) {
          if(canceled.current.has(item.id)||controller.signal.aborted)break;
          const data = new Uint8Array(await files[i].slice(offset, offset + 4194304).arrayBuffer());
          let hash = 2166136261;
          for (const byte of data) hash = Math.imul(hash ^ byte, 16777619);
          const started=performance.now();
          // The computer answers a block within 75 s; past that the connection is dead.
          const r = await attempt(() => limited(80000, async (signal) => {
            const res = await fetch(base + path + "/" + offset + "/" + (hash >>> 0), {
              method: "PUT",
              body: data,
              headers: { "X-Boladao": "1" },
              signal,
            });
            if (!res.ok) throw await failure(res);
            return res;
          }, controller.signal), controller.signal);
          const next = await r.json();
          if (next !== offset + data.length) throw Error("offset");
          const sample=data.length*1000/Math.max(1,performance.now()-started);
          measure(last=>last?last*.7+sample*.3:sample);
          offset = next;
          drop(0);
        }
        if(canceled.current.has(item.id)||controller.signal.aborted)continue;
        verify.current.delete(item.id);
        await attempt(() => request(path + "/complete", {}, "POST", controller.signal), controller.signal);
        } catch(error) {
          if(controller.signal.aborted)return;
          if(canceled.current.has(item.id))continue;
          const code=codeOf(error);
          // Removed or changed on the computer: the next status shows it; no failure.
          if(code==="receipt_conflict"){canceled.current.add(item.id);continue}
          if(code==="already_received"){verify.current.delete(item.id);knew(ids=>[...ids,item.id]);continue}
          // upload_lost: the computer dropped the partial file and waits at byte 0.
          // It stays a failure with "Try again", never a cancel.
          const {text,restart}=uploadFailure(error);
          if(restart)verify.current.add(item.id);
          if(code==="upload_mismatch")setFix("chooseFile");
          pending.push(item.id);
          issue=text==="error"?bad:t(text);
          fail(issue);
          // The next files would only fail the same way, each after its own wait.
          if(text==="noResponse"){drop(n=>n+1);break}
        }
      }
      if(controller.signal.aborted)return;
      failures(pending);
      if(!pending.length){
        if(only)fail("");
        else reset();
      }else fail(issue||bad);
    } finally {
      running.current = null;
      hold(false);
      setBusy(false);
    }
  };
  useEffect(() => {
    if (curr?.approved && !error) void upload(curr);
  }, [curr?.approved, batch?.request.id]);
  // It goes on by itself as soon as the computer answers again, whichever comes first: the page
  // back on the screen or the broken request. The pause grows while the link keeps falling.
  const resume = useRef(() => {});
  resume.current = () => {
    if (curr?.approved) void upload(curr);
  };
  useEffect(() => {
    if (!dropped || !online || busy) return;
    const timer = window.setTimeout(() => resume.current(), Math.min(15000, 500 * 2 ** (dropped - 1)));
    return () => window.clearTimeout(timer);
  }, [dropped, online, busy]);
  const unfinished = !batch && !!view.exchange?.batches.some((b) => b.files.some((v) => !v.done && !v.canceled));
  // A failure inside a closed section would go unseen.
  useEffect(() => {
    if (error) setOpen(true);
  }, [error]);
  const submit = async () => {
    const current = view.exchange?.batches.find(
      (b) =>
        !b.files.every((f) => f.done||f.canceled) &&
        b.request.items.length === files.length &&
        b.request.items.every((v, i) => v.name === files[i].name && v.size === files[i].size),
    );
    if (
      current &&
      JSON.stringify(current.request.formats) === JSON.stringify(formats) &&
      JSON.stringify(current.request.cuts) === JSON.stringify(formats.length?cuts:[]) &&
      current.request.limit === (formats.includes("mp4") && amount ? sizeBytes(amount, "MB") : null)
    ) {
      verify.current=new Set(current.files.filter(f=>!f.done&&f.offset>0).map(f=>f.id));
      setBatch(current);
      fail("");
      return;
    }
    setBusy(true);
    fail("");
    try {
      setBatch(
        await request<Batch>("/uploads", {
          id: requestId(),
          items: files.map((f) => ({ name: f.name, size: f.size })),
          formats,
          cuts: formats.length ? cuts : [],
          limit: formats.includes("mp4") && amount ? sizeBytes(amount, "MB") : null,
        }),
      );
    } catch (e) {
      const text = message(e);
      fail(text === "error" ? bad : t(text));
    } finally {
      setBusy(false);
    }
  };
  const retry = !busy && !!error && !!curr?.approved && !fix;
  // Next to what failed: above the step's buttons while files are listed.
  const alert = error && (
    <p role="alert" className="alert">
      <AlertCircle size={14} aria-hidden />
      <span>{error}</span>
      {fix === "chooseFile" ? (
        <button
          type="button"
          className="text-action"
          onClick={() => {
            // Keep the request on the computer; choosing the original resumes it.
            running.current?.abort();
            reset();
            picker.current?.click();
          }}
        >
          {t("chooseFile")}
        </button>
      ) : (
        retry && (
          <button type="button" className="text-action" onClick={() => curr && void upload(curr)}>
            {t("retry")}
          </button>
        )
      )}
    </p>
  );
  const total = files.reduce((sum, f) => sum + f.size, 0);
  const status = held
    ? t("gameMode")
    : !curr?.approved
      ? w("Aguardando aprovação no computador", "Waiting for approval on the computer", "Esperando aprobación en el equipo")
      : busy
        ? w("Enviando…", "Sending…", "Enviando…")
        : "";
  return (
    <section className="op-panel exchange">
      <Disclosure
        className="x-section"
        open={open}
        onOpenChange={setOpen}
        summary={
          <>
            <Upload size={17} aria-hidden />
            <span className="section-title">{w("Enviar ao computador", "Send to computer", "Enviar al equipo")}</span>
            {!open && (batch || unfinished) && (
              <span className="x-badge">
                {/* The page was reloaded in the middle of an upload: the files have to be chosen again. */}
                {unfinished
                  ? w("Envio em aberto", "Unfinished upload", "Envío pendiente")
                  : error
                    ? w("Falhou", "Failed", "Falló")
                    : status.replace(/\.$/, "")}
              </span>
            )}
          </>
        }
      >
        <input
          type="file"
          hidden
          multiple
          ref={picker}
          onChange={(e) => {
            setFiles(Array.from(e.target.files ?? []));
            choose([]);
            setCuts([]);
            fail("");
          }}
        />
        {!batch && (
          <>
            {unfinished && (
              <small>
                {w(
                  "Para retomar, escolha os mesmos arquivos na mesma ordem. A parte recebida será conferida de novo.",
                  "To resume, choose the same files in the same order. The part already received will be checked again.",
                  "Para reanudar, elige los mismos archivos en orden. Se comprobará la parte recibida.",
                )}
              </small>
            )}
            <button className="x-choose" disabled={busy} onClick={() => picker.current?.click()}>
              <Plus size={17} aria-hidden />
              {files.length
                ? w("Escolher outros arquivos", "Choose other files", "Elegir otros archivos")
                : w("Escolher arquivos", "Choose files", "Elegir archivos")}
            </button>
          </>
        )}
        {!files.length && (
          <small>
            {w("Até 100 arquivos", "Up to 100 files", "Hasta 100 archivos")} ·{" "}
            {binary(limits?.file ?? 8589934592, lang)} {w("por arquivo", "per file", "por archivo")} ·{" "}
            {binary(limits?.batch ?? 17179869184, lang)} {w("por envio", "per upload", "por envío")}
            {limits && (
              <>
                {" "}
                · {binary(limits.session, lang)} {w("por conexão", "per connection", "por conexión")}
              </>
            )}
          </small>
        )}
        {files.length > 0 && (
          <>
            <small className="x-total">
              {fileCount(files.length, lang)} · {bytes(total, lang)}
              {busy && rate > 0 && remaining > 0 && (
                <>
                  {" "}
                  · {speed(rate, lang)} · ≈ {clock(remaining / rate)}
                </>
              )}
            </small>
            {over && (
              <p role="alert" className="alert">
                <AlertCircle size={14} aria-hidden />
                <span>
                  {w("Acima do limite", "Over the limit", "Por encima del límite")} ·{" "}
                  {binary(limits?.file ?? 0, lang)} {w("por arquivo", "per file", "por archivo")} ·{" "}
                  {binary(limits?.batch ?? 0, lang)} {w("por envio", "per upload", "por envío")}
                </span>
              </p>
            )}
            <ul className="x-list">
              {files.map((f, i) => {
                const item = curr?.files[i];
                const sent = !!item && (item.done || already.includes(item.id));
                return (
                  <li key={i}>
                    <div className="x-file">
                      <span>{f.name}</span>
                      <code>{bytes(f.size, lang)}</code>
                    </div>
                    {curr?.approved && !item?.canceled && (
                      <Meter
                        label={f.name}
                        value={item?.done ? 100 : progress((item?.offset ?? 0) / f.size)}
                        failed={!!item && failed.includes(item.id) && !busy}
                      />
                    )}
                    {item && (
                      <div className="transfer-item">
                        {item.canceled ? (
                          <small>{w("Cancelado", "Canceled", "Cancelado")}</small>
                        ) : sent ? (
                          <small>
                            {w("Enviado", "Sent", "Enviado")}
                            {already.includes(item.id) && " · " + t("alreadyReceived")}
                          </small>
                        ) : item.processing ? (
                          <small>{w("Verificando", "Verifying", "Verificando")}</small>
                        ) : (
                          <>
                            {failed.includes(item.id) && files.length > 1 && (
                              <button className="text-action" disabled={busy} onClick={() => void upload(curr, item.id)}>
                                {t("retry")}
                              </button>
                            )}
                            {files.length > 1 && (
                              <button className="text-action" onClick={() => void cancelItem(item.id)}>
                                {w("Cancelar item", "Cancel item", "Cancelar elemento")}
                              </button>
                            )}
                          </>
                        )}
                      </div>
                    )}
                  </li>
                );
              })}
            </ul>
            {!batch && media && (
              <>
                <small>
                  {w("Converter e devolver ao celular", "Convert and send back", "Convertir y devolver al teléfono")}
                </small>
                <div className="x-row x-formats">
                  {outputs(view, files[0]).map((v) => (
                    <button
                      key={v}
                      aria-pressed={formats.includes(v)}
                      onClick={() => choose(formats.includes(v) ? formats.filter((f) => v !== f) : [...formats, v])}
                    >
                      {v.toUpperCase()}
                    </button>
                  ))}
                </div>
                {formats.includes("srt") && (
                  <small>
                    {w(
                      "Transcrição no computador, com aprovação · modelo de 148 MB.",
                      "Transcribed on the computer, with approval · 148 MB model.",
                      "Transcripción en el equipo, con aprobación · modelo de 148 MB.",
                    )}
                  </small>
                )}
                {playerUrl && formats.length > 0 && (
                  <Suspense fallback={<div className="mobile-cut x-loading" />}>
                    <Transport
                      key={playerUrl}
                      w={w}
                      mediaRef={player}
                      className="mobile-cut"
                      playsInline
                      preload="metadata"
                      src={playerUrl}
                      onError={() => preview("")}
                      onLoadedMetadata={(e) => {
                        if (Number.isFinite(e.currentTarget.duration)) durationSet(e.currentTarget.duration);
                      }}
                    />
                  </Suspense>
                )}
                {duration > 0 && formats.length > 0 && (
                  <small>
                    {w("Duração", "Duration", "Duración")} · {decimal(seconds, lang)} s
                    {formats.includes("mp3") && <> · MP3 ≈ {bytes(Math.round(seconds * 20000), lang)}</>}
                    {formats.includes("mp4") && amount && sizeBytes(amount, "MB") && <> · MP4 ≤ {amount} MB</>}
                  </small>
                )}
                {formats.includes("mp4") && (
                  <label className="x-row x-limit">
                    <input
                      aria-label={w("Limite em MB", "Size limit in MB", "Límite en MB")}
                      inputMode="decimal"
                      autoComplete="off"
                      spellCheck={false}
                      className="op-input"
                      placeholder={w("Limite em MB", "Size limit in MB", "Límite en MB")}
                      value={amount}
                      onChange={(e) => size(e.target.value)}
                    />
                    <small aria-hidden>MB</small>
                  </label>
                )}
                {formats.length > 0 && (
                  <>
                    {cuts.map((cut, i) => (
                      <div className="x-row x-cut" key={i}>
                        {cut.map((n, j) => (
                          <div className="m-cut-field" key={j}>
                            <Seconds
                              lang={lang}
                              label={(j ? w("Fim", "End", "Fin") : w("Início", "Start", "Inicio")) + " · s"}
                              value={n}
                              change={(value) =>
                                setCuts((rows) =>
                                  rows.map((row, k) => (k !== i ? row : j ? [row[0], value] : [value, row[1]])),
                                )
                              }
                            />
                            {duration > 0 && (
                              <button
                                type="button"
                                onClick={() => {
                                  const at = Number((player.current?.currentTime ?? 0).toFixed(2));
                                  setCuts(cuts.map((row, k) => (k !== i ? row : j ? [row[0], at] : [at, row[1]])));
                                }}
                              >
                                {j ? w("Marcar fim", "Set end", "Marcar fin") : w("Marcar início", "Set start", "Marcar inicio")}
                              </button>
                            )}
                          </div>
                        ))}
                        <button
                          aria-label={w("Remover trecho", "Remove clip", "Quitar corte") + " " + (i + 1)}
                          onClick={() => setCuts(cuts.filter((_, idx) => idx !== i))}
                        >
                          <X size={16} />
                        </button>
                      </div>
                    ))}
                    {invalidCuts && (
                      <p role="alert" className="alert">
                        <AlertCircle size={14} aria-hidden />
                        <span>
                          {w(
                            "Confira o início e o fim dos trechos.",
                            "Check the start and end of each clip.",
                            "Revisa el inicio y el fin de los cortes.",
                          )}
                        </span>
                      </p>
                    )}
                    <button disabled={cuts.length >= 12} onClick={() => setCuts([...cuts, [0, 1]])}>
                      <Plus size={16} aria-hidden />
                      {w("Trecho", "Clip", "Corte")}
                    </button>
                  </>
                )}
              </>
            )}
            {alert}
            {!batch ? (
              <button
                className="primary"
                disabled={
                  over ||
                  busy ||
                  invalidCuts ||
                  files.length > 100 ||
                  (!!amount && formats.includes("mp4") && !sizeBytes(amount, "MB"))
                }
                onClick={submit}
              >
                <Upload size={18} aria-hidden />
                {view.exchange?.automatic && !formats.length
                  ? w("Enviar para Recebidos", "Send to Received", "Enviar a Recibidos")
                  : w("Pedir aprovação", "Request approval", "Solicitar aprobación")}
              </button>
            ) : (
              <>
                {status && !retry && (
                  <small role="status" className="x-status">
                    {status}
                  </small>
                )}
                {busy && curr?.approved && !held && (
                  <small>
                    {w(
                      "Mantenha esta página aberta até terminar. Se a tela bloquear, o envio continua quando você voltar.",
                      "Keep this page open until it finishes. If the screen locks, the upload continues when you come back.",
                      "Mantén esta página abierta hasta que termine. Si la pantalla se bloquea, el envío continúa al volver.",
                    )}
                  </small>
                )}
                <button
                  onClick={() => {
                    running.current?.abort();
                    void request("/uploads/" + batch.request.id, undefined, "DELETE").catch(() => {});
                    reset();
                  }}
                >
                  {held ? t("cancelUpload") : t("cancel")}
                </button>
              </>
            )}
          </>
        )}
        {!files.length && alert}
      </Disclosure>
    </section>
  );
});
