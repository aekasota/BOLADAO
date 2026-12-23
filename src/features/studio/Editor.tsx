import React, { useCallback, useEffect, useMemo, useRef, useState, useSyncExternalStore } from "react";
import * as Dialog from "@radix-ui/react-dialog";
import { invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import {
  AlertCircle,
  ArrowLeftToLine,
  ArrowRightToLine,
  ChevronLeft,
  ChevronRight,
  Copy,
  FolderOpen,
  Plus,
  Redo2,
  Scissors,
  Undo2,
  X,
} from "../../ui/icons";
import { Button, Disclosure, NumberField, StableLabel, TimeField, Toggle, Tooltip, TooltipKey } from "../../ui/Primitives";
import { DateField } from "../../ui/DateField";
import type { Delivery } from "../../lib/ipc";
import { PLATFORM } from "../../lib/platform";
import { keyLabel } from "../../app/shortcuts";
import { Destination } from "../../app/MobileChip";
import { useAppStore } from "../../stores/appStore";
import { useSettingsStore } from "../../stores/settingsStore";
import { useLimiterStore } from "../../stores/limiterStore";
import { formatBytes } from "../../lib/format";
import { formatCount, formatDateTime, useLang, type Lang } from "../../i18n";
import { Playback } from "./Playback";
import { Timeline } from "./Timeline";
import { CutList } from "./CutList";
import { Outputs, type OutputRow } from "./Outputs";
import { CutDraftControls } from "./CutDraftControls";
import { Metadata } from "./Metadata";
import { emptyTags, safeStem } from "./metadataModel";
import { editable, pick, STUDIO_ADD, type StudioEvent } from "./launch";
import { useWords } from "../../i18n/words";
import {
  appendCuts,
  Asset,
  audioFormats,
  blocker,
  clock,
  commit,
  Cut,
  cutId,
  filename,
  forkRecipe,
  full,
  GIF_SECONDS,
  gifTooLong as overGif,
  gifTrim,
  hasOverlaps,
  history,
  insertAfter,
  joinName,
  makePlans,
  mapHistory,
  markAt,
  MAX_CUTS,
  MAX_PLANS,
  mediaClock,
  mergeOverlaps,
  outputKey,
  planSeconds,
  redo,
  relink,
  sizeBytes,
  studioError,
  type StudioCode,
  outputLine,
  cpuReasonText,
  sameEdit,
  type PlanSummary,
  timeEdited,
  trackOf,
  undo,
  uniqueLabel,
} from "./model";

const defaults = {
  ...emptyTags,
  subtitles: {} as Record<string, string>,
  codec: "",
  // GPU first, like the backend's single encoder policy; the person can turn it off.
  prefer_gpu: true,
  palette: 256,
  outputName: "",
  keep_tracks: false,
  height: null as number | null,
  fps: null as number | null,
  speed: 1,
  quick: false,
  pitch: 0,
  fade_in: 0,
  fade_out: 0,
  channel: 0,
  audio_index: 0,
  bitrate: null as number | null,
  normalize: false,
  loudness: -16,
  silence: false,
  mute: false,
};
type Options = typeof defaults;
type Recipe = { opts: Options; amount: string; unit: string };
/** Everything a person decides in the Workshop. Every change to it can be undone. */
type Doc = {
  parts: Cut[];
  formats: string[];
  join: boolean;
  perCut: boolean;
  shared: Recipe;
  /** Own settings of a format, created when that format is edited on its own. */
  recipes: Record<string, Recipe>;
  /** Name and folder exceptions per output, keyed by `outputKey` (cut id and format). */
  names: Record<string, string>;
  destinations: Record<string, string>;
  folder: string;
  at: string;
};
const blank: Doc = {
  parts: [],
  formats: [],
  join: false,
  perCut: false,
  shared: { opts: defaults, amount: "", unit: "MB" },
  recipes: {},
  names: {},
  destinations: {},
  folder: "",
  at: "",
};
type Words = ReturnType<typeof useWords>;
type Clock = ReturnType<typeof mediaClock>;
const VIDEO = ["mp4", "mkv", "webm"];
const even = (n: number) => Math.max(16, Math.round(n / 2) * 2);

/** A callback with a stable identity that always runs the latest version. */
function useStable<A extends unknown[], R>(fn: (...args: A) => R) {
  const ref = useRef(fn);
  ref.current = fn;
  return useCallback((...args: A) => ref.current(...args), []);
}

export function Editor({ paths, close }: { paths: string[]; close: () => void }) {
  const w = useWords();
  const lang = useLang();
  const settings = useSettingsStore((s) => s.settings);
  const caps = useAppStore((s) => s.binsStatus.capabilities);

  const [edits, setEdits] = useState(() => history(blank, true));
  const latest = useRef(edits);
  latest.current = edits;
  const doc = edits.present;
  const { parts, formats, perCut, shared, recipes, names, destinations, folder, at } = doc;
  const joined = doc.join && parts.length > 1;
  const edit = useCallback((fn: (d: Doc) => Doc, group?: string) => setEdits((h) => commit(h, fn, group)), []);
  const editParts = useCallback(
    (fn: (p: Cut[]) => Cut[], group?: string) =>
      edit((d) => {
        const parts = fn(d.parts);
        return parts === d.parts ? d : { ...d, parts };
      }, group),
    [edit],
  );
  // A change that changes nothing (I at the current start) is not an undo step.
  const updateCut = (id: string, patch: Partial<Cut>, group?: string) =>
    editParts((list) => {
      const i = list.findIndex((p) => p.id === id);
      const p = list[i];
      if (!p || (Object.keys(patch) as (keyof Cut)[]).every((k) => p[k] === patch[k])) return list;
      const next = list.slice();
      next[i] = { ...p, ...patch };
      return next;
    }, group);

  // The selection follows the cut's identity: reordering, undo and redo keep it on the same cut.
  const [selected, setSelected] = useState<string>();
  const lastIndex = useRef(0);
  const found = parts.findIndex((p) => p.id === selected);
  const index = found >= 0 ? found : Math.max(0, Math.min(lastIndex.current, parts.length - 1));
  lastIndex.current = index;
  const cut: Cut | undefined = parts[index];
  const asset = cut?.asset;

  const [scope, setScope] = useState("");
  const [delivery, deliver] = useState<Delivery>();
  const [summary, describe] = useState<PlanSummary[]>([]);
  const [warning, warn] = useState("");
  const [loading, setLoading] = useState<{ done: number; total: number } | null>(null);
  // Files that did not open. Only a missing file (or an unknown failure) is worth trying again.
  const [failures, setFailures] = useState<{ path: string; message: string; retry: boolean }[]>([]);
  const [dropped, setDropped] = useState(0);
  // A failed "Add to queue": a file the backend named (changed or no longer opens) or a message.
  const [problem, setProblem] = useState<{
    message: string;
    code?: StudioCode;
    stale: { path: string; code: StudioCode; message: string }[];
  }>();
  const [submitting, setSubmitting] = useState(false);
  const [confirming, setConfirming] = useState(false);
  const [hint, setHint] = useState("");
  const [loop, setLoop] = useState(false);
  const [zoom, setZoom] = useState(1);
  const player = useRef<HTMLVideoElement>(null);
  const content = useRef<HTMLDivElement>(null);
  const [time] = useState(() => mediaClock());

  // Formats that every cut can produce; a choice that stopped fitting (a file without video was
  // added after MP4 was chosen) is kept but left out of the outputs, with a notice.
  const allVideo = parts.every((p) => p.asset.video);
  const allAudio = parts.every((p) => p.asset.audio.length);
  const available = [
    ...(allVideo ? [...VIDEO, "gif", "png"] : []),
    // SRT is a transcription: the FFmpeg of Linux and macOS has no Whisper filter.
    ...(allAudio ? [...audioFormats, ...(caps.has_whisper ? ["srt"] : [])] : []),
  ];
  const usable = formats.filter((f) => available.includes(f));
  const unusable = formats.filter((f) => !available.includes(f));
  const activeScope = usable.includes(scope) ? scope : "";
  const recipe = recipes[activeScope] ?? shared;
  const { opts, amount, unit } = recipe;
  const selectedFormats = activeScope ? [activeScope] : usable;
  const patchRecipe = (fn: (r: Recipe) => Recipe, group?: string) => {
    const s = activeScope;
    edit((d) => {
      const base = s ? (d.recipes[s] ?? forkRecipe(d.shared)) : d.shared;
      const next = fn(base);
      if (next === base) return d;
      return s ? { ...d, recipes: { ...d.recipes, [s]: next } } : { ...d, shared: next };
    }, group && group + "@" + s);
  };
  const setOpts = (patch: Partial<Options>, group?: string) =>
    patchRecipe(
      (r) =>
        (Object.keys(patch) as (keyof Options)[]).every((k) => r.opts[k] === patch[k])
          ? r
          : { ...r, opts: { ...r.opts, ...patch } },
      group,
    );

  const track = asset ? trackOf(opts.audio_index, asset) : 0;
  const individual = !joined && (perCut || (parts.length === 1 && !!cut?.tags));
  const video = selectedFormats.some((f) => VIDEO.includes(f));
  const sources = useMemo(() => [...new Map(parts.map((p) => [p.asset.path, p.asset])).values()], [parts]);
  const metadata = sources.map(
    (a) =>
      a.streams as
        | { streams?: { codec_type: string; color_transfer?: string; pix_fmt?: string }[]; chapters?: unknown[] }
        | undefined,
  );
  const tracks = metadata.flatMap((m) => m?.streams ?? []);
  const root =
    folder ||
    (usable.length && usable.every((f) => f === "srt" || audioFormats.includes(f))
      ? settings?.music_root
      : settings?.video_root) ||
    "";
  const limit = amount ? sizeBytes(amount, unit) : null;
  const gpu = caps.hw_encoders.length > 0;
  const codecs = [
    ["", "Auto"],
    ["h264", "H.264"],
    ["hevc", "HEVC"],
    ["av1", "AV1"],
  ].filter(
    ([v]) => !v || caps.sw_encoders.includes(v === "av1" ? "libsvtav1" : v === "hevc" ? "libx265" : "libx264"),
  );

  const generated = useMemo(
    () => makePlans(parts, usable, joined, shared.opts, sizeBytes(shared.amount, shared.unit), recipes),
    // `usable` is derived from parts and formats.
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [parts, formats, joined, shared, recipes],
  );
  const keys = useMemo(
    () => generated.map((_, i) => outputKey(parts, joined, usable, i)),
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [generated],
  );
  const plans = useMemo(
    () =>
      generated.map((p, i) => ({
        ...p,
        name: safeStem(names[keys[i]] ?? "") || p.name,
        destination: delivery?.temporary ? undefined : destinations[keys[i]],
      })),
    [generated, keys, names, destinations, delivery],
  );
  const gifTooLong = overGif(generated);
  const gifSpeed = Number((recipes.gif ?? shared).opts.speed) || 1;
  // A fade longer than the output is refused by the backend; say so here, with a fix.
  const fadeOver = usable.some((f) => {
    const o = (recipes[f] ?? shared).opts;
    const outs = generated.filter((p) => p.format === f).map(planSeconds);
    const shortest = outs.length ? Math.min(...outs) : Infinity;
    return o.fade_in > shortest || o.fade_out > shortest;
  });
  const scoped = generated.filter((p) => (activeScope ? p.format === activeScope : !recipes[p.format]));
  const fadeMax = scoped.length ? Math.floor(Math.min(...scoped.map(planSeconds)) * 10) / 10 : 3600;
  const invalidSize = usable.some((f) => {
    const r = recipes[f] ?? shared;
    return VIDEO.includes(f) && !!r.amount && !sizeBytes(r.amount, r.unit);
  });
  const invalidCut = parts.findIndex(
    (p) => !(p.end - p.start >= 0.0099 && p.end <= p.asset.duration + 0.001 && p.start >= 0 && (joined || safeStem(p.label))),
  );
  const past = !!at && Date.parse(at) <= Date.now();
  // The backend refuses the whole batch on the first bad output. When a notice here already names
  // the cause (and offers the fix), its generic message would only repeat it.
  const shownWarning = fadeOver || gifTooLong || plans.length > MAX_PLANS ? "" : warning;
  const block = blocker({
    formats: usable.length,
    plans: plans.length,
    invalidCut,
    invalidSize,
    gif: gifTooLong,
    warning: fadeOver ? "fade" : shownWarning,
    root,
    past,
  });
  const reason = loading
    ? w("Aguarde a análise dos arquivos.", "Wait for the files to be analyzed.", "Espera a que se analicen los archivos.")
    : block
      ? {
          formats: w("Escolha ao menos um formato.", "Choose at least one format.", "Elige al menos un formato."),
          cut: w(
            "Confira o nome e os tempos do trecho " + (invalidCut + 1) + ".",
            "Check the name and times of clip " + (invalidCut + 1) + ".",
            "Revisa el nombre y los tiempos del corte " + (invalidCut + 1) + ".",
          ),
          plans: w(
            `São ${plans.length} saídas; o limite é ${MAX_PLANS}.`,
            `That's ${plans.length} outputs; the limit is ${MAX_PLANS}.`,
            `Son ${plans.length} salidas; el límite es ${MAX_PLANS}.`,
          ),
          gif: w(`O GIF passa de ${GIF_SECONDS} s.`, `The GIF runs past ${GIF_SECONDS} s.`, `El GIF pasa de ${GIF_SECONDS} s.`),
          size: w("Confira o tamanho máximo.", "Check the maximum size.", "Revisa el tamaño máximo."),
          warning: w("Confira o aviso acima.", "Check the notice above.", "Revisa el aviso de arriba."),
          folder: w("Escolha a pasta de destino.", "Choose the destination folder.", "Elige la carpeta de destino."),
          time: w("Escolha um horário futuro.", "Choose a future time.", "Elige una hora futura."),
        }[block.code]
      : "";

  // Opening and adding files. Runs one after another, so a drop during an analysis never cancels it.
  const generation = useRef(0);
  const tokens = useRef(new Set<string>());
  const chain = useRef(Promise.resolve());
  const notMedia = w(
    "A Oficina abre só arquivos de áudio e vídeo.",
    "The Workshop only opens audio and video files.",
    "El Taller solo abre archivos de audio y video.",
  );
  const unreadable = w(
    "Não foi possível ler este arquivo. Confira se ele abre em outro player.",
    "Couldn't read this file. Check that it opens in another player.",
    "No se pudo leer este archivo. Revisa si se abre en otro reproductor.",
  );
  const inspect = (files: string[]) => {
    const g = generation.current;
    chain.current = chain.current.then(() => inspectNow(files, g)).catch(() => {});
  };
  async function inspectNow(files: string[], g: number) {
    if (g !== generation.current) return;
    const unique = [...new Set(files)];
    const media = unique.filter(editable);
    const failed = unique.filter((f) => !editable(f)).map((path) => ({ path, message: notMedia, retry: false }));
    const added: Cut[] = [];
    setLoading({ done: 0, total: media.length });
    for (let i = 0; i < media.length; i++) {
      try {
        const a = await invoke<Asset>("inspect_media", { path: media[i] });
        if (g !== generation.current) {
          void invoke("revoke_media", { token: a.token });
          return;
        }
        tokens.current.add(a.token);
        added.push(full(a));
      } catch (e) {
        // missing, unreadable, unchecked, too_long or no_tracks, already in the app language.
        const err = studioError(e);
        failed.push({
          path: media[i],
          message: err.message || unreadable,
          retry: err.code === "missing" || err.code === "unchecked" || err.code === "invalid",
        });
      }
      if (g !== generation.current) return;
      setLoading({ done: i + 1, total: media.length });
    }
    const first = !latest.current.present.parts.length;
    const { dropped } = appendCuts(latest.current.present.parts, added);
    const kept = added.slice(0, added.length - dropped);
    for (const c of added.slice(kept.length)) {
      void invoke("revoke_media", { token: c.asset.token });
      tokens.current.delete(c.asset.token);
    }
    if (kept.length) {
      edit((d) => ({
        ...d,
        parts: appendCuts(d.parts, kept).parts,
        formats: d.parts.length ? d.formats : [kept.every((c) => c.asset.video) ? "mp4" : "mp3"],
      }));
      if (first) setSelected(kept[0].id);
    }
    setFailures(failed);
    setDropped(dropped);
    setLoading(null);
  }
  useEffect(() => {
    const g = ++generation.current;
    inspect(paths);
    const add = (e: Event) => {
      const files = (e as StudioEvent).detail;
      if (files?.length) inspect(files);
    };
    window.addEventListener(STUDIO_ADD, add);
    return () => {
      if (generation.current === g) generation.current++;
      window.removeEventListener(STUDIO_ADD, add);
      for (const token of tokens.current) void invoke("revoke_media", { token });
      tokens.current.clear();
    };
    // Runs once per opened set of files (the parent keys the editor by them).
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
  const addFiles = async () => {
    const list = await pick();
    if (!list?.length) return;
    content.current?.focus();
    inspect(list);
  };

  // A new cut or a new file puts the player at the cut's start.
  useEffect(() => {
    if (!cut) return;
    if (player.current) player.current.currentTime = cut.start;
    time.set(cut.start);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [cut?.id, asset?.token]);

  useEffect(() => {
    let alive = true;
    const timer = setTimeout(() => {
      if (!plans.length || plans.length > MAX_PLANS) {
        describe([]);
        warn("");
        return;
      }
      void invoke<PlanSummary[]>("describe_plans", { plans })
        .then((list) => {
          if (!alive) return;
          describe(list);
          warn("");
        })
        .catch((e) => {
          if (!alive) return;
          describe([]);
          warn(
            studioError(e).message ||
              w("Confira os trechos e os formatos.", "Check the clips and the formats.", "Revisa los cortes y los formatos."),
          );
        });
    }, 160);
    return () => {
      alive = false;
      clearTimeout(timer);
    };
  }, [plans]);

  // Playback: the time lives in `time`, outside this component's state, so playing re-renders
  // only the readout and the ruler, not the whole editor.
  const state = useRef({ loop, cut });
  state.current = { loop, cut };
  const onTime = useCallback(
    (el: HTMLVideoElement) => {
      const { loop, cut } = state.current;
      if (loop && cut && !el.paused && el.currentTime >= cut.end) el.currentTime = cut.start;
      time.set(el.currentTime);
    },
    [time],
  );
  const seek = useStable((t: number) => {
    if (player.current) player.current.currentTime = t;
    time.set(t);
  });
  const saveMarks = useStable((patch: Partial<Cut>) => {
    if (cut) updateCut(cut.id, patch);
  });
  const now = () => player.current?.currentTime ?? time.get();
  const mark = (side: "start" | "end") => {
    if (!cut) return;
    const patch = markAt(cut, side, now());
    if (patch) {
      updateCut(cut.id, patch);
      setHint("");
    } else
      setHint(
        side === "start"
          ? w("O início precisa ficar antes do fim.", "The start must come before the end.", "El inicio debe quedar antes del fin.")
          : w("O fim precisa ficar depois do início.", "The end must come after the start.", "El fin debe quedar después del inicio."),
      );
  };
  const togglePlay = () => {
    const el = player.current;
    if (!el) return;
    if (el.paused) void el.play().catch(() => {});
    else el.pause();
  };

  const select = useStable((id: string) => setSelected(id));
  const moveCut = useStable((i: number, j: number) => {
    const id = parts[i]?.id;
    editParts((list) => {
      const a = list.slice();
      a.splice(j, 0, ...a.splice(i, 1));
      return a;
    });
    if (id) setSelected(id);
  });
  const removeCut = useStable((id: string) => editParts((list) => list.filter((p) => p.id !== id)));
  const addCut = () => {
    if (!cut || !asset || parts.length >= MAX_CUTS) return;
    const t = now();
    const fresh: Cut = {
      ...full(asset),
      start: t < asset.duration - 0.1 ? Math.round(t * 1e6) / 1e6 : 0,
      label: uniqueLabel(parts, filename(asset.path)),
    };
    editParts((list) => insertAfter(list, list.findIndex((p) => p.id === cut.id), fresh));
    setSelected(fresh.id);
  };
  const duplicate = () => {
    if (!cut || parts.length >= MAX_CUTS) return;
    const copy: Cut = { ...cut, id: cutId(), label: uniqueLabel(parts, cut.label) };
    editParts((list) => insertAfter(list, list.findIndex((p) => p.id === cut.id), copy));
    setSelected(copy.id);
  };
  const undoNow = () => setEdits((h) => undo(h));
  const redoNow = () => setEdits((h) => redo(h));

  // Keys work anywhere in the Workshop (also after a click on the picture), never in a field,
  // and never when another layer is open on top of it.
  const onKey = (e: KeyboardEvent) => {
    const node = e.target as HTMLElement | null;
    const root = content.current;
    if (!root || e.defaultPrevented || e.isComposing || confirming) return;
    if (!(node === document.body || (node && root.contains(node)))) return;
    if (document.querySelectorAll('[role="dialog"]').length > 1) return;
    if (node?.closest("input,textarea,select,[contenteditable=true]")) return;
    const k = e.key.toLowerCase();
    if (e.ctrlKey || e.metaKey) {
      if (e.altKey) return;
      if (k === "z") (e.shiftKey ? redoNow : undoNow)();
      else if (k === "y") redoNow();
      else return;
    } else if (e.altKey || !cut || !asset) return;
    else if (k === "i" || k === "o") mark(k === "i" ? "start" : "end");
    else if ((k === "arrowleft" || k === "arrowright") && !node?.closest("[role=slider]"))
      seek(Math.max(0, Math.min(asset.duration, now() + (k === "arrowleft" ? -1 : 1) * (e.shiftKey ? 1 : 0.01))));
    else if (k === " " && !node?.closest("button,[role=button],[role=switch],a")) togglePlay();
    else return;
    e.preventDefault();
    e.stopPropagation();
  };
  const keyHandler = useRef(onKey);
  keyHandler.current = onKey;
  useEffect(() => {
    const handle = (e: KeyboardEvent) => keyHandler.current(e);
    window.addEventListener("keydown", handle);
    return () => window.removeEventListener("keydown", handle);
  }, []);

  // "Add to queue". The backend names the file that changed or no longer opens.
  const submit = async () => {
    if (submitting || block || loading) return;
    setSubmitting(true);
    setProblem(undefined);
    try {
      await invoke("queue_media", { plans, root, delivery, at: at ? Math.floor(Date.parse(at) / 1000) : null });
      close();
      useAppStore.getState().setActiveTab("queue");
    } catch (e) {
      const err = studioError(e);
      setProblem(
        err.path && err.code !== "invalid" && err.code !== "gpu_encoder_failed"
          ? { message: "", stale: [{ path: err.path, code: err.code, message: err.message }] }
          : { message: err.message, code: err.code, stale: [] },
      );
      setSubmitting(false);
    }
  };
  /** Points the cuts of a changed file to its new version, in every undo step. */
  const reload = async (path: string) => {
    try {
      const fresh = await invoke<Asset>("inspect_media", { path });
      const old = sources.find((a) => a.path === path);
      tokens.current.add(fresh.token);
      setEdits((h) => mapHistory(h, (d) => ({ ...d, parts: relink(d.parts, fresh) })));
      if (old && old.token !== fresh.token) {
        void invoke("revoke_media", { token: old.token });
        tokens.current.delete(old.token);
      }
      setProblem((p) => settled(p, path));
    } catch (e) {
      // It changed again, or it no longer opens: say what happened, with the action that fits.
      const err = studioError(e);
      setProblem(
        (p) =>
          p && {
            ...p,
            stale: p.stale.map((s) => (s.path === path ? { ...s, code: err.code, message: err.message || s.message } : s)),
          },
      );
    }
  };
  const dropSource = (path: string) => {
    editParts((list) => list.filter((p) => p.asset.path !== path));
    setProblem((p) => settled(p, path));
  };
  /** "Turn off GPU" after the GPU encoder failed: every output's video goes to the CPU (undoable). */
  const turnGpuOff = () => {
    const off = (r: Recipe) => (r.opts.prefer_gpu ? { ...r, opts: { ...r.opts, prefer_gpu: false } } : r);
    edit((d) => ({
      ...d,
      shared: off(d.shared),
      recipes: Object.fromEntries(Object.entries(d.recipes).map(([f, r]) => [f, off(r)])),
    }));
    setProblem(undefined);
  };
  /** The failure without that file; nothing left means the notice goes away. */
  const settled = (p: typeof problem, path: string) => {
    if (!p) return p;
    const stale = p.stale.filter((s) => s.path !== path);
    return stale.length || p.message ? { ...p, stale } : undefined;
  };

  // The document as the files opened. Closing asks only when the edit differs from it, so
  // turning a format on and off again (or undoing everything) closes without a question.
  const opened = useRef<Doc | undefined>(undefined);
  if (!opened.current && !edits.blank && doc.parts.length) opened.current = edits.past[0] ?? doc;
  const dirty = useMemo(() => !!opened.current && !sameEdit(opened.current, doc), [doc]);
  const requestClose = () => {
    if (submitting) return;
    if (dirty && !confirming) setConfirming(true);
    else close();
  };

  const name = (path: string) => path.split(/[\\/]/).pop() || path;
  const mod = (k: string) => keyLabel(k, PLATFORM);
  const choices = (
    items: string[],
    value: string,
    choose: (v: string) => void,
    labels = items,
    label?: string,
  ) => (
    <div className="st-line" role="group" aria-label={label}>
      {items.map((v, i) => (
        <button type="button" key={v} aria-pressed={value === v} onClick={() => choose(v)}>
          {labels[i]}
        </button>
      ))}
    </div>
  );
  const field = (
    key: "height" | "fps" | "bitrate" | "speed" | "pitch" | "fade_in" | "fade_out",
    label: string,
    min: number,
    max: number,
    step = 1,
    unit?: string,
  ) => {
    // Height, FPS and bitrate have an automatic state (empty); an empty speed or fade keeps its value.
    const nullable = key === "height" || key === "fps" || key === "bitrate";
    const value = opts[key] ?? null;
    return (
      <label>
        {label}
        <NumberField
          size="sm"
          label={label}
          value={value}
          min={min}
          max={max}
          step={step}
          // An empty automatic field shows no loose unit; the line under the fields says what empty means.
          unit={value === null ? undefined : unit}
          onChange={(value) => {
            if (value === null && !nullable) return;
            // The encoders need an even height.
            setOpts({ [key]: key === "height" && value !== null ? even(value) : value }, "opt:" + key);
          }}
        />
      </label>
    );
  };
  const toggle = (key: "mute" | "normalize" | "silence" | "keep_tracks" | "prefer_gpu", label: string, disabled = false) => (
    <Toggle
      checked={opts[key] && !disabled}
      disabled={disabled}
      onChange={(v) => setOpts({ [key]: v })}
      label={label}
    />
  );

  const focused = summary.filter((_, i) => !activeScope || plans[i]?.format === activeScope);
  const rates = focused.flatMap((v) => (v.kbps == null ? [] : [v.kbps]));
  const budget = rates.length ? Math.min(...rates) : null;
  const durations = focused.map((v) => v.seconds);
  const durationLabel = durations.length
    ? Array.from(new Set([Math.min(...durations), Math.max(...durations)].map((n) => clock(n, lang)))).join("–")
    : "";
  const rows = useMemo<OutputRow[]>(
    () =>
      summary.flatMap((s, i) => {
        const plan = plans[i];
        if (!plan) return [];
        const key = keys[i];
        return [
          {
            key,
            file: s.name,
            note: outputLine(s, lang),
            name: names[key] ?? plan.name,
            placeholder: generated[i]?.name ?? "",
            folder: destinations[key],
            custom: key in names || key in destinations,
            cpu: cpuReasonText(s.cpu_reason, lang),
          },
        ];
      }),
    [summary, plans, keys, names, destinations, generated, lang],
  );
  const rename = useStable((key: string, value: string) =>
    edit((d) => ({ ...d, names: { ...d.names, [key]: value } }), "name:" + key),
  );
  const settle = useStable((key: string) =>
    edit((d) => {
      if (safeStem(d.names[key] ?? "") || !(key in d.names)) return d;
      const next = { ...d.names };
      delete next[key];
      return { ...d, names: next };
    }, "name:" + key),
  );
  const relocate = useStable(async (key: string) => {
    const target = await open({ directory: true });
    if (typeof target === "string") edit((d) => ({ ...d, destinations: { ...d.destinations, [key]: target } }));
  });
  const resetOutput = useStable((key: string) =>
    edit((d) => {
      const n = { ...d.names },
        f = { ...d.destinations };
      delete n[key];
      delete f[key];
      return { ...d, names: n, destinations: f };
    }),
  );

  const header = (
    <header>
      <Dialog.Title className="font-display">
        <Scissors size={17} />
        {w("Oficina", "Workshop", "Taller")}
      </Dialog.Title>
      <div className="st-line">
        {loading && parts.length > 0 && (
          <small className="st-status" role="status">
            {w("Analisando", "Analyzing", "Analizando")} {Math.min(loading.done + 1, loading.total)}/{loading.total}…
          </small>
        )}
        <Tooltip content={<>{w("Desfazer", "Undo", "Deshacer")}<TooltipKey>{mod("Ctrl Z")}</TooltipKey></>}>
          <button
            type="button"
            className="st-icon"
            aria-label={w("Desfazer", "Undo", "Deshacer")}
            aria-keyshortcuts="Control+Z"
            disabled={!edits.past.length}
            onClick={undoNow}
          >
            <Undo2 size={15} />
          </button>
        </Tooltip>
        <Tooltip content={<>{w("Refazer", "Redo", "Rehacer")}<TooltipKey>{mod("Ctrl Shift Z")}</TooltipKey></>}>
          <button
            type="button"
            className="st-icon"
            aria-label={w("Refazer", "Redo", "Rehacer")}
            aria-keyshortcuts="Control+Shift+Z Control+Y"
            disabled={!edits.future.length}
            onClick={redoNow}
          >
            <Redo2 size={15} />
          </button>
        </Tooltip>
        <Button variant="secondary" size="sm" disabled={!!loading || parts.length >= MAX_CUTS} onClick={() => void addFiles()}>
          <Plus size={14} />
          {w("Adicionar arquivos", "Add files", "Añadir archivos")}
        </Button>
        <Dialog.Close asChild>
          <button type="button" className="st-icon" aria-label={w("Fechar", "Close", "Cerrar")}>
            <X size={16} />
          </button>
        </Dialog.Close>
      </div>
    </header>
  );

  const alerts = (
    <>
      {failures.length > 0 && (
        <Notice
          tone="warn"
          action={
            <>
              {failures.some((f) => f.retry) && (
                <button
                  type="button"
                  className="st-text-action"
                  disabled={!!loading}
                  onClick={() => inspect(failures.filter((f) => f.retry).map((f) => f.path))}
                >
                  {w("Tentar de novo", "Try again", "Reintentar")}
                </button>
              )}
              <button type="button" className="st-text-action" onClick={() => setFailures([])}>
                {w("Dispensar", "Dismiss", "Descartar")}
              </button>
            </>
          }
        >
          {failures.map((f) => (
            <span key={f.path} className="st-failure">
              <b>{name(f.path)}</b> · {f.message}
            </span>
          ))}
        </Notice>
      )}
      {dropped > 0 && (
        <Notice
          tone="warn"
          action={
            <button type="button" className="st-text-action" onClick={() => setDropped(0)}>
              {w("Dispensar", "Dismiss", "Descartar")}
            </button>
          }
        >
          {w(
            `A Oficina abre até ${MAX_CUTS} trechos. ${dropped} ${dropped === 1 ? "arquivo ficou" : "arquivos ficaram"} de fora.`,
            `The Workshop opens up to ${MAX_CUTS} clips. ${dropped} ${dropped === 1 ? "file was" : "files were"} left out.`,
            `El Taller abre hasta ${MAX_CUTS} cortes. ${dropped} ${dropped === 1 ? "archivo quedó" : "archivos quedaron"} fuera.`,
          )}
        </Notice>
      )}
      {problem &&
        (problem.stale.length ? (
          problem.stale.map((s) => (
            <Notice
              key={s.path}
              tone="warn"
              action={
                <>
                  {/* A changed file can be reloaded; a missing one may be back where it was. */}
                  {(s.code === "source_changed" || s.code === "missing") && (
                    <button type="button" className="st-text-action" onClick={() => void reload(s.path)}>
                      {w("Recarregar arquivo", "Reload file", "Recargar archivo")}
                    </button>
                  )}
                  <button type="button" className="st-text-action" onClick={() => dropSource(s.path)}>
                    {w("Remover os trechos dele", "Remove its clips", "Quitar sus cortes")}
                  </button>
                </>
              }
            >
              <b>{name(s.path)}</b> ·{" "}
              {s.message ||
                (s.code === "source_changed"
                  ? w(
                      "O arquivo mudou depois de aberto. Recarregue para usar a versão nova.",
                      "The file changed after it was opened. Reload it to use the new version.",
                      "El archivo cambió después de abrirse. Recárgalo para usar la versión nueva.",
                    )
                  : w(
                      "O arquivo não está mais disponível.",
                      "The file is no longer available.",
                      "El archivo ya no está disponible.",
                    ))}
            </Notice>
          ))
        ) : (
          <Notice
            tone="warn"
            action={
              <>
                {/* The GPU encoder failed on this video: convert it on the CPU, keep everything else. */}
                {problem.code === "gpu_encoder_failed" && (
                  <button type="button" className="st-text-action" onClick={turnGpuOff}>
                    {w("Desligar GPU", "Turn off GPU", "Desactivar GPU")}
                  </button>
                )}
                <button type="button" className="st-text-action" disabled={!!block} onClick={() => void submit()}>
                  {w("Tentar de novo", "Try again", "Reintentar")}
                </button>
              </>
            }
          >
            {problem.message ||
              w(
                "Não foi possível adicionar à fila.",
                "Couldn't add to the queue.",
                "No se pudo añadir a la cola.",
              )}
          </Notice>
        ))}
    </>
  );

  const editor = cut && asset && (
    <div className="st-body">
      <section className="st-edit">
        <Player asset={asset} track={track} media={player} onTime={onTime} />
        <span className="st-meta font-mono-num">
          {[
            sources.length > 1 ? name(asset.path) : "",
            asset.video,
            asset.width ? asset.width + "×" + asset.height : "",
            ...asset.audio,
            formatBytes(asset.size),
          ]
            .filter(Boolean)
            .join(" · ")}
        </span>
        <div className="st-line st-transport">
          <button
            type="button"
            className="st-icon"
            disabled={!index}
            onClick={() => setSelected(parts[index - 1].id)}
            aria-label={w("Trecho anterior", "Previous clip", "Corte anterior")}
          >
            <ChevronLeft size={15} />
          </button>
          <Readout time={time} duration={asset.duration} lang={lang} />
          <button
            type="button"
            className="st-icon"
            disabled={index >= parts.length - 1}
            onClick={() => setSelected(parts[index + 1].id)}
            aria-label={w("Próximo trecho", "Next clip", "Siguiente corte")}
          >
            <ChevronRight size={15} />
          </button>
          <span className="st-gap" />
          <button
            type="button"
            aria-pressed={loop}
            onClick={() => {
              if (!loop) seek(cut.start);
              setLoop(!loop);
            }}
          >
            {w("Repetir", "Loop", "Repetir")}
          </button>
          <Tooltip content={w("Ampliação", "Zoom", "Ampliación")}>
            <button
              type="button"
              aria-label={w("Ampliar a linha do tempo", "Zoom the timeline", "Ampliar la línea de tiempo") + " · " + zoom + "×"}
              onClick={() => setZoom(zoom >= 32 ? 1 : zoom * 2)}
            >
              <span className="font-mono-num st-zoom">
                <StableLabel options={["32×"]} value={zoom + "×"} />
              </span>
            </button>
          </Tooltip>
        </div>
        <Scrubber time={time} cut={cut} track={track} zoom={zoom} player={player} seek={seek} save={saveMarks} />
        <div className="st-marks">
          {(["start", "end"] as const).map((k, i) => {
            const label = i ? w("Fim", "End", "Fin") : w("Início", "Start", "Inicio");
            const action = i
              ? w("Marcar o fim na posição atual", "Set the end at the current position", "Marcar el fin en la posición actual")
              : w("Marcar o início na posição atual", "Set the start at the current position", "Marcar el inicio en la posición actual");
            return (
              <div className="st-mark" key={k}>
                <span className="st-label">{label}</span>
                <div className="st-mark-row">
                  <TimeField
                    key={cut.id + k}
                    size="sm"
                    label={label}
                    value={cut[k]}
                    min={i ? cut.start + 0.01 : 0}
                    max={i ? asset.duration : Math.max(0, cut.end - 0.01)}
                    onChange={(v) => {
                      // Arrow presses on one field join into one undo step.
                      if (v !== null && timeEdited(cut[k], v)) updateCut(cut.id, { [k]: v }, "time:" + cut.id + ":" + k);
                    }}
                  />
                  <Tooltip content={<>{action}<TooltipKey>{i ? "O" : "I"}</TooltipKey></>}>
                    <button
                      type="button"
                      className="st-icon st-icon-field"
                      aria-label={action}
                      aria-keyshortcuts={i ? "O" : "I"}
                      onClick={() => mark(k)}
                    >
                      {i ? <ArrowRightToLine size={14} /> : <ArrowLeftToLine size={14} />}
                    </button>
                  </Tooltip>
                </div>
              </div>
            );
          })}
        </div>
        <label>
          {w("Nome do trecho", "Clip name", "Nombre del corte")}
          <input
            spellCheck={false}
            autoCorrect="off"
            maxLength={128}
            aria-invalid={!joined && !safeStem(cut.label) ? true : undefined}
            value={cut.label}
            onChange={(e) => updateCut(cut.id, { label: e.target.value }, "label:" + cut.id)}
          />
        </label>
        <small className="st-keys" role="status">
          {hint ||
            w(
              `Espaço toca e pausa · I e O marcam · ← → 0,01 s · ${mod("Shift")} 1 s`,
              `Space plays and pauses · I and O set marks · ← → 0.01 s · ${mod("Shift")} 1 s`,
              `Espacio reproduce y pausa · I y O marcan · ← → 0,01 s · ${mod("Shift")} 1 s`,
            )}
        </small>
        <div className="st-line">
          <button type="button" disabled={parts.length >= MAX_CUTS} onClick={addCut}>
            <Plus size={14} />
            {w("Novo trecho", "New clip", "Nuevo corte")}
          </button>
          <button type="button" disabled={parts.length >= MAX_CUTS} onClick={duplicate}>
            <Copy size={14} />
            {w("Duplicar", "Duplicate", "Duplicar")}
          </button>
          {parts.length >= MAX_CUTS && (
            <small>{w(`Até ${MAX_CUTS} trechos.`, `Up to ${MAX_CUTS} clips.`, `Hasta ${MAX_CUTS} cortes.`)}</small>
          )}
        </div>
        <CutList parts={parts} index={index} joined={joined} select={select} move={moveCut} remove={removeCut} />
        <CutDraftControls
          parts={parts}
          restore={(list) => {
            edit((d) => ({ ...d, parts: list, perCut: false }));
            setSelected(list[0].id);
          }}
        />
      </section>

      <section className="st-out">
        <div className="st-group">
          <b>{w("Formatos de saída", "Output formats", "Formatos de salida")}</b>
          <div className="st-line" role="group" aria-label={w("Formatos de saída", "Output formats", "Formatos de salida")}>
            {available.map((f) => (
              <button
                type="button"
                key={f}
                aria-pressed={formats.includes(f)}
                onClick={() =>
                  edit((d) => ({
                    ...d,
                    formats: d.formats.includes(f) ? d.formats.filter((v) => v !== f) : [...d.formats, f],
                  }))
                }
              >
                {f.toUpperCase()}
              </button>
            ))}
          </div>
          {!usable.length && (
            <small>{w("Escolha ao menos um formato.", "Choose at least one format.", "Elige al menos un formato.")}</small>
          )}
          {unusable.length > 0 && (
            <Notice
              action={
                <button
                  type="button"
                  className="st-text-action"
                  onClick={() => edit((d) => ({ ...d, formats: d.formats.filter((f) => available.includes(f)) }))}
                >
                  {w("Tirar da lista", "Remove from the list", "Quitar de la lista")}
                </button>
              }
            >
              {unusable.map((f) => f.toUpperCase()).join(", ")} ·{" "}
              {unusable.some((f) => [...VIDEO, "gif", "png"].includes(f)) && !allVideo
                ? w(
                    "fica de fora porque há trechos sem vídeo.",
                    "left out because some clips have no video.",
                    "queda fuera porque hay cortes sin video.",
                  )
                : w(
                    "fica de fora porque há trechos sem áudio.",
                    "left out because some clips have no audio.",
                    "queda fuera porque hay cortes sin audio.",
                  )}
            </Notice>
          )}
        </div>
        {usable.length > 1 && (
          <Disclosure
            summary={
              <>
                {w("Ajustes por formato", "Per-format settings", "Ajustes por formato")} ·{" "}
                {activeScope.toUpperCase() || w("Geral", "Shared", "General")}
              </>
            }
          >
            {choices(
              ["", ...usable],
              activeScope,
              setScope,
              [w("Geral", "Shared", "General"), ...usable.map((f) => f.toUpperCase() + (recipes[f] ? " •" : ""))],
              w("Ajustes de", "Settings for", "Ajustes de"),
            )}
            <small>
              {activeScope
                ? w(
                    "O que você mudar abaixo vale só para este formato.",
                    "What you change below applies to this format only.",
                    "Lo que cambies abajo vale solo para este formato.",
                  )
                : w(
                    "Escolha um formato para dar a ele ajustes próprios. • marca os que já têm.",
                    "Pick a format to give it its own settings. • marks the ones that have them.",
                    "Elige un formato para darle ajustes propios. • marca los que ya los tienen.",
                  )}
            </small>
            {activeScope && (
              <>
                <label>
                  {w("Nome das saídas deste formato", "Output name for this format", "Nombre de las salidas de este formato")}
                  <input
                    spellCheck={false}
                    autoCorrect="off"
                    maxLength={128}
                    placeholder="{n} · {format}"
                    value={opts.outputName}
                    onChange={(e) => setOpts({ outputName: e.target.value }, "outputName")}
                  />
                </label>
                <small>
                  {w(
                    "{n} vira o número da saída e {format}, o formato. Vazio usa o nome do trecho.",
                    "{n} becomes the output number and {format} the format. Empty uses the clip name.",
                    "{n} se vuelve el número de la salida y {format}, el formato. Vacío usa el nombre del corte.",
                  )}
                </small>
                {recipes[activeScope] && (
                  <button
                    type="button"
                    onClick={() =>
                      edit((d) => {
                        const next = { ...d.recipes };
                        delete next[activeScope];
                        return { ...d, recipes: next };
                      })
                    }
                  >
                    {w("Usar ajustes gerais", "Use shared settings", "Usar ajustes generales")}
                  </button>
                )}
              </>
            )}
          </Disclosure>
        )}
        {activeScope && (
          <Notice
            action={
              <button type="button" className="st-text-action" onClick={() => setScope("")}>
                {w("Voltar ao geral", "Back to shared", "Volver al general")}
              </button>
            }
          >
            {w("Editando só o", "Editing only", "Editando solo")} {activeScope.toUpperCase()}
          </Notice>
        )}
        {parts.length > 1 && (
          <div className="st-group">
            <b>{w("Trechos na saída", "Clips in the output", "Cortes en la salida")}</b>
            {choices(
              ["split", "join"],
              joined ? "join" : "split",
              (v) => edit((d) => ({ ...d, join: v === "join" })),
              [w("Um arquivo por trecho", "One file per clip", "Un archivo por corte"), w("Juntar em um arquivo", "Join into one file", "Unir en un archivo")],
            )}
          </div>
        )}
        {joined && (
          <label>
            {w("Nome da união", "Joined file name", "Nombre de la unión")}
            <input
              spellCheck={false}
              autoCorrect="off"
              maxLength={128}
              placeholder={joinName(parts)}
              value={String(shared.opts.outputName ?? "")}
              onChange={(e) =>
                edit(
                  (d) => ({ ...d, shared: { ...d.shared, opts: { ...d.shared.opts, outputName: e.target.value } } }),
                  "joinName",
                )
              }
            />
          </label>
        )}
        {joined && hasOverlaps(parts) && (
          <Notice
            action={
              <button type="button" className="st-text-action" onClick={() => editParts(mergeOverlaps)}>
                {w("Mesclar sobreposições", "Merge overlaps", "Combinar superposiciones")}
              </button>
            }
          >
            {w("Os trechos sobrepostos serão repetidos.", "Overlapping clips will repeat.", "Los cortes superpuestos se repetirán.")}
          </Notice>
        )}
        {(!joined || parts.length === 1) && parts.some((x) => x.start !== 0 || x.end !== x.asset.duration) && (
          <div className="st-group">
            <b>{w("Corte", "Cutting", "Corte")}</b>
            {choices(["exact", "quick"], opts.quick ? "quick" : "exact", (v) => setOpts({ quick: v === "quick" }), [
              w("Preciso", "Accurate", "Preciso"),
              w("Rápido · quadro-chave", "Fast · keyframe", "Rápido · fotograma clave"),
            ])}
            {opts.quick && (
              <small>
                {w(
                  "Sem recodificar, o corte pode cair no quadro-chave mais próximo.",
                  "Without re-encoding, the cut may land on the nearest keyframe.",
                  "Sin recodificar, el corte puede caer en el fotograma clave más cercano.",
                )}
              </small>
            )}
          </div>
        )}
        {selectedFormats.includes("gif") && (
          <Disclosure summary={<>GIF · {opts.palette} {w("cores", "colors", "colores")}</>}>
            {choices(["32", "64", "128", "256"], String(opts.palette), (v) => setOpts({ palette: +v }), undefined, w("Cores do GIF", "GIF colors", "Colores del GIF"))}
            <GifPreview cut={cut} speed={opts.speed} fps={opts.fps ?? 12} palette={opts.palette} />
          </Disclosure>
        )}
        {gifTooLong && (
          <Notice
            tone="warn"
            action={
              <>
                {!joined && (
                  <button type="button" className="st-text-action" onClick={() => editParts((list) => gifTrim(list, gifSpeed))}>
                    {w(`Encurtar para ${GIF_SECONDS} s`, `Shorten to ${GIF_SECONDS} s`, `Acortar a ${GIF_SECONDS} s`)}
                  </button>
                )}
                <button
                  type="button"
                  className="st-text-action"
                  onClick={() => edit((d) => ({ ...d, formats: d.formats.filter((f) => f !== "gif") }))}
                >
                  {w("Tirar o GIF", "Remove the GIF", "Quitar el GIF")}
                </button>
              </>
            }
          >
            {w(
              `O GIF aceita até ${GIF_SECONDS} s. Encurte o trecho ou aumente a velocidade.`,
              `A GIF can be up to ${GIF_SECONDS} s. Shorten the clip or raise the speed.`,
              `El GIF admite hasta ${GIF_SECONDS} s. Acorta el corte o sube la velocidad.`,
            )}
          </Notice>
        )}
        {usable.includes("srt") && (
          <small>
            {w(
              "SRT · transcrição local. Ao confirmar, o computador baixa o Whisper Base (148 MB) se necessário.",
              "SRT · local transcription. Confirming downloads Whisper Base (148 MB) if needed.",
              "SRT · transcripción local. Al confirmar se descargará Whisper Base (148 MB) si hace falta.",
            )}
          </small>
        )}
        {video && (
          <div className="st-group">
            <b>{w("Tamanho máximo", "Maximum size", "Tamaño máximo")}</b>
            <div className="st-line" role="group" aria-label={w("Tamanho máximo", "Maximum size", "Tamaño máximo")}>
              {[10, 16, 25, 50].map((n) => (
                <button
                  type="button"
                  key={n}
                  aria-pressed={amount === String(n) && unit === "MB"}
                  onClick={() =>
                    patchRecipe((r) => ({ ...r, amount: r.amount === String(n) && r.unit === "MB" ? "" : String(n), unit: "MB" }))
                  }
                >
                  {n} MB
                </button>
              ))}
            </div>
            <div className="st-line st-size">
              <input
                inputMode="decimal"
                spellCheck={false}
                autoCorrect="off"
                aria-label={w("Tamanho personalizado", "Custom size", "Tamaño personalizado")}
                aria-invalid={amount && !limit ? true : undefined}
                value={amount}
                onChange={(e) => patchRecipe((r) => ({ ...r, amount: e.target.value }), "amount")}
                placeholder={w("Sem limite", "No limit", "Sin límite")}
              />
              {choices(["MB", "GB"], unit, (u) => patchRecipe((r) => ({ ...r, unit: u })), undefined, w("Unidade", "Unit", "Unidad"))}
            </div>
            {amount && !limit && (
              <Notice tone="warn">
                {w(
                  "Use um número maior que zero, com até três casas decimais.",
                  "Use a number above zero, with up to three decimals.",
                  "Usa un número mayor que cero, con hasta tres decimales.",
                )}
              </Notice>
            )}
            {/* Where each output is encoded (and why on the CPU) is said once, per output, in "Review outputs". */}
            {budget !== null && (
              <div className="st-line">
                <small>
                  {w("Vídeo estimado", "Estimated video", "Video estimado")} · {formatCount(Math.max(0, budget))} kbps
                </small>
                {budget < 1200 && (
                  <button
                    type="button"
                    className="st-text-action"
                    onClick={() =>
                      setOpts({
                        height: even(Math.min(asset.height || 480, budget < 500 ? 360 : 480)),
                        fps: Math.min(24, opts.fps ?? 24),
                        bitrate: 96,
                      })
                    }
                  >
                    {w("Reduzir resolução e áudio", "Reduce resolution and audio", "Reducir resolución y audio")}
                  </button>
                )}
              </div>
            )}
          </div>
        )}
        <Section summary={w("Som e imagem", "Sound and picture", "Sonido e imagen")}>
          {video && selectedFormats.some((f) => ["mp4", "mkv"].includes(f)) && (
            <div className="st-group">
              <span className="st-label">{w("Codec de vídeo", "Video codec", "Códec de video")}</span>
              {choices(codecs.map((c) => c[0]), opts.codec, (v) => setOpts({ codec: v }), codecs.map((c) => c[1]), w("Codec de vídeo", "Video codec", "Códec de video"))}
            </div>
          )}
          {video &&
            selectedFormats.includes("mkv") &&
            toggle(
              "keep_tracks",
              w("MKV integral · manter faixas e capítulos", "Full MKV · keep tracks and chapters", "MKV completo · conservar pistas y capítulos"),
            )}
          {selectedFormats.some((f) => ["mp4", "mkv"].includes(f)) && gpu && (
            <>
              {/* Same name as in the backend's job error ("turn off “Use GPU”"). */}
              {toggle("prefer_gpu", w("Usar GPU", "Use GPU", "Usar GPU"), !!limit)}
              <small>
                {limit
                  ? // A disabled control says why; the CPU itself is explained per output.
                    w(
                      "Desligada enquanto houver tamanho máximo.",
                      "Off while a maximum size is set.",
                      "Desactivada mientras haya tamaño máximo.",
                    )
                  : opts.prefer_gpu
                    ? ""
                    : w(
                        "O vídeo é convertido na CPU.",
                        "The video is converted on the CPU.",
                        "El video se convierte en la CPU.",
                      )}
              </small>
            </>
          )}
          {video && toggle("mute", w("Remover som do vídeo", "Mute video", "Quitar sonido del video"))}
          {asset.audio.length > 1 && (
            <div className="st-group">
              <span className="st-label">{w("Faixa de áudio", "Audio track", "Pista de audio")}</span>
              {choices(
                asset.audio.map((_, i) => String(i)),
                String(track),
                (v) => setOpts({ audio_index: +v }),
                asset.audio.map((a, i) => i + 1 + " · " + a),
                w("Faixa de áudio", "Audio track", "Pista de audio"),
              )}
            </div>
          )}
          <div className="st-pair">
            {field("height", w("Altura", "Height", "Altura"), 16, 4320, 2, "p")}
            {field("fps", "FPS", 1, 120)}
            {field("speed", w("Velocidade da saída", "Output speed", "Velocidad de salida"), 0.5, 2, 0.05, "×")}
            {field("pitch", w("Semitons", "Semitones", "Semitonos"), -12, 12)}
            {field("fade_in", w("Entrada gradual", "Fade in", "Entrada gradual"), 0, Math.max(0, fadeMax), 0.1, "s")}
            {field("fade_out", w("Saída gradual", "Fade out", "Salida gradual"), 0, Math.max(0, fadeMax), 0.1, "s")}
            {field("bitrate", w("Taxa de bits do áudio", "Audio bitrate", "Tasa de bits del audio"), 32, 320, 1, "kbps")}
          </div>
          <small>
            {w(
              "Em branco, altura e FPS ficam como na origem, e a taxa de bits usa 160 kbps.",
              "Left empty, height and FPS stay as in the source, and the bitrate is 160 kbps.",
              "En blanco, la altura y los FPS quedan como en el origen, y la tasa de bits es de 160 kbps.",
            )}
          </small>
          {fadeOver && (
            <Notice
              tone="warn"
              action={
                <button
                  type="button"
                  className="st-text-action"
                  onClick={() =>
                    edit((d) => {
                      const fit = (r: Recipe, f?: string) => {
                        const outs = generated.filter((p) => (f ? p.format === f : !d.recipes[p.format])).map(planSeconds);
                        const most = outs.length ? Math.floor(Math.min(...outs) * 10) / 10 : Infinity;
                        return { ...r, opts: { ...r.opts, fade_in: Math.min(r.opts.fade_in, most), fade_out: Math.min(r.opts.fade_out, most) } };
                      };
                      return {
                        ...d,
                        shared: fit(d.shared),
                        recipes: Object.fromEntries(Object.entries(d.recipes).map(([f, r]) => [f, fit(r, f)])),
                      };
                    })
                  }
                >
                  {w("Ajustar à duração", "Fit to the length", "Ajustar a la duración")}
                </button>
              }
            >
              {w(
                "A entrada ou a saída gradual passa da duração de uma saída.",
                "A fade runs past the length of an output.",
                "La entrada o la salida gradual supera la duración de una salida.",
              )}
            </Notice>
          )}
          <div className="st-group">
            <span className="st-label">{w("Canais", "Channels", "Canales")}</span>
            {choices(["0", "1", "2"], String(opts.channel), (v) => setOpts({ channel: +v }), [
              "Auto",
              "Mono",
              w("Estéreo", "Stereo", "Estéreo"),
            ], w("Canais", "Channels", "Canales"))}
          </div>
          {toggle("normalize", w("Normalizar volume", "Normalize loudness", "Normalizar volumen"))}
          {opts.normalize &&
            choices(["-14", "-16", "-23"], String(opts.loudness), (v) => setOpts({ loudness: +v }), [
              "−14 LUFS",
              "−16 LUFS",
              "−23 LUFS",
            ], "Loudness")}
          {selectedFormats.some((f) => audioFormats.includes(f)) &&
            toggle("silence", w("Cortar silêncio", "Trim silence", "Quitar silencio"))}
        </Section>
        <Section summary={w("Metadados", "Metadata", "Metadatos")}>
          {!joined &&
            parts.length > 1 &&
            choices(
              ["all", "current"],
              perCut ? "current" : "all",
              (v) => edit((d) => ({ ...d, perCut: v === "current" })),
              [
                w("Todos os trechos", "All clips", "Todos los cortes") + " · " + parts.length,
                w("Só o trecho", "Only clip", "Solo el corte") + " " + (index + 1),
              ],
              w("Metadados de", "Metadata for", "Metadatos de"),
            )}
          {!joined && parts.some((p) => p.tags) && (
            <small>
              {w(
                "Trechos marcados com * têm metadados próprios, que valem sobre os gerais, campo a campo.",
                "Clips marked * have their own metadata, which wins over the shared one, field by field.",
                "Los cortes con * tienen metadatos propios, que valen sobre los generales, campo por campo.",
              )}
            </small>
          )}
          {joined && parts.some((p) => p.tags) && (
            <small>
              {w(
                "A união usa os metadados gerais.",
                "The joined file uses the shared metadata.",
                "La unión usa los metadatos generales.",
              )}
            </small>
          )}
          <Metadata
            originals={(individual ? [cut] : parts).map(
              (p) => (p.asset.streams as { format?: { tags?: Record<string, string> } })?.format?.tags || {},
            )}
            tags={individual ? { ...opts, ...cut.tags } : opts}
            reset={individual ? () => updateCut(cut.id, { tags: undefined }) : undefined}
            change={(patch, group) => {
              if (individual) updateCut(cut.id, { tags: { ...cut.tags, ...patch } }, group && group + ":" + cut.id);
              else setOpts(patch, group);
            }}
          />
          {selectedFormats.some((f) => ["mp4", "mkv"].includes(f)) && (
            <div className="st-group">
              <span className="st-label">{w("Legendas embutidas", "Embedded subtitles", "Subtítulos incrustados")}</span>
              <small>{w("Um SRT por origem · UTF-8 · até 10 MB no total", "One SRT per source · UTF-8 · up to 10 MB in total", "Un SRT por origen · UTF-8 · hasta 10 MB en total")}</small>
              {sources.map((source) => {
                const srt = opts.subtitles[source.path];
                return (
                  <div className="st-sub" key={source.path}>
                    <Tooltip content={source.path}>
                      <span className="st-sub-name" tabIndex={0}>{name(source.path)}</span>
                    </Tooltip>
                    {srt ? (
                      <>
                        <span className="st-sub-file font-mono-num">{name(srt)}</span>
                        <button
                          type="button"
                          className="st-icon"
                          aria-label={w("Remover legenda", "Remove subtitles", "Quitar subtítulos") + " · " + name(source.path)}
                          onClick={() => {
                            const subtitles = { ...opts.subtitles };
                            delete subtitles[source.path];
                            setOpts({ subtitles });
                          }}
                        >
                          <X size={13} />
                        </button>
                      </>
                    ) : (
                      <button
                        type="button"
                        onClick={async () => {
                          const path = await open({ filters: [{ name: "SRT", extensions: ["srt"] }] });
                          if (typeof path === "string") setOpts({ subtitles: { ...opts.subtitles, [source.path]: path } });
                        }}
                      >
                        {w("Escolher SRT", "Choose SRT", "Elegir SRT")}
                      </button>
                    )}
                  </div>
                );
              })}
            </div>
          )}
        </Section>
        {rows.length > 0 && (
          <Section summary={<>{w("Conferir saídas", "Review outputs", "Revisar salidas")} · {plans.length}</>}>
            <small>
              {w("Origem", "Source", "Origen")} · {formatBytes(sources.reduce((n, a) => n + a.size, 0))}
            </small>
            <Outputs
              rows={rows}
              root={root}
              temporary={!!delivery?.temporary}
              rename={rename}
              settle={settle}
              relocate={relocate}
              reset={resetOutput}
            />
            {joined && video && (
              <small>
                {w(
                  "A primeira imagem define a proporção. Outras podem receber barras.",
                  "The first picture sets the aspect ratio. Others may be padded.",
                  "La primera imagen define la proporción. Las demás pueden tener bordes.",
                )}
              </small>
            )}
            {usable.includes("gif") && (
              <small>
                GIF · {opts.height || 480}p · {opts.fps || 12} fps · {w("sem áudio", "no audio", "sin audio")}
              </small>
            )}
          </Section>
        )}
        {plans.length > MAX_PLANS && (
          <Notice
            tone="warn"
            action={
              !joined && parts.length > 1 ? (
                <button type="button" className="st-text-action" onClick={() => edit((d) => ({ ...d, join: true }))}>
                  {w("Juntar os trechos", "Join the clips", "Unir los cortes")}
                </button>
              ) : undefined
            }
          >
            {w(
              `São ${plans.length} saídas; o limite é ${MAX_PLANS} por vez. Junte os trechos ou escolha menos formatos.`,
              `That's ${plans.length} outputs; the limit is ${MAX_PLANS} at a time. Join the clips or pick fewer formats.`,
              `Son ${plans.length} salidas; el límite es ${MAX_PLANS} a la vez. Une los cortes o elige menos formatos.`,
            )}
          </Notice>
        )}
        {shownWarning && (
          <Notice
            tone="warn"
            action={
              opts.keep_tracks ? (
                <button type="button" className="st-text-action" onClick={() => setOpts({ keep_tracks: false })}>
                  {w("Desligar MKV integral", "Turn off full MKV", "Desactivar MKV completo")}
                </button>
              ) : limit ? (
                <button type="button" className="st-text-action" onClick={() => patchRecipe((r) => ({ ...r, amount: "" }))}>
                  {w("Tirar o tamanho máximo", "Remove the maximum size", "Quitar el tamaño máximo")}
                </button>
              ) : edits.past.length ? (
                <button type="button" className="st-text-action" onClick={undoNow}>
                  {w("Desfazer a última mudança", "Undo the last change", "Deshacer el último cambio")}
                </button>
              ) : undefined
            }
          >
            {shownWarning}
          </Notice>
        )}
        {!opts.keep_tracks &&
          usable.some((f) => f !== "gif" && f !== "png") &&
          (metadata.some((m) => m?.chapters?.length) ||
            tracks.some((t) => t.codec_type === "subtitle") ||
            sources.some((a) => a.audio.length > 1)) && (
            <small>
              {w(
                "Revise a faixa de áudio. Legendas e capítulos originais podem ficar de fora.",
                "Check the audio track. Original subtitles and chapters may be omitted.",
                "Revisa la pista de audio. Se pueden omitir subtítulos y capítulos originales.",
              )}
            </small>
          )}
        {video &&
          tracks.some(
            (t) => ["smpte2084", "arib-std-b67"].includes(t.color_transfer || "") || /^(yuva|rgba|gbrap)/.test(t.pix_fmt || ""),
          ) && (
            <small>
              {w(
                "A recodificação pode perder HDR ou transparência.",
                "Re-encoding may lose HDR or transparency.",
                "La recodificación puede perder HDR o transparencia.",
              )}
            </small>
          )}
        {opts.height && opts.height > asset.height && asset.video ? (
          <small>{w("Ampliar não recupera detalhes.", "Upscaling can't recover detail.", "Ampliar no recupera detalles.")}</small>
        ) : null}
        {usable.some((f) => ["flac", "alac", "wav", "aiff"].includes(f)) &&
          asset.audio.some((s) => /^(aac|mp3|opus|vorbis)/.test(s)) && (
            <small>
              {w(
                "A origem tem perdas. Um formato sem perdas não recupera o áudio original.",
                "The source is lossy. A lossless format can't restore lost audio.",
                "La fuente tiene pérdidas. Un formato sin pérdidas no recupera el audio original.",
              )}
            </small>
          )}
        <div className="st-group">
          <b>{w("Destino", "Destination", "Destino")}</b>
          <Destination value={delivery} set={deliver} />
          {!delivery?.temporary && (
            <div className="st-line">
              <Tooltip content={root}>
                <button
                  type="button"
                  className="st-folder"
                  aria-label={w("Alterar destino", "Change destination", "Cambiar destino") + " · " + root}
                  onClick={async () => {
                    const path = await open({ directory: true });
                    if (typeof path === "string") edit((d) => ({ ...d, folder: path }));
                  }}
                >
                  <FolderOpen size={14} />
                  <span>{root || w("Escolher pasta", "Choose folder", "Elegir carpeta")}</span>
                </button>
              </Tooltip>
              {folder && (
                <button type="button" className="st-text-action" onClick={() => edit((d) => ({ ...d, folder: "" }))}>
                  {w("Restaurar padrão", "Restore default", "Restaurar predeterminado")}
                </button>
              )}
            </div>
          )}
        </div>
        <Section
          summary={
            <>
              {w("Agendar", "Schedule", "Programar")}
              {at && !past ? " · " + formatDateTime(Date.parse(at), lang) : ""}
            </>
          }
        >
          <DateField w={w} value={at} set={(v) => edit((d) => ({ ...d, at: v }), "at")} />
          {past && <Notice tone="warn">{w("Escolha um horário futuro.", "Choose a future time.", "Elige una hora futura.")}</Notice>}
          {at && (
            <button type="button" className="st-text-action" onClick={() => edit((d) => ({ ...d, at: "" }))}>
              {w("Remover horário", "Clear time", "Quitar horario")}
            </button>
          )}
        </Section>
      </section>
    </div>
  );

  return (
    <Dialog.Root
      open
      onOpenChange={(v) => {
        if (!v) requestClose();
      }}
    >
      <Dialog.Portal>
        <Dialog.Overlay className="st-dim" />
        <Dialog.Content
          ref={content}
          aria-describedby={undefined}
          className="op-panel st-modal"
          data-studio=""
          data-view={editor ? "edit" : "start"}
          // On the first button, the space bar would open the file picker instead of playing.
          onOpenAutoFocus={(e) => {
            e.preventDefault();
            content.current?.focus();
          }}
          onEscapeKeyDown={(e) => {
            if (confirming) {
              e.preventDefault();
              setConfirming(false);
            }
          }}
        >
          {header}
          {editor || (
            <div className="st-start" role="status">
              {loading ? (
                <>
                  <span className="st-start-title">
                    {w("Analisando", "Analyzing", "Analizando")}{" "}
                    {loading.total > 1 ? Math.min(loading.done + 1, loading.total) + "/" + loading.total : ""}…
                  </span>
                  <span className="op-skeleton st-start-bar" aria-hidden="true" />
                </>
              ) : (
                <>
                  <FolderOpen size={20} aria-hidden="true" />
                  <span className="st-start-title">{w("Nenhum arquivo aberto", "No files open", "Ningún archivo abierto")}</span>
                  <small>
                    {w(
                      "Abra arquivos de áudio ou vídeo, ou arraste para cá.",
                      "Open audio or video files, or drag them here.",
                      "Abre archivos de audio o video, o arrástralos aquí.",
                    )}
                  </small>
                  <Button variant="primary" size="sm" onClick={() => void addFiles()}>
                    <FolderOpen size={14} />
                    {w("Abrir arquivos", "Open files", "Abrir archivos")}
                  </Button>
                </>
              )}
            </div>
          )}
          {(failures.length > 0 || dropped > 0 || problem) && <div className="st-alerts">{alerts}</div>}
          {(parts.length > 0 || confirming) && (
          <footer>
            {confirming ? (
              <>
                <span className="st-confirm" role="alert">
                  {w(
                    "Fechar e descartar as edições?",
                    "Close and discard your edits?",
                    "¿Cerrar y descartar las ediciones?",
                  )}
                </span>
                <div className="st-line">
                  <Button variant="secondary" size="sm" autoFocus onClick={() => setConfirming(false)}>
                    {w("Continuar editando", "Keep editing", "Seguir editando")}
                  </Button>
                  <Button variant="warn" size="sm" onClick={close}>
                    {w("Descartar", "Discard", "Descartar")}
                  </Button>
                </div>
              </>
            ) : (
              <>
                <span className="st-sum">
                  {parts.length}{" "}
                  {parts.length === 1 ? w("trecho", "clip", "corte") : w("trechos", "clips", "cortes")} ·{" "}
                  {plans.length
                    ? plans.length + " " + (plans.length === 1 ? w("saída", "output", "salida") : w("saídas", "outputs", "salidas"))
                    : w("nenhuma saída", "no outputs", "ninguna salida")}
                  {durationLabel && <span className="font-mono-num"> · {durationLabel}</span>}
                </span>
                {reason && parts.length > 0 ? (
                  <small className="st-reason">
                    <AlertCircle size={14} aria-hidden="true" />
                    {reason}
                  </small>
                ) : at && !past ? (
                  <small className="st-reason" data-tone="info">
                    {w("Na fila às", "Queued for", "En cola para")} {formatDateTime(Date.parse(at), lang)}
                  </small>
                ) : null}
                <Button
                  variant="primary"
                  size="sm"
                  disabled={!!reason || submitting || !parts.length}
                  onClick={() => void submit()}
                >
                  <StableLabel
                    options={[w("Adicionar à fila", "Add to queue", "Añadir a la cola"), w("Adicionando…", "Adding…", "Añadiendo…")]}
                    value={submitting ? w("Adicionando…", "Adding…", "Añadiendo…") : w("Adicionar à fila", "Add to queue", "Añadir a la cola")}
                  />
                </Button>
              </>
            )}
          </footer>
          )}
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}

/** The player of the cut on screen. Memoized: the editor's edits never reach the video element. */
const Player = React.memo(function Player({
  asset,
  track,
  media,
  onTime,
}: {
  asset: Asset;
  track: number;
  media: React.RefObject<HTMLVideoElement | null>;
  onTime: (el: HTMLVideoElement) => void;
}) {
  return (
    <Playback
      key={asset.token + ":" + track}
      asset={asset}
      mediaRef={media}
      editing
      audioIndex={track}
      preload="metadata"
      className={asset.video ? "" : "st-audio"}
      onTimeUpdate={(e) => onTime(e.currentTarget)}
      onSeeked={(e) => onTime(e.currentTarget)}
    />
  );
});

function Readout({ time, duration, lang }: { time: Clock; duration: number; lang: Lang }) {
  const now = useSyncExternalStore(time.subscribe, time.get);
  return (
    <span className="st-readout font-mono-num">
      {clock(now, lang)} / {clock(duration, lang)}
    </span>
  );
}

const Scrubber = React.memo(function Scrubber({
  time,
  cut,
  track,
  zoom,
  player,
  seek,
  save,
}: {
  time: Clock;
  cut: Cut;
  track: number;
  zoom: number;
  player: React.RefObject<HTMLVideoElement | null>;
  seek: (t: number) => void;
  save: (p: Partial<Cut>) => void;
}) {
  const now = useSyncExternalStore(time.subscribe, time.get);
  return (
    <Timeline key={cut.asset.token} player={player} cut={cut} position={now} audioIndex={track} zoom={zoom} seek={seek} save={save} />
  );
});

/** A collapsible section whose content mounts on first open (a closed one costs nothing). */
function Section({ summary, children }: { summary: React.ReactNode; children: React.ReactNode }) {
  const [open, setOpen] = useState(false);
  const [seen, see] = useState(false);
  return (
    <Disclosure
      summary={summary}
      open={open}
      onOpenChange={(v) => {
        setOpen(v);
        if (v) see(true);
      }}
    >
      {seen && children}
    </Disclosure>
  );
}

/** A notice next to the decision it is about: text, and an action when there is one. */
function Notice({
  tone = "info",
  action,
  children,
}: {
  tone?: "warn" | "info";
  action?: React.ReactNode;
  children: React.ReactNode;
}) {
  return (
    <div className="st-notice" data-tone={tone} role={tone === "warn" ? "alert" : "status"}>
      {tone === "warn" && <AlertCircle size={14} aria-hidden="true" />}
      <span className="st-notice-text">{children}</span>
      {action && <span className="st-notice-actions">{action}</span>}
    </div>
  );
}

function GifPreview({ cut, speed, fps, palette }: { cut: Cut; speed: number; fps: number; palette: number }) {
  const w = useWords();
  const game = useLimiterStore((s) => s.gameMode.active);
  const [state, show] = useState("");
  const [reason, explain] = useState("");
  const [code, setCode] = useState<StudioCode>();
  const [attempt, request] = useState(0);
  const {
    asset: { token },
    start,
    end,
  } = cut;
  useEffect(() => {
    request(0);
    show("");
  }, [token, start, end, speed, fps, palette]);
  useEffect(() => {
    if (!attempt) return;
    let live = true,
      url = "";
    show("busy");
    void invoke<ArrayBuffer>("gif_preview", { token, start, end, speed, fps, palette })
      .then((data) => {
        if (!live) return;
        url = URL.createObjectURL(new Blob([data], { type: "image/gif" }));
        show(url);
      })
      .catch((e) => {
        if (!live) return;
        // busy: the button offers "Try again"; game_mode, changed and invalid explain themselves.
        const err = studioError(e);
        explain(err.message);
        setCode(err.code);
        show("error");
      });
    return () => {
      live = false;
      if (url) URL.revokeObjectURL(url);
    };
  }, [attempt]);
  // Game Mode is known here; any other cause comes from the backend, already in the app language.
  const paused = game || code === "game_mode";
  const message = game
    ? w("A prévia fica pausada durante o Modo Jogo.", "Previews pause during Game Mode.", "La vista previa se pausa durante el Modo Juego.")
    : reason || w("Não foi possível gerar a prévia deste trecho.", "Couldn't make a preview of this clip.", "No se pudo generar la vista previa de este corte.");
  const labels = [
    w("Prévia do trecho · até 3 s", "Preview clip · up to 3 s", "Vista previa del corte · hasta 3 s"),
    w("Gerando prévia…", "Making preview…", "Generando vista previa…"),
    w("Tentar de novo", "Try again", "Reintentar"),
  ];
  return (
    <>
      <div className="st-line">
        <button type="button" disabled={state === "busy" || game} onClick={() => request(attempt + 1)}>
          <StableLabel options={labels} value={state === "busy" ? labels[1] : state === "error" ? labels[2] : labels[0]} />
        </button>
      </div>
      {(state === "error" || game) && (
        <Notice tone={paused ? "info" : "warn"}>{message}</Notice>
      )}
      {state.startsWith("blob:") && <img className="st-gif" src={state} alt={w("Prévia do GIF", "GIF preview", "Vista previa del GIF")} />}
    </>
  );
}
