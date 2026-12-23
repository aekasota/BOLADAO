import { Component, lazy, memo, Suspense, useEffect, useState, useRef, type MouseEvent, type ReactNode } from "react";
import { createRoot } from "react-dom/client";
import {
  AlertCircle,
  ArrowDownToLine,
  FileArchive,
  Inbox,
  ListVideo,
  Cable,
  Check,
  Film,
  Music,
  Link2,
  X,
  Smartphone,
  LogOut,
  Pause,
  Play,
  FolderDown,
} from "lucide-react";
import { mobileText, MobileText } from "../i18n/mobile";
import {
  ApiError,
  base,
  failure,
  insist,
  limited,
  savesToFiles,
  request,
  bytes,
  progress,
  resolutions,
  message,
  jobFailure,
  codeOf,
  clock,
  pair as pairPhone,
  patient,
  collectionPage,
  queuedNote,
  queuedFrom,
  awaitingApproval,
  type Queued,
  problem,
  speed,
  when,
  keep,
  locked,
  cpuNotes,
  startTheme,
  type Preview,
  type Problem,
  type Status,
} from "./api";
import { Exchange } from "./Exchange";
import { Meter } from "./Meter";
import { Messages } from "./Messages";
import "../theme/tokens.css";
import "./phone.css";
// The styles of the parts that load later come with the page: after a failure, only the code
// of a part is asked for again (`insist`), never its style.
import "../ui/date-field.css";
import "../ui/media-timeline.css";
import "../ui/transport.css";

// Kept until the computer answers it, so a stumble of the Wi-Fi does not waste the QR code.
let invite = new URLSearchParams(location.hash.slice(1)).get("pair") ?? "";
const files = savesToFiles(navigator.userAgent, navigator.maxTouchPoints);
if (location.hash) history.replaceState(null, "", location.pathname);

