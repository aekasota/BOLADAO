// Cards of a phone conversation. In a connected conversation a card in a live state reads
// the live session of that phone (`usePhone().phone`: batches, reviews, link review) and its
// own transfers, matched by `ref`; a finished card reads only its `phone_events`.
import React, { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import {
  AlertCircle,
  Check,
  Copy,
  CopyCheck,
  Download,
  File as FileIcon,
  FileUp,
  Files,
  FolderOpen,
  Link as LinkIcon,
  SlidersHorizontal,
} from "../../ui/icons";
import { create } from "zustand";
import { api, type PhoneEvent, type PhoneReview } from "../../lib/ipc";
import { useAppStore } from "../../stores/appStore";
import { useQueueStore } from "../../stores/queueStore";
import { useShallow } from "zustand/react/shallow";
import { rootFor, useSettingsStore } from "../../stores/settingsStore";
import { Bubble } from "../../ui/Bubble";
import { Checkbox } from "../../ui/Checkbox";
import { Disclosure } from "../../ui/Disclosure";
import { Progress } from "../../ui/Progress";
import { StableLabel } from "../../ui/StableLabel";
import { Tooltip } from "../../ui/Tooltip";
import { OutputSummary } from "../../ui/OutputSummary";
import { Button, StripeProgress, Toggle } from "../../ui/Primitives";
import { formatDateTime, formatTime } from "../../i18n";
import { bytes, binary, progress, speed } from "../../mobile/api";
import { audioFormats, sharedLink } from "../../mobile/order";
// `words` from its own module; the phone page's Exchange screen stays out of the desktop.
import { words } from "../../mobile/words";
import type { Batch } from "../../mobile/Exchange";
import { exchange, usePhone } from "./context";
import { middle, shortPath, transfersOf } from "./model";
import { FileName } from "./FileName";
import { actionError, count, type PhoneKey } from "./text";

type Review = PhoneReview;

function Time({ at }: { at: number }) {
  const { lang } = usePhone();
  return (
    <time className="phone-card-time" dateTime={new Date(at).toISOString()}>
      {formatTime(at, lang)}
    </time>
  );
}
function Failure({ text, quota }: { text?: string; quota?: boolean }) {
  const { t, close } = usePhone();
  if (!text) return null;
  return (
    <p className="phone-card-error" role="alert">
      <AlertCircle size={13} aria-hidden />
      <span>{text}</span>
      {/* quota: the limit lives in Settings → Phone → Received files. */}
      {quota && (
        <button
          type="button"
          className="phone-text-action"
          onClick={() => {
            useAppStore.getState().setActiveTab("settings", "received");
            close();
          }}
        >
          {t("openSettings")}
        </button>
      )}
    </p>
  );
}
/**
 * Requests whose files couldn't get the "downloaded from the internet" mark (exFAT, FAT32
 * or network folders; the backend sends `exchange.unmarked`).
 */
function Unmarked({ id }: { id?: string | null }) {
  const { t, phone } = usePhone();
  const list = (phone?.exchange as { unmarked?: string[] } | null | undefined)?.unmarked;
  if (!id || !list?.includes(id)) return null;
  return (
    <p className="phone-card-note" role="note">
      <AlertCircle size={13} aria-hidden />
      <span>{t("unmarked")}</span>
    </p>
  );
}
function Path({ path }: { path?: string | null }) {
  const { t } = usePhone();
  return (
    <Tooltip content={path || undefined}>
      <span className="phone-path selectable">
        <FolderOpen size={13} aria-hidden />
        <span>{path ? t("saveIn", { folder: shortPath(path) }) : t("chooseFolder")}</span>
      </span>
    </Tooltip>
  );
}
async function copyText(text: string) {
  try {
    await navigator.clipboard.writeText(text);
    return true;
  } catch {
    return false;
  }
}

/** Text bubble with its copy button and, for a single link, the link actions. */
export function TextRow({ event, tail }: { event: PhoneEvent; tail: boolean }) {
  const { t, lang, close } = usePhone();
  const [copied, setCopied] = useState("");
  useEffect(() => {
    if (!copied) return;
    const timer = window.setTimeout(() => setCopied(""), 1600);
    return () => window.clearTimeout(timer);
  }, [copied]);
  const link = sharedLink(event.title);
  const copy = async (what: string, text: string) => {
    if (await copyText(text)) setCopied(what);
  };
  return (
    <div className="phone-text" data-side={event.direction}>
      <div className="phone-text-row">
        <Bubble
          side={event.direction}
          tail={tail}
          time={formatTime(event.at, lang)}
          dateTime={new Date(event.at).toISOString()}
        >
          {event.title}
        </Bubble>
        <button
          type="button"
          className="phone-icon phone-copy"
          aria-label={t("copy")}
          onClick={() => void copy("text", event.title)}
        >
          {copied === "text" ? <Check size={13} aria-hidden /> : <Copy size={13} aria-hidden />}
        </button>
      </div>
      {link && (
        <div className="phone-links">
          {event.direction === "in" && (
            <button
              type="button"
              className="phone-text-action"
              onClick={() => {
                const store = useAppStore.getState();
                store.setPendingUrlToLoad(link);
                store.setActiveTab("download");
                close();
              }}
            >
              {t("useInDownload")}
            </button>
          )}
          <button type="button" className="phone-text-action" onClick={() => void copy("link", link)}>
            {copied === "link" ? t("copied") : t("copyLink")}
          </button>
        </div>
      )}
    </div>
  );
}

function CardBox({
  side,
  busy,
  compact,
  children,
}: {
  side: "in" | "out";
  busy?: boolean;
  compact?: boolean;
  children: React.ReactNode;
}) {
  return (
    <section className="phone-card" data-side={side} data-compact={compact || undefined} aria-busy={busy || undefined}>
      {children}
    </section>
  );
}
function CardHead({ icon, title, at, muted }: { icon: React.ReactNode; title: string; at?: number; muted?: boolean }) {
  return (
    <header className="phone-card-head" data-muted={muted || undefined}>
      {icon}
      <strong>{title}</strong>
      {at !== undefined && <Time at={at} />}
    </header>
  );
}

// ─── Download requested on the phone (`download` in) ───────────────────────────

function QueueState({ ids }: { ids: string[] }) {
  const { t, close } = usePhone();
  const jobs = useQueueStore(useShallow((s) => s.jobs.filter((j) => ids.includes(j.id))));
  const failed = jobs.some((j) => j.state === "failed");
  const done = jobs.length > 0 && jobs.every((j) => j.state === "done");
  const running = jobs.find((j) => ["downloading", "postprocessing", "workshop"].includes(j.state));
  const pct = jobs.length ? jobs.reduce((n, j) => n + (j.progress?.pct ?? 0), 0) / jobs.length : 0;
  const view = (
    <button
      type="button"
      className="phone-text-action"
      onClick={() => {
        useAppStore.getState().setActiveTab("queue");
        close();
      }}
    >
      {t("viewQueue")}
    </button>
  );
  return (
    <div className="phone-card-state">
      {running && <StripeProgress pct={pct} state={running.state} speedBps={0} height={6} />}
      <div className="phone-card-line">
        <span data-tone={failed ? "warn" : done ? "ok" : undefined}>
          {failed
            ? t("failed")
            : done
              ? t("done")
              : running
                ? t("downloading", { pct: progress(pct) + "%" })
                : t("queued")}
        </span>
        {view}
      </div>
    </div>
  );
}
function LiveRequest({ r, at }: { r: Review; at?: number }) {
  const { t, lang, phone } = usePhone();
  const w = words(lang);
  const [folder, choose] = useState("");
  const [excluded, exclude] = useState(() => new Set(r.duplicates));
  const [busy, lock] = useState(false);
  const [error, fail] = useState("");
  const duplicates = r.duplicates ?? [];
  const ids = r.slots?.filter((_, i) => !excluded.has(i));
  const persistent = !r.follow && (r.destination === "computer" || r.destination === "both");
  // Without a chosen folder it saves where Download would: the mode's folder.
  const settings = useSettingsStore((s) => s.settings);
  const defaultRoot = rootFor(settings, audioFormats.some(([id]) => id === r.format) ? "audio" : "video");
  const dest =
    r.destination === "computer" ? t("destComputer") : r.destination === "both" ? t("destBoth") : t("destPhone");
  const act = async (action: string, args: Record<string, unknown>) => {
    lock(true);
    fail("");
    try {
      await exchange(phone?.device, action, args);
    } catch (e) {
      fail(t(actionError(e)));
    } finally {
      lock(false);
    }
  };
  return (
    <CardBox side="in" busy={busy}>
      <CardHead
        icon={<Download size={16} aria-hidden />}
        title={r.follow ? t("followTitle") : t("requestTitle", { n: r.count })}
        at={at}
      />
      <p className="phone-card-body phone-clamp">
        {r.platform} · {r.title}
      </p>
      <p className="phone-card-meta">
        {r.format.toUpperCase()} · {dest}
        {r.at ? " · " + t("scheduled", { when: formatDateTime(r.at * 1000, lang) }) : r.priority ? " · " + t("priority") : ""}
      </p>
      {r.follow && (
        <p className="phone-card-meta">
          {t("followDetail")}
          {r.follow.include ? " · " + r.follow.include : ""}
          {r.follow.minimum ? " · ≥ " + r.follow.minimum + "\u00a0s" : ""}
          {r.follow.shorts ? " · Shorts" : ""}
        </p>
      )}
      {r.outputs && !r.follow && <OutputSummary outputs={r.outputs} w={w} />}
      {!r.follow && r.unknown && <p className="phone-card-meta">{t("unknownDuration")}</p>}
      {!r.follow && duplicates.length > 0 && (
        <Disclosure
          summary={
            <>
              <CopyCheck size={13} aria-hidden />
              {t("duplicatesLabel")}
              <span className="ui-section-count">· {duplicates.length}</span>
            </>
          }
          defaultOpen
        >
          <p className="phone-card-meta">{t("duplicatesHint")}</p>
          <div className="phone-dupes">
            {duplicates.map((i) => {
              const output = r.outputs?.[i];
              return (
                <Checkbox
                  key={i}
                  disabled={busy}
                  checked={!excluded.has(i)}
                  label={(output?.name || "#" + (i + 1)) + (output?.format ? " · " + output.format : "")}
                  onCheckedChange={(on) => {
                    const next = new Set(excluded);
                    if (on) next.delete(i);
                    else next.add(i);
                    exclude(next);
                  }}
                />
              );
            })}
          </div>
        </Disclosure>
      )}
      <div className="phone-actions">
        <Button size="sm"
          variant="primary"
          disabled={busy || (!r.follow && ids?.length === 0)}
          onClick={() =>
            void act("download_accept", {
              id: r.id,
              expected: r.follow ? undefined : ids,
              destinationPath: folder || undefined,
            })
          }
        >
          {!r.follow && duplicates.length > 0 ? t("acceptCount", { n: ids?.length ?? 0 }) : t("accept")}
        </Button>
        <Button size="sm" disabled={busy} onClick={() => void act("download_decline", { id: r.id })}>
          {t("decline")}
        </Button>
      </div>
      <Failure text={error} />
      {persistent && (
        <>
          <Path path={folder || defaultRoot} />
          <div className="phone-links">
            <button
              type="button"
              className="phone-text-action"
              disabled={busy}
              onClick={async () => {
                if (folder) {
                  choose("");
                  return;
                }
                try {
                  const path = await open({ directory: true, multiple: false });
                  if (typeof path === "string") choose(path);
                } catch {
                  fail(t("folder_missing"));
                }
              }}
            >
              {folder ? t("useDefault") : t("changeDestination")}
            </button>
          </div>
        </>
      )}
    </CardBox>
  );
}
export function RequestCard({ events }: { events: PhoneEvent[] }) {
  const { t, phone } = usePhone();
  const e = events[events.length - 1];
  const review = e.state === "pending" ? phone?.reviews.find((r) => r.id === e.ref) : undefined;
  if (review) return <LiveRequest r={review} at={events[0].at} />;
  const final = e.state === "declined" || e.state === "expired";
  return (
    <CardBox side="in" compact={final}>
      <CardHead icon={<Download size={16} aria-hidden />} title={e.title || t("requestTitle", { n: 1 })} at={events[0].at} muted={final} />
      {e.state === "queued" && e.ref ? (
        <QueueState ids={e.ref.split(",")} />
      ) : (
        // Queued without job ids (no ref) still reads "Queued", never "Expired".
        <p className="phone-card-meta" data-muted={e.state === "expired" || undefined}>
          {t(
            e.state === "declined"
              ? "declined"
              : e.state === "pending" || e.state === "queued"
                ? "queued"
                : "expired",
          )}
        </p>
      )}
    </CardBox>
  );
}

/** Pending requests of the phone's live session, outside its conversation (Queue view). */
export function LiveRequests() {
  const { phone } = usePhone();
  return <>{phone?.reviews.map((r) => <LiveRequest key={r.slots?.join("-") ?? r.id} r={r} />)}</>;
}

// ─── Link sent for review (`link` in) ─────────────────────────────────────────

function host(url: string) {
  try {
    return new URL(url).hostname;
  } catch {
    return url;
  }
}
export function LinkCard({ events, live }: { events?: PhoneEvent[]; live?: { id: string; host: string } }) {
  const { t, phone, close } = usePhone();
  const e = events?.[events.length - 1];
  const review = live ?? (e?.state === "pending" && phone?.linkReview?.id === e.ref ? phone.linkReview : undefined);
  const [busy, lock] = useState(false);
  const [error, fail] = useState("");
  const resolve = async (accept: boolean) => {
    if (!review) return;
    lock(true);
    fail("");
    try {
      // The link belongs to this phone's session; without it the phone has left.
      if (!phone) throw "offline";
      const url = await invoke<string | null>("resolve_link", { device: phone.device, id: review.id, accept });
      if (url) {
        const store = useAppStore.getState();
        store.setPendingUrlToLoad(url);
        store.setActiveTab("download");
        close();
      }
    } catch (error) {
      // receipt_conflict here means the link expired.
      const key = actionError(error);
      fail(t(key === "receipt_conflict" || key === "unknownError" ? "linkExpired" : key));
    } finally {
      lock(false);
    }
  };
  const final = !review && e && e.state !== "opened";
  return (
    <CardBox side="in" busy={busy} compact={final}>
      <CardHead icon={<LinkIcon size={16} aria-hidden />} title={t("linkTitle")} at={events?.[0].at} muted={final} />
      <p className="phone-card-mono">{review?.host ?? host(e?.title ?? "")}</p>
      {review ? (
        <>
          <p className="phone-card-body">{t("linkBody")}</p>
          <div className="phone-actions">
            <Button size="sm" variant="primary" disabled={busy} onClick={() => void resolve(true)}>
              {t("openInDownload")}
            </Button>
            <Button size="sm" disabled={busy} onClick={() => void resolve(false)}>
              {t("decline")}
            </Button>
          </div>
          <Failure text={error} />
        </>
      ) : (
        <p className="phone-card-meta">
          {t(e?.state === "opened" ? "openedInDownload" : e?.state === "declined" ? "declined" : "expired")}
        </p>
      )}
    </CardBox>
  );
}

// ─── Files from the phone (`file` in) ───────────────────────────────────────────

type Draft = { path?: string; remember?: boolean; keep?: boolean; busy?: boolean; error?: PhoneKey; model?: boolean };
/** Choices made on a pending request survive the panel switching views. */
const useDrafts = create<Record<string, Draft>>(() => ({}));
function patch(id: string, change: Draft) {
  useDrafts.setState((drafts) => ({ ...drafts, [id]: { ...drafts[id], ...change } }));
}
export function resetDrafts() {
  useDrafts.setState({}, true);
}
function useReceiveFolder() {
  const saved = useSettingsStore((s) => s.settings.receive_folder);
  const [system, set] = useState<string | null>();
  useEffect(() => {
    void invoke<string | null>("receive_default")
      .then(set)
      .catch(() => set(null));
  }, []);
  return { saved, path: saved || system };
}
function useSpeech() {
  const speech = useAppStore((s) => s.binsStatus.capabilities.has_whisper);
  const [installed, ready] = useState<boolean>();
  useEffect(() => {
    let live = true;
    void invoke<boolean>("speech_model", { model: "base", action: "status" })
      .then((ok) => {
        if (live) ready(ok);
      })
      .catch(() => {});
    return () => {
      live = false;
    };
  }, []);
  return { speech, installed };
}
const FOLDER_ERRORS: PhoneKey[] = ["storage_full", "folder_denied", "folder_missing"];

function FileRows({ batch, busy, act }: { batch: Batch; busy: boolean; act: (a: string, id: string) => void }) {
  const { t, lang } = usePhone();
  const { request: r, files } = batch;
  const conversion = r.formats.length > 0;
  const rows = r.items.map((item, i) => {
    const file = files[i];
    return (
      <div key={file.id} className="phone-file" data-canceled={file.canceled || undefined}>
        <Tooltip content={item.name}>
          <FileName name={item.name} />
        </Tooltip>
        <span className="phone-file-size">{bytes(item.size, lang)}</span>
        {file.canceled ? (
          <span className="phone-file-note">{t("canceled")}</span>
        ) : file.done && !conversion ? (
          <button type="button" className="phone-text-action" disabled={busy} onClick={() => act("reveal", file.id)}>
            {t("showInFolder")}
          </button>
        ) : !file.done && !file.processing && files.length > 1 ? (
          <button type="button" className="phone-text-action" disabled={busy} onClick={() => act("cancel_item", file.id)}>
            {t("remove")}
          </button>
        ) : (
          <span />
        )}
      </div>
    );
  });
  if (r.items.length <= 3) return <div className="phone-files">{rows}</div>;
  return (
    <Disclosure
      summary={
        <>
          <Files size={13} aria-hidden />
          {t("viewFilesLabel")}
          <span className="ui-section-count">· {r.items.length}</span>
        </>
      }
    >
      <div className="phone-files phone-files-scroll">{rows}</div>
    </Disclosure>
  );
}

/** A request from the phone while it is live: pending, verifying, receiving, waiting… */
export function LiveReceive({ batch, at }: { batch: Batch; at?: number }) {
  const { t, lang, phone } = usePhone();
  const { request: r, files, approved } = batch;
  const quota = useSettingsStore((s) => s.settings.upload_session_gib ?? 32);
  const draft = useDrafts((s) => s[r.id]) ?? {};
  const { path } = useReceiveFolder();
  const { speech, installed } = useSpeech();
  const change = useRef<HTMLButtonElement>(null);
  const target = draft.path || path;
  const active = files.filter((f) => !f.canceled);
  const total = r.items.reduce((sum, item, i) => sum + (files[i]?.canceled ? 0 : item.size), 0);
  const received = active.reduce((n, f) => n + (f.done ? (r.items[files.indexOf(f)]?.size ?? f.offset) : f.offset), 0);
  const conversion = r.formats.length > 0;
  const needsModel = r.formats.includes("srt");
  const saving = !conversion || !!draft.keep;
  const pending = !approved && active.some((f) => !f.done);
  const folderProblem = !!draft.error && FOLDER_ERRORS.includes(draft.error);
  const act = async (command: string, id = r.id) => {
    if (useDrafts.getState()[r.id]?.busy) return;
    patch(r.id, { busy: true, error: undefined });
    try {
      if (command === "pick") {
        const choice = await open({ directory: true });
        if (typeof choice === "string") patch(r.id, { path: choice, remember: false, error: undefined });
        change.current?.focus();
      } else if (command === "default" && draft.path) {
        await useSettingsStore.getState().updateSettings({ receive_folder: draft.path });
      } else {
        await exchange(phone?.device, command, {
          id,
          expected: active.map((f) => f.id),
          destinationPath: saving ? draft.path : undefined,
          keepCopy: !!draft.keep,
        });
      }
    } catch (error) {
      const key = actionError(error);
      // "Show in folder" on a file whose folder is gone is not a destination problem.
      patch(r.id, { error: command === "reveal" && key === "folder_missing" ? "revealMissing" : key });
    } finally {
      patch(r.id, { busy: false });
    }
  };
  const doneCount = active.filter((f) => f.done).length;
  const processing = files.some((f) => f.processing);
  const away = !!phone?.away;
  const n = active.length;
  let title: string;
  let body: React.ReactNode = null;
  const finished = !pending && !conversion && n > 0 && active.every((f) => f.done);
  if (pending) {
    title = count(t, conversion ? "wantsConvertOne" : "wantsSendOne", conversion ? "wantsConvertMany" : "wantsSendMany", n);
  } else if (finished) {
    // "Received" only once every file is published in the folder.
    title = count(t, "receivedOne", "receivedMany", n, { size: bytes(total, lang) });
  } else if (processing && !conversion) {
    title = t("publishing");
    body = <Progress value={null} label={title} />;
  } else if (conversion && active.every((f) => f.done || f.processing)) {
    title = t("converting");
    body = <Progress value={null} label={title} />;
  } else if (away) {
    title = t("waitingPhone");
    body = <Progress value={total ? received / total : 0} label={title} paused />;
  } else {
    title = t("receiving", { i: Math.min(n, doneCount + 1), n });
    body = (
      <>
        <Progress value={total ? received / total : 0} label={title} />
        <div className="phone-card-line">
          <span className="phone-card-mono">{progress(total ? received / total : 0)}%</span>
          <button type="button" className="phone-text-action" disabled={draft.busy} onClick={() => void act("reject")}>
            {t("cancel")}
          </button>
        </div>
      </>
    );
  }
  const detail = conversion
    ? [
        t("convertDetail"),
        r.formats.map((f) => f.toUpperCase()).join(" + "),
        r.limit ? t("upTo", { size: bytes(r.limit, lang) }) : "",
        r.cuts.length ? t("cuts", { ranges: r.cuts.map(([a, b]) => `${a}–${b}\u00a0s`).join(", ") }) : "",
      ]
        .filter(Boolean)
        .join(" · ")
    : bytes(total, lang);
  const recreated = phone?.exchange?.recreated?.find((x) => x.batch === r.id);
  return (
    <CardBox side="in" busy={!!draft.busy}>
      <CardHead
        icon={finished ? <Check size={16} aria-hidden className="phone-ok" /> : <FileUp size={16} aria-hidden />}
        title={title}
        at={at}
      />
      {!finished && <p className={conversion ? "phone-card-meta" : "phone-card-mono"}>{detail}</p>}
      <FileRows batch={batch} busy={!!draft.busy} act={(a, id) => void act(a, id)} />
      {recreated && <p className="phone-card-meta">{t("folderRecreated", { path: recreated.path })}</p>}
      <Unmarked id={r.id} />
      {pending && needsModel &&
        (!speech ? (
          <p className="phone-card-meta" data-tone="warn">
            {t("whisperUnavailable")}
          </p>
        ) : (
          installed === false && (
            <Toggle label={t("whisper")} checked={!!draft.model} onChange={(model) => patch(r.id, { model })} />
          )
        ))}
      {pending && conversion && (
        <Toggle label={t("keepCopy")} checked={!!draft.keep} onChange={(keep) => patch(r.id, { keep })} />
      )}
      {pending ? (
        <div className="phone-actions">
          <Button size="sm"
            variant="primary"
            disabled={
              !!draft.busy ||
              folderProblem ||
              (saving && !target) ||
              (needsModel && (!speech || installed === undefined || (!installed && !draft.model)))
            }
            onClick={() => void act(draft.remember && !conversion ? "approve_session" : "approve")}
          >
            <StableLabel options={[t("accept"), t("verifying")]} value={draft.busy ? t("verifying") : t("accept")} />
          </Button>
          <Button size="sm" disabled={!!draft.busy} onClick={() => void act("reject")}>
            {t("decline")}
          </Button>
        </div>
      ) : (
        body
      )}
      <Failure text={draft.error ? t(draft.error) : undefined} quota={draft.error === "quota"} />
      {pending && saving && (
        <>
          <Path path={target} />
          <div className="phone-links">
            {/* With a folder problem the way out stands out as a secondary button. */}
            <button
              type="button"
              ref={change}
              className={folderProblem ? "phone-sm-button" : "phone-text-action"}
              disabled={draft.busy}
              onClick={() => void act("pick")}
            >
              {t("changeDestination")}
            </button>
            {draft.path && draft.path !== path && (
              <>
                <button type="button" className="phone-text-action" disabled={draft.busy} onClick={() => void act("default")}>
                  {t("setDefault")}
                </button>
                <button
                  type="button"
                  className="phone-text-action"
                  disabled={draft.busy}
                  onClick={() => patch(r.id, { path: undefined, error: undefined })}
                >
                  {t("useDefault")}
                </button>
              </>
            )}
          </div>
        </>
      )}
      {pending && !conversion && (
        <Disclosure
          summary={
            <>
              <SlidersHorizontal size={13} aria-hidden />
              {t("options")}
            </>
          }
        >
          <Toggle
            label={t("autoToggle")}
            checked={!!draft.remember}
            disabled={draft.busy}
            onChange={(remember) => patch(r.id, { remember })}
          />
          <p className="phone-card-meta">{t("autoDetail", { quota: binary(quota * 1024 ** 3, lang) })}</p>
        </Disclosure>
      )}
    </CardBox>
  );
}

/** Final states of a request from the phone, from its events alone. */
function FinalReceive({ events }: { events: PhoneEvent[] }) {
  const { t, lang } = usePhone();
  const states = events.map((e) => e.state);
  const total = events.reduce((n, e) => n + (e.size ?? 0), 0);
  const got = events.filter((e) => e.state === "received");
  const failed = events.filter((e) => e.state === "failed");
  const at = events[0].at;
  if (states.every((s) => s === "returned"))
    return (
      <CardBox side="in">
        <CardHead icon={<Check size={16} aria-hidden className="phone-ok" />} title={t("returned")} at={at} />
        {got.length > 0 && <Revealable events={got} />}
        <Unmarked id={events[0].ref} />
      </CardBox>
    );
  if (got.length && failed.length)
    return (
      <CardBox side="in">
        <CardHead icon={<FileUp size={16} aria-hidden />} title={t("partial", { a: got.length, b: failed.length })} at={at} />
        <Revealable events={events} />
        <p className="phone-card-meta">{t("partialHint")}</p>
      </CardBox>
    );
  if (got.length === events.length)
    return (
      <CardBox side="in">
        <CardHead
          icon={<Check size={16} aria-hidden className="phone-ok" />}
          title={count(t, "receivedOne", "receivedMany", got.length, { size: bytes(total, lang) })}
          at={at}
        />
        <Revealable events={got} />
        <Unmarked id={events[0].ref} />
      </CardBox>
    );
  if (failed.length)
    return (
      <CardBox side="in">
        <CardHead icon={<AlertCircle size={16} aria-hidden className="phone-warn" />} title={t("receiveFailed")} at={at} />
        <p className="phone-card-meta">{t("partialHint")}</p>
      </CardBox>
    );
  const key: PhoneKey = states.includes("declined") ? "declined" : states.includes("canceled") ? "canceled" : "expired";
  return (
    <CardBox side="in" compact>
      <CardHead icon={<FileUp size={16} aria-hidden />} title={t(key)} at={at} muted />
      <p className="phone-card-meta">{events.map((e) => middle(e.title)).join(" · ")}</p>
    </CardBox>
  );
}
function Revealable({ events }: { events: PhoneEvent[] }) {
  const { t, lang } = usePhone();
  const [missing, setMissing] = useState(false);
  const reveal = (path: string | null) => {
    if (!path) return;
    setMissing(false);
    void api.revealInExplorer(path).catch(() => setMissing(true));
  };
  const error = <Failure text={missing ? t("revealMissing") : undefined} />;
  if (events.length === 1 && events[0].path)
    return (
      <>
        <div className="phone-card-line">
          <Tooltip content={events[0].title}>
            <FileName name={events[0].title} />
          </Tooltip>
          <Button size="sm" onClick={() => reveal(events[0].path)}>
            {t("showInFolder")}
          </Button>
        </div>
        {error}
      </>
    );
  return (
    <>
    <div className="phone-files">
      {events.map((e) => (
        <div key={e.id} className="phone-file">
          <Tooltip content={e.title}>
            <FileName name={e.title} />
          </Tooltip>
          <span className="phone-file-size">{e.size !== null ? bytes(e.size, lang) : ""}</span>
          {e.state === "failed" ? (
            <span className="phone-file-note" data-tone="warn">
              {t("failed")}
            </span>
          ) : e.path ? (
            <button type="button" className="phone-text-action" onClick={() => reveal(e.path)}>
              {t("showInFolder")}
            </button>
          ) : (
            <span />
          )}
        </div>
      ))}
    </div>
    {error}
    </>
  );
}
export function ReceiveCard({ events }: { events: PhoneEvent[] }) {
  const { phone } = usePhone();
  const ref = events[0].ref;
  const batch = phone?.exchange?.batches.find((b) => b.request.id === ref);
  if (batch) return <LiveReceive batch={batch} at={events[0].at} />;
  return <FinalReceive events={events} />;
}

// ─── Sent to the phone (`file` out and `download` out) ─────────────────────────

export function SentCard({ events, kind }: { events: PhoneEvent[]; kind: "file" | "download" }) {
  const { t, lang, status, phone, close } = usePhone();
  const e = events[events.length - 1];
  const job = useQueueStore((s) => (kind === "download" ? s.jobs.find((j) => j.id === e.ref) : undefined));
  // Only this phone's transfers: another phone may be receiving a file with the same ref.
  const transfer = transfersOf(status, phone).find((a) => (a as { file?: string }).file === e.ref);
  const [error, fail] = useState("");
  const viewQueue = (
    <button
      type="button"
      className="phone-text-action"
      onClick={() => {
        useAppStore.getState().setActiveTab("queue");
        close();
      }}
    >
      {t("viewQueue")}
    </button>
  );
  let state: React.ReactNode;
  if (transfer) {
    const pct = transfer.total ? transfer.sent / transfer.total : 0;
    const label = t("sending", { pct: progress(pct) + "%", speed: speed(transfer.speed, lang) });
    state = (
      <>
        <Progress value={pct} label={label} />
        <div className="phone-card-line">
          <span className="phone-card-mono phone-card-oneline">{label}</span>
          <button
            type="button"
            className="phone-text-action"
            onClick={() => void api.mobile("cancel", { id: transfer.id }).catch(() => fail(t("unknownError")))}
          >
            {t("cancel")}
          </button>
        </div>
      </>
    );
  } else if (kind === "download" && job && !["done", "failed", "canceled"].includes(job.state)) {
    const running = ["downloading", "postprocessing", "workshop"].includes(job.state);
    state = (
      <>
        {running && <StripeProgress pct={job.progress.pct} state={job.state} speedBps={job.progress.speed_bps} height={6} />}
        <p className="phone-card-meta">
          {job.state === "downloading"
            ? t("downloadingPC", { pct: progress(job.progress.pct) + "%" })
            : running
              ? t("processingPC")
              : t("queuedPC")}
        </p>
      </>
    );
  } else if (e.state === "failed" || job?.state === "failed") {
    state = (
      <div className="phone-card-line">
        <span data-tone="warn">{t(kind === "download" ? "downloadFailed" : "sendFailed")}</span>
        {kind === "download" ? (
          viewQueue
        ) : e.path ? (
          <button
            type="button"
            className="phone-text-action"
            onClick={() => void exchange(phone?.device, "share", { paths: [e.path] }).catch((x) => fail(t(actionError(x))))}
          >
            {t("retry")}
          </button>
        ) : null}
      </div>
    );
  } else if (kind === "download" && e.state === "queued") {
    state = <p className="phone-card-meta">{t("queuedPC")}</p>;
  } else if (e.state === "available") {
    state = (
      <>
        <p className="phone-card-line">
          <span data-tone="ok">
            <Check size={14} aria-hidden /> {t("available")}
          </span>
        </p>
        {kind === "download" && <p className="phone-card-meta">{t("available24")}</p>}
      </>
    );
  } else {
    state = <p className="phone-card-meta">{t(e.state === "canceled" ? "canceled" : "expired")}</p>;
  }
  const finalState = !transfer && (e.state === "expired" || e.state === "canceled");
  return (
    <CardBox side="out" compact={finalState}>
      <header className="phone-card-head" data-muted={finalState || undefined}>
        {kind === "download" ? <Download size={16} aria-hidden /> : <FileIcon size={16} aria-hidden />}
        <Tooltip content={e.title}>
          <FileName name={e.title} strong />
        </Tooltip>
        {e.size !== null && <span className="phone-file-size">{bytes(e.size, lang)}</span>}
      </header>
      {state}
      <Failure text={error} />
    </CardBox>
  );
}