import { OutputSummary, type OutputInfo } from "../ui/OutputSummary";
// `encoder` and `cpu_reason` per output come from the backend's plan summary.
type PlanOutput = OutputInfo & { encoder?: string | null; cpu_reason?: string | null };
type OrderPlan = { pcTime?: string; count: number; review: boolean; name?: string; outputs?: PlanOutput[] };
import { Picker } from "./Picker";
import { Disclosure } from "../ui/Disclosure";
import { StableLabel } from "../ui/StableLabel";
import {
  formatName,
  videoFormats,
  audioFormats,
  links,
  Options,
  receiptKey,
  Preset,
  effectiveOptions,
  pasteLinks,
} from "./order";
import { words } from "./words";
// The waves are only decoration: the page works, over the CSS pattern, while they come.
const Backdrop = lazy(() => insist(() => import("./Backdrop")).then((m) => ({ default: m.Backdrop })));
// The options of a link (presets, clips, cover, schedule and their pickers) are the heaviest
// part of the page and only matter once a link is analyzed: they load on the first link typed.
const loadChoices = () => insist(() => import("./Choices"));
const Choices = lazy(() => loadChoices().then((m) => ({ default: m.Choices })));
type ComposerProps = { lang: string; online: boolean; receipts: Status["receipts"] };
// Memoized: a progress tick from the computer does not redraw the options being chosen.
const Composer = memo(function Composer({ lang, online, receipts }: ComposerProps) {
  const t = mobileText(lang);
  const w = words(lang);
  const [options, update] = useState<Options>({});
  const [collection, scope] = useState(false),
    [retry, again] = useState(0);
  const [entries, select] = useState<number[]>([]),
    [others, batch] = useState<Preview[]>([]);
  const [additional, output] = useState<string[]>([]);
  const [feedback, notify] = useState(""),
    [invalid, reason] = useState("");
  const [plan, confirm] = useState<OrderPlan>();
  const [saved, save] = useState<Preset[]>([]);
  const [chosen, choosePreset] = useState<Preset & { id: string }>();
  const locked = useRef(false);
  const key = useRef<{ body: string; id: string } | undefined>(undefined);
  const last = useRef({ audio: "mp3", video: "mp4", height: 1080 });
  const [link, setLink] = useState("");
  const [preview, setPreview] = useState<Preview>();
  const [audio, setAudio] = useState(false);
  const [format, setFormat] = useState("mp4");
  const [height, setHeight] = useState(1080);
  const [sending, setSending] = useState(false);
  // The failure next to the link field, and whether it came from the analysis or the send.
  const [issue, setIssue] = useState<Problem & { from: "probe" | "send" }>();
  const setError = (e?: unknown, from: "probe" | "send" = "probe") =>
    setIssue(e === undefined ? undefined : { ...problem(e), from });
  const field = useRef<HTMLInputElement>(null);
  const version = useRef(0);
  // Analyses redone on their own after a lost connection, up to three per link.
  const redone = useRef(0);
  useEffect(() => {
    const compose = (event: Event) => {
      if (sending) return;
      edit((event as CustomEvent<string>).detail);
      document.querySelector<HTMLInputElement>(".compose input")?.focus();
    };
    window.addEventListener("compose-link", compose);
    return () => window.removeEventListener("compose-link", compose);
  }, [sending]);
  function edit(value: string) {
    if (value) void loadChoices();
    ++version.current;
    redone.current = 0;
    setError(undefined);
    setPreview(undefined);
    setLink(value);
    key.current = undefined;
    notify("");
    reason("");
    confirm(undefined);
    scope(false);
    batch([]);
    select([]);
    output([]);
    update({});
    choosePreset(undefined);
  }
  useEffect(() => {
    if (!link.trim()) return;
    const current = version.current;
    const ctl = new AbortController();
    const probe = async () => {
      const { unique, invalid } = links(link);
      if (invalid >= 0 || unique.length > 12) {
        reason(
          invalid >= 0
            ? w("Link inválido", "Invalid link", "Enlace no válido") + " · " + (invalid + 1)
            : w("Até 12 links por vez", "Up to 12 links at a time", "Hasta 12 enlaces a la vez"),
        );
        return;
      }
      const results: Preview[] = [];
      for (const url of unique) {
        if (ctl.signal.aborted) return;
        try {
          const result = await patient(
            () => request<Preview>("/probe", { url, collection }, "POST", ctl.signal),
            () => notify(t("busyRetrying")),
            ctl.signal,
          );
          if (version.current !== current || ctl.signal.aborted) return;
          results.push(result);
        } catch (e) {
          if (ctl.signal.aborted || current !== version.current) return;
          notify("");
          if (unique.length > 1)
            reason(w("Falha no link", "Link failed", "Error en el enlace") + " " + (results.length + 1));
          setError(e);
          return;
        }
      }
      notify("");
      if (!results.length || version.current !== current) return;
      const [first, ...rest] = results;
      if (results.some((v) => v.audioOnly)) mode(true);
      setPreview(first);
      batch(rest);
      select(first.entries?.filter((v) => !v.live).map((v) => v.index) ?? []);
    };
    const timer = window.setTimeout(() => void probe(), 550);
    return () => {
      clearTimeout(timer);
      ctl.abort();
    };
  }, [link, collection, retry]);
  function refresh(all = collection) {
    ++version.current;
    setPreview(undefined);
    batch([]);
    select([]);
    setError(undefined);
    reason("");
    notify("");
    confirm(undefined);
    scope(all);
    again((n) => n + 1);
  }
  function mode(next: boolean) {
    if (next === audio) return;
    if (audio) last.current.audio = format;
    else {
      last.current.video = format;
      last.current.height = height;
    }
    setAudio(next);
    setFormat(next ? last.current.audio : last.current.video);
    setHeight(last.current.height);
    output([]);
  }
  const effective = effectiveOptions(options, format, additional);
  if (preview?.collection && effective.names)
    effective.names = Object.fromEntries(
      Object.entries(effective.names).filter(([i]) => entries.includes(+i)),
    );
  // A desktop preset travels by id while its format is the one chosen (the backend checks it again).
  const preset = chosen && chosen.format === format ? chosen : undefined;
  const body = JSON.stringify({
    probe: preview?.id,
    format,
    height: audio || !height ? null : height,
    ...(preset ? { preset: preset.id } : {}),
    options: effective,
    entries: effective.concat ? [] : entries,
    additional,
    others: others.map((v) => v.id),
  });
  const [verified, verify] = useState("");
  const invalidPlan = w(
    "Revise formatos, trechos e efeitos.",
    "Check formats, clips and effects.",
    "Revisa formatos, cortes y efectos.",
  );
  useEffect(() => {
    if (!preview) return;
    const ctl = new AbortController();
    verify("");
    reason("");
    // The last plan stays on the screen until the new one: a summary that shrinks and grows on
    // every choice moves an open list from under the finger. The button waits for the new one.
    const timer = window.setTimeout(() => {
      request<OrderPlan>("/plan", JSON.parse(body), "POST", ctl.signal)
        .then((result) => {
          if (!ctl.signal.aborted) {
            confirm(result);
            verify(body);
          }
        })
        .catch((error) => {
          if (ctl.signal.aborted) return;
          confirm(undefined);
          const code = codeOf(error);
          // An expired analysis is redone at once; the choices live here and stay.
          if (code === "analysis_expired") refresh();
          else if (message(error) === "noResponse") setError(error);
          else reason(code === "invalid" || code === "receipt_conflict" ? invalidPlan : t(message(error)));
        });
    }, 180);
    return () => {
      clearTimeout(timer);
      ctl.abort();
    };
  }, [body, preview]);
  // The screen went off or the Wi-Fi fell during the analysis: it is redone when the computer answers.
  useEffect(() => {
    if (!online || issue?.from !== "probe" || issue.text !== "noResponse" || redone.current >= 3) return;
    const timer = window.setTimeout(() => {
      redone.current++;
      refresh();
    }, 1000);
    return () => window.clearTimeout(timer);
  }, [online, issue]);
  // A POST may commit even when the response is lost. Reconcile only with
  // receipts returned for the current live pairing, without storing the URL.
  useEffect(()=>{
    if(!online || sending || !key.current || key.current.body!==body)return;
    const receipt=receipts?.find(r=>r.id===key.current?.id);
    if(!receipt || (!receipt.pending&&!receipt.declined&&!receipt.expired&&!receipt.jobs))return;
    key.current=undefined;
    if(receipt.declined){setError(undefined);notify(w("Pedido recusado.","Request declined.","Solicitud rechazada."));return}
    // Nobody decided in 10 min: the link and the choices stay, ready to send again.
    if(receipt.expired){setError(undefined);notify(t("requestTitle")+" · "+t("expired"));return}
    edit("");
    notify(queuedNote(queuedFrom(receipt),lang));
  },[receipts,body,online,sending]);
  const send = async () => {
    if (!online||!preview || verified !== body || locked.current) return;
    locked.current = true;
    setSending(true);
    setError(undefined);
    const current = version.current;
    key.current = receiptKey(key.current, body);
    const id = key.current.id;
    try {
      const result = await patient(
        () => request<Queued>("/downloads", { ...JSON.parse(body), request_id: id }),
        () => notify(t("busyRetrying")),
      );
      if (current !== version.current) return;
      edit("");
      notify(queuedNote(result, lang));
    } catch (e) {
      if (current !== version.current) return;
      notify("");
      // A lost response to an accepted POST: the computer already has it.
      if (codeOf(e) === "already_received") {
        edit("");
        notify(t("alreadyReceived"));
      } else setError(e, "send");
    } finally {
      locked.current = false;
      setSending(false);
    }
  };
  async function review() {
    setSending(true);
    try {
      await request("/review-link", { url: link.trim() }, "POST");
      setError(undefined);
      notify(
        w(
          "Link enviado. Confira o pedido no Boladão do computador.",
          "Link sent. Check the request in Boladão on the computer.",
          "Enlace enviado. Revisa la solicitud en Boladão en el equipo.",
        ),
      );
    } catch (e) {
      setError(e);
    } finally {
      setSending(false);
    }
  }
  // Each error offers the action that fixes it.
  function recover() {
    switch (issue?.action) {
      case "pasteOther":
        edit("");
        field.current?.focus();
        return;
      case "sendReview":
        void review();
        return;
      case "reload":
      case "connectAgain":
        location.reload();
        return;
      case "chooseImage":
      case "chooseOtherImage":
        // The cover reference is gone: drop it, the cover choice asks for a new image.
        update(({ artwork: _, ...rest }) => rest);
        setError(undefined);
        return;
      case "retry":
        if (issue.from === "send" && preview) {
          void send();
          return;
        }
    }
    refresh();
  }
  const predicted = preview?.resolutions
    .filter((r) => !height || r.height <= height)
    .sort((a, b) => b.height - a.height)[0];
  const estimate = audio ? preview?.audio : predicted?.estimated_total_bytes;
  return (
    <section className="op-panel compose">
      <label className="entry">
        <Link2 size={19} />
        <input
          aria-label={t("link")}
          type="text"
          inputMode="url"
          onPaste={(e) => {
            const { value, selectionStart: from, selectionEnd: to } = e.currentTarget;
            const next = pasteLinks(e.clipboardData.getData("text"), value.slice(0, from ?? 0), value.slice(to ?? value.length));
            if (next === undefined) return;
            e.preventDefault();
            edit(next);
          }}
          disabled={sending}
          // The analysis starts by itself: the key only puts the keyboard away.
          enterKeyHint="done"
          onKeyDown={(e) => {
            if (e.key === "Enter") e.currentTarget.blur();
          }}
          // Back at the start of the link once the field is left.
          onBlur={(e) => (e.currentTarget.scrollLeft = 0)}
          autoComplete="off"
          autoCapitalize="off"
          autoCorrect="off"
          spellCheck={false}
          placeholder={t("link")}
          value={link}
          onChange={(e) => edit(e.target.value)}
        />
        {link && (
          <button type="button" aria-label={t("clear")} disabled={sending} onClick={() => edit("")}>
            <X size={18} />
          </button>
        )}
      </label>
      {link && links(link).unique.length === 1 && (
        <div className="compose-scope">
          <button disabled={sending} aria-pressed={collection} onClick={() => refresh(!collection)}>
            <ListVideo size={16} aria-hidden />
            {collection
              ? w("Só este vídeo", "Just this video", "Solo este video")
              : w("Analisar lista ou canal", "Analyze playlist or channel", "Analizar playlist o canal")}
          </button>
        </div>
      )}
      {feedback && (
        <div className="compose-note">
          <p role="status">{feedback}</p>
          {/* Sent: the progress is at the end of the page, off the screen of a phone. */}
          {!link && (
            <button
              type="button"
              className="text-action"
              onClick={() => {
                const title = document.getElementById("received-title");
                title?.focus({ preventScroll: true });
                title?.scrollIntoView();
              }}
            >
              {t("seeReceived")}
            </button>
          )}
        </div>
      )}
      {preview && (
        <div className="preview">
          {preview.cover && (
            <img
              src={base + "/cover/" + preview.id}
              alt=""
              onError={(e) => (e.currentTarget.hidden = true)}
            />
          )}
          <div>
            <small>
              {preview.platform}
              {preview.duration ? " · " + clock(preview.duration) : ""}
            </small>
            <h2>{preview.title}</h2>
            <span>{preview.author}</span>
          </div>
        </div>
      )}
      {issue || invalid ? (
        <div className="compose-feedback" role="alert">
          <AlertCircle size={14} aria-hidden />
          <span>{[invalid, issue && t(issue.text)].filter(Boolean).join(" · ")}</span>
          <button className="text-action" disabled={sending} onClick={recover}>
            {t(issue?.action ?? "retry")}
          </button>
        </div>
      ) : (
        link && !preview && !feedback && <p role="status">{t("probe")}</p>
      )}
      {others.length > 0 && (
        <Disclosure
          className="choice-group"
          summary={
            1 + others.length + " links" +
            (links(link).duplicates ? " · " + links(link).duplicates + " " + w("repetidos", "duplicates", "repetidos") : "")
          }
        >
          <ol className="batch-list">
            {[preview!, ...others].map((v) => (
              <li key={v.id}>{v.title}</li>
            ))}
          </ol>
        </Disclosure>
      )}
      <div className="mode">
        {[false, true].map((a) => (
          <button
            key={String(a)}
            aria-pressed={a === audio}
            disabled={sending || (!a && [preview, ...others].some((v) => v?.audioOnly))}
            onClick={() => mode(a)}
          >
            {a ? <Music size={17} /> : <Film size={17} />}
            {t(a ? "audio" : "video")}
          </button>
        ))}
      </div>
      <div className="options">
        <Picker
          label={t("format")}
          value={format}
          change={(v) => {
            setFormat(v);
            output([]);
            if (!audio) setHeight(v === "mp4" ? 1080 : 0);
          }}
          choices={(audio ? audioFormats : videoFormats).map(([v]) => [v, formatName(v, lang)])}
        />
        {!audio && (
          <Picker
            label={w("Resolução", "Resolution", "Resolución")}
            value={String(height)}
            change={(v) => setHeight(Number(v))}
            choices={[
              // No height is "Best available", for MP4 too.
              ["0", t("best")],
              ...resolutions(preview).map((h): [string, string] => [String(h), "≤ " + h + "p"]),
            ]}
          />
        )}
      </div>
      {!audio && !!height && predicted && predicted.height < height && (
        <small>
          {w("Disponível", "Available", "Disponible")} · {predicted.height}p
        </small>
      )}
      {["mkv", "custom_mkv", "webm", "original", "opus", "flac"].includes(format) && <small>{t("compatibility")}</small>}
      {preview?.cursor && (
        <button
          className="load-page secondary"
          disabled={sending}
          onClick={async () => {
            const current = version.current;
            let waited = false;
            setSending(true);
            try {
              const page = await collectionPage(preview.id, preview.cursor ?? "", () => {
                waited = true;
                if (current === version.current) notify(t("busyRetrying"));
              });
              if (current === version.current)
                setPreview({
                  ...preview,
                  cursor: page.cursor,
                  entries: [...(preview.entries ?? []), ...(page.entries ?? [])],
                });
            } catch (e) {
              const code = codeOf(e);
              if (current === version.current)
                reason(
                  code === "analysis_expired" || code === "busy"
                    ? t(message(e))
                    : w(
                        "A lista mudou ou está indisponível. Analise de novo.",
                        "The list changed or is unavailable. Analyze it again.",
                        "La lista cambió o no está disponible. Analízala de nuevo.",
                      ),
                );
            } finally {
              if (waited && current === version.current) notify("");
              setSending(false);
            }
          }}
        >
          {w("Carregar próximos itens", "Load more items", "Cargar más elementos")}
        </button>
      )}
      {preview && (
        <Suspense fallback={<div className="choices-loading" aria-hidden />}>
        <Choices
          key={preview.id}
          {...{
            preview,
            others,
            options,
            update,
            lang,
            audio,
            format,
            height,
            entries,
            select,
            additional,
            output,
            saved,
            save,
            link,
          }}
          apply={(p) => {
            setFormat(p.format);
            setHeight(p.height || 0);
            setAudio(audioFormats.some(([id]) => id === p.format));
            update(p.options);
            output([]);
            choosePreset(p.id ? { ...p, id: p.id } : undefined);
          }}
        />
        </Suspense>
      )}
      {preview && (
        <div className="plan-summary" aria-live="polite">
          <small>
            {formatName(format, lang)} ·{" "}
            {options.destination === "computer"
              ? w("Computador", "Computer", "Equipo")
              : options.destination === "both"
                ? w("Celular e computador", "Phone and computer", "Teléfono y equipo")
                : w("Este celular", "This phone", "Este teléfono")}
            {plan && plan.count > 1 ? " · " + plan.count + " " + w("saídas", "outputs", "salidas") : ""}
            {estimate && !others.length && !additional.length && !options.limit && !options.cuts?.length
              ? " · ≈ " + bytes(estimate, lang)
              : ""}
          </small>
          {plan?.outputs ? (
            <OutputSummary outputs={plan.outputs} w={w} />
          ) : (
            plan?.name && <small>{plan.name}</small>
          )}
          {cpuNotes(plan?.outputs, lang).map((note) => (
            <small key={note}>{note}</small>
          ))}
          {plan?.pcTime && <small>{w("Horário do computador","Computer time","Hora del equipo")} · {plan.pcTime}</small>}
          {preset?.extras && (
            <small>
              {w(
                "Este preset leva os argumentos extras definidos no computador.",
                "This preset carries the extra arguments set on the computer.",
                "Este preset lleva los argumentos extra definidos en el equipo.",
              )}
            </small>
          )}
          {plan?.review && (
            <small>
              {w(
                "Requer aprovação no computador",
                "Needs computer approval",
                "Requiere aprobación en el equipo",
              )}
            </small>
          )}
        </div>
      )}
      <button className="primary" disabled={!online || !preview || sending || verified !== body} onClick={send}>
        <ArrowDownToLine size={19} />
        {sending
          ? "…"
          : options.at
            ? w("Agendar", "Schedule", "Programar")
            : options.now
              ? w("Baixar agora", "Download now", "Descargar ahora")
              : t("download")}
      </button>
    </section>
  );
});
/** Hands a file to the browser, which asks where it goes. */
function pull(id: string, name: string) {
  const a = document.createElement("a");
  a.href = base + "/files/" + id;
  a.download = name;
  a.click();
}
function Received({ view }: { view: Status }) {
  const t = mobileText(view.lang);
  const [error, setError] = useState<MobileText>();
  const w = words(view.lang);
  const pending = awaitingApproval(view.receipts);
  const declined = view.receipts?.filter((r) => r.declined).length ?? 0;
  const expired = view.receipts?.filter((r) => r.expired).length ?? 0;
  const saved = view.jobs.filter((j) => j.localOnly && j.state === "done");
  const jobs = view.jobs.filter((j) => !["done", "canceled"].includes(j.state));
  const control = async (id: string, action: string) => {
    try {
      setError(undefined);
      await request("/downloads/" + id + "/" + action, {});
    } catch (e) {
      setError(message(e));
    }
  };
  const [zipping, zip] = useState(false);
  // Every received file in one ZIP; the browser decides the folder, like "Save to phone".
  const saveAll = async () => {
    zip(true);
    setError(undefined);
    try {
      pull(await request<string>("/zip", {}), "Boladao.zip");
    } catch (e) {
      setError(message(e));
    } finally {
      zip(false);
    }
  };
  // The computer is asked for one byte first: Safari and Chrome save a refusal (busy, Game Mode,
  // file gone) as if it were the file, and say nothing when the computer is out of reach.
  const [taking, take] = useState("");
  const save = async (event: MouseEvent, id: string, name: string) => {
    event.preventDefault();
    if (taking) return;
    take(id);
    setError(undefined);
    try {
      await limited(10000, async (signal) => {
        const res = await fetch(base + "/files/" + id, { headers: { Range: "bytes=0-0" }, signal });
        if (!res.ok) throw await failure(res);
        await res.arrayBuffer();
      });
      pull(id, name);
    } catch (e) {
      setError(message(e));
    } finally {
      take("");
    }
  };
  return (
    <section className="op-panel received" aria-labelledby="received-title">
      <div className="line">
        <h2 id="received-title" className="section-title" tabIndex={-1}>
          <Inbox size={17} aria-hidden />
          {t("received")}
        </h2>
        {view.files.length > 0 && <span className="counter">{view.files.length}</span>}
      </div>
      {error && (
        <p role="alert" className="alert">
          <AlertCircle size={14} aria-hidden />
          <span>{t(error)}</span>
        </p>
      )}
      {view.active?.map((a) => (
        <div key={a.id}>
          <div className="line">
            <small>{t("transferring")}</small>
            <code>
              {progress(a.sent / a.total)}% · {speed(a.speed, view.lang)}
            </code>
          </div>
          <Meter value={progress(a.sent / a.total)} label={t("transferring")} />
        </div>
      ))}
      {pending > 0 && (
        <p role="status">
          {w(
            "Aguardando aprovação no computador",
            "Waiting for approval on the computer",
            "Esperando aprobación en el equipo",
          )}{" "}
          · {pending}
        </p>
      )}
      {view.receipts?.some((r) => r.follow && r.jobs) && (
        <small>
          {w(
            "Acompanhamento criado no computador",
            "Now followed on the computer",
            "Seguimiento creado en el equipo",
          )}
        </small>
      )}
      {declined > 0 && (
        <small>
          {t("declinedRequests")} · {declined}
        </small>
      )}
      {expired > 0 && (
        <small>
          {t("expiredRequests")} · {expired}
        </small>
      )}
      {saved.map((j) => (
        <article key={j.id}>
          <h2>{j.title}</h2>
          <small>
            {j.format.toUpperCase()} · {w("Salvo no computador", "Saved on the computer", "Guardado en el equipo")}
          </small>
        </article>
      ))}
      {!pending && !saved.length && !jobs.length && !view.files.length && <p>{t("empty")}</p>}
      {jobs.map((j) => {
        // A scheduled download has no progress yet: it says when it starts, without an empty bar.
        const scheduled = j.state === "queued" && !!j.at && j.at * 1000 > Date.now();
        return (
        <article key={j.id}>
          <h2>{j.title}</h2>
          <div className="line">
            <small>
              {scheduled ? w("Agendado para", "Scheduled for", "Programado para") + " " + when(j.at!, view.lang) : t(
                j.state === "failed"
                  ? jobFailure(j.error)
                  : j.state === "paused"
                    ? "paused"
                    : j.state === "queued"
                      ? "queued"
                      : j.state === "downloading"
                        ? "downloading"
                        : "processing",
              )}
            </small>
            {!scheduled && <code>{progress(j.progress)}%</code>}
          </div>
          {j.state === "queued" && !!j.waiting?.length && (
            <small role="status">{j.waiting.join(" · ")}</small>
          )}
          {!scheduled && <Meter value={progress(j.progress)} label={j.title} failed={j.state === "failed"} />}
          <div className="line">
            <code>
              {j.format.toUpperCase()}
              {j.speed > 0 ? " · " + speed(j.speed, view.lang) : ""}
              {j.eta ? " · " + clock(j.eta) : ""}
            </code>
            {j.retry && j.state === "failed" && (
              <button className="text-action" onClick={() => void control(j.id, "retry")}>
                {t("retry")}
              </button>
            )}
            {j.remote && j.state !== "failed" && (
              <div className="controls">
                <button
                  aria-label={t(j.state === "paused" ? "resume" : "pause")}
                  onClick={() => control(j.id, j.state === "paused" ? "resume" : "pause")}
                >
                  {j.state === "paused" ? <Play size={16} /> : <Pause size={16} />}
                </button>
                <button aria-label={t("cancel")} onClick={() => control(j.id, "cancel")}>
                  <X size={17} />
                </button>
              </div>
            )}
          </div>
        </article>
        );
      })}
      {view.files.length > 0 && files && <small className="received-help">{t("savedToFiles")}</small>}
      {view.files
        .slice()
        .reverse()
        .map((f) => (
          <article key={f.id}>
            <h2>{f.name}</h2>
            <div className="line">
              <small>
                <Check size={14} />
                {t("ready")}
              </small>
              <code>{bytes(f.size, view.lang)}</code>
            </div>
            <a className="primary" download={f.name} href={base + "/files/" + f.id} onClick={(e) => void save(e, f.id, f.name)}>
              <FolderDown size={18} aria-hidden />
              {taking === f.id ? "…" : t("save")}
            </a>
          </article>
        ))}
      {view.files.length > 1 && (
        <button className="secondary" disabled={zipping} onClick={() => void saveAll()}>
          <FileArchive size={17} aria-hidden />
          {zipping ? "…" : w("Salvar todos · ZIP", "Save all · ZIP", "Guardar todos · ZIP")}
        </button>
      )}
      {view.files.length > 0 && <small className="received-note">{t("temp")}</small>}
    </section>
  );
}
function savedTheme() {
  try {
    return localStorage.getItem("boladao.theme");
  } catch {
    return null;
  }
}
const light = window.matchMedia?.("(prefers-color-scheme: light)");
function Phone() {
  const [view, setView] = useState<Status>();
  // Until the computer answers: the theme last seen here, else the system's light or dark.
  const [fallback, setFallback] = useState(() => startTheme(savedTheme(), !!light?.matches));
  useEffect(() => {
    const change = () => setFallback(startTheme(savedTheme(), !!light?.matches));
    light?.addEventListener("change", change);
    return () => light?.removeEventListener("change", change);
  }, []);
  // Disconnecting ends the connection for good: the first tap asks, the second one does it.
  const [leaving, leave] = useState(false);
  useEffect(() => {
    if (!leaving) return;
    const timer = window.setTimeout(() => leave(false), 4000);
    return () => window.clearTimeout(timer);
  }, [leaving]);
  const [code, setCode] = useState("");
  const [error, setError] = useState<MobileText>();
  const [busy, setBusy] = useState(true);
  const [online, setOnline] = useState(true);
  const [waiting, setWaiting] = useState(false);
  const [epoch, setEpoch] = useState(0);
  const lang = view?.lang || navigator.language.split("-")[0];
  const t = mobileText(lang);
  const theme = view?.theme ?? fallback;
  useEffect(() => {
    try {
      if (view?.theme) localStorage.setItem("boladao.theme", view.theme);
    } catch {
      // Private mode: the system theme stays the fallback.
    }
  }, [view?.theme]);
  const root = document.documentElement;
  root.dataset.theme = theme;
  // The desktop "Reduce motion" setting applies here too, on top of the system preference.
  root.dataset.reduceMotion = String(!!view?.reduce);
  root.lang = lang === "en" ? "en" : lang === "es" ? "es" : "pt-BR";
  useEffect(() => {
    const color = getComputedStyle(root).getPropertyValue("--bg").trim();
    const meta = document.querySelector<HTMLMetaElement>('meta[name="theme-color"]');
    if (meta && color) meta.content = color;
  }, [theme]);
  const pinField = useRef<HTMLInputElement>(null);
  const connectButton = useRef<HTMLButtonElement>(null);
  // The number pad of the iPhone has no "done" and covers the button: the last digit puts it away.
  useEffect(() => {
    if (code.length === 6) connectButton.current?.focus();
  }, [code]);
  // pairing_wait: the button stays where it is, disabled for 10 s.
  const [cooling, cool] = useState(false);
  // pairing_locked: the field stays off until "Try again", once the computer shows a new code.
  const [blocked, block] = useState(false);
  const pair = async (pin: string) => {
    if (!pin) return;
    setBusy(true);
    try {
      await pairPhone(pin);
      invite = "";
      setEpoch((n) => n + 1);
      setError(undefined);
    } catch (e) {
      setError(message(e));
      setBusy(false);
      const code = codeOf(e);
      if (locked(e)) {
        setCode("");
        invite = "";
        block(true);
      } else if (code === "pairing_invalid") {
        setCode("");
        pinField.current?.focus();
        // An old QR code on a phone still connected: the connection it has goes on.
        if (pin === invite) setEpoch((n) => n + 1);
        invite = "";
      } else if (code === "pairing_wait") {
        cool(true);
        window.setTimeout(() => cool(false), 10000);
      }
    }
  };
  useEffect(() => {
    if (!epoch && invite) {
      void pair(invite);
      return;
    }
    let dead = false,
      delay = 1000;
    let retry: number | undefined, events: EventSource | undefined;
    // Back to the code screen; the device key stays for the next pairing. Without a reason,
    // what the screen already says and the code being typed stay.
    const leaveView = (reason?: MobileText) => {
      events?.close();
      events = undefined;
      window.clearTimeout(retry);
      setWaiting(false);
      setView(undefined);
      setBusy(false);
      if (!reason) return;
      setError(reason);
      setCode("");
    };
    let generation=0;
    async function connect() {
      const current=++generation;
      setOnline(false);
      window.clearTimeout(retry);
      events?.close();
      try {
        const state = await limited(10000, (signal) => request<Status>("/session", undefined, "GET", signal));
        if (dead||current!==generation) return;
        setWaiting(false);
        setView((before) => keep(before, state));
        setBusy(false);
        setOnline(true);
        events = new EventSource(base + "/events");
        events.onmessage = (e) => {
          if(dead||current!==generation)return;
          // Unchanged parts keep their identity: only the sections that moved render again.
          setView((before) => keep(before, JSON.parse(e.data) as Status));
          delay = 1000;
          setOnline(true);
        };
        events.addEventListener("closed",()=>{if(!dead&&current===generation)leaveView("closed")});
        events.onerror = () => {
          if(dead||current!==generation)return;
          events?.close();
          again();
        };
      } catch (e) {
        if (dead||current!==generation) return;
        if (codeOf(e) === "session_expired") {
          leaveView(events && "sessionExpired");
        } else again();
      }
    }
    function again() {
      if (dead) return;
      setWaiting(true);
      setOnline(false);
      retry = window.setTimeout(connect, delay);
      delay = Math.min(delay * 2, 15000);
    }
    // Back on the screen, out of the back-forward cache or on the Wi-Fi again: right now, not
    // at the end of the wait that grew meanwhile. Another tab may have paired too.
    const wake = () => {
      if (document.hidden) return;
      delay = 1000;
      void connect();
    };
    const restored = (e: PageTransitionEvent) => {
      if (e.persisted) wake();
    };
    void connect();
    document.addEventListener("visibilitychange", wake);
    window.addEventListener("online", wake);
    window.addEventListener("pageshow", restored);
    // Keeps the connection alive on the computer, and notices one that died without a word:
    // the event stream never fails by itself when the computer sleeps or leaves the network.
    const heartbeat = window.setInterval(() => {
      // Closed: the next attempt is already scheduled. Still opening counts as connected on the screen.
      if (document.hidden || !events || events.readyState === EventSource.CLOSED) return;
      const current = generation;
      limited(10000, (signal) => request("/session", undefined, "GET", signal)).catch((e) => {
        if (dead || current !== generation) return;
        if (codeOf(e) === "session_expired") leaveView("sessionExpired");
        else if (!(e instanceof ApiError)) void connect();
      });
    }, 25000);
    return () => {
      dead = true;
      events?.close();
      window.clearInterval(heartbeat);
      window.clearTimeout(retry);
      document.removeEventListener("visibilitychange", wake);
      window.removeEventListener("online", wake);
      window.removeEventListener("pageshow", restored);
    };
  }, [epoch]);
  return (
    <>
      <Suspense>
        <Backdrop theme={theme} />
      </Suspense>
      <main>
        <header>
          <div className="brand font-display">
            <span />
            Boladão
          </div>
          {view && (
            <button
              className="connection"
              data-leaving={leaving}
              aria-label={leaving ? t("disconnectConfirm") : t(online ? "online" : "reconnect") + " · " + t("disconnect")}
              onClick={async () => {
                if (!leaving) {
                  leave(true);
                  return;
                }
                leave(false);
                try {
                  await request("/session", undefined, "DELETE");
                  setView(undefined);
                  setError("closed");
                  setCode("");
                } catch {
                  setOnline(false);
                }
              }}
            >
              <i data-online={online} aria-hidden />
              <StableLabel
                options={[t("online"), t("reconnect"), t("disconnectConfirm")]}
                value={leaving ? t("disconnectConfirm") : t(online ? "online" : "reconnect")}
              />
              <LogOut size={15} aria-hidden />
            </button>
          )}
        </header>
        {view ? (
          <>
            <Composer key={"order-" + view.viewId} online={online} lang={view.lang} receipts={view.receipts} />
            <Exchange
              key={"send-" + view.viewId}
              lang={view.lang}
              online={online}
              exchange={view.exchange}
              limits={view.limits}
              formats={view.formats}
            />
            <Messages
              key={"text-" + view.viewId}
              lang={view.lang}
              messages={view.exchange?.messages}
              text={view.exchange?.text}
            />
            <Received key={"files-"+view.viewId} view={view} />
          </>
        ) : (
          <form
            className="op-panel pairing"
            onSubmit={(e) => {
              e.preventDefault();
              if (blocked) {
                block(false);
                setError(undefined);
                window.setTimeout(() => pinField.current?.focus());
                return;
              }
              void pair(code || invite);
            }}
          >
            <Smartphone size={29} />
            <h1 className="font-display">{t("title")}</h1>
            <p>{t("enter")}</p>
            <input
              ref={pinField}
              aria-label={t("pin")}
              disabled={blocked}
              inputMode="numeric"
              autoComplete="one-time-code"
              maxLength={6}
              placeholder="000000"
              value={code}
              onChange={(e) => setCode(e.target.value.replace(/\D/g, ""))}
            />
            {waiting && (
              // No answer yet: it keeps trying on its own (1 s, doubling up to 15 s).
              <p role="status">
                {t("noResponse")} {t("reconnect")}
              </p>
            )}
            {error && (
              <p role="alert" className="alert">
                <AlertCircle size={14} aria-hidden />
                <span>{t(error)}</span>
              </p>
            )}
            <button ref={connectButton} className="primary" disabled={busy || cooling || (!blocked && code.length !== 6 && !(invite && !code))}>
              <Cable size={18} aria-hidden />
              {busy
                ? "…"
                : t(!error ? "connect" : error === "closed" || error === "sessionExpired" ? "connectAgain" : "retry")}
            </button>
          </form>
        )}
      </main>
    </>
  );
}
/** A failure while drawing would leave a blank page. The connection and the downloads live on the computer. */
class Guard extends Component<{ children: ReactNode }, { broken: boolean }> {
  state = { broken: false };
  static getDerivedStateFromError() {
    return { broken: true };
  }
  render() {
    if (!this.state.broken) return this.props.children;
    const t = mobileText(document.documentElement.lang);
    return (
      <main>
        <section className="op-panel" role="alert">
          <p>{t("crashed")}</p>
          <button className="primary" onClick={() => location.reload()}>
            {t("reload")}
          </button>
        </section>
      </main>
    );
  }
}
createRoot(document.getElementById("root")!).render(
  <Guard>
    <Phone />
  </Guard>,
);
