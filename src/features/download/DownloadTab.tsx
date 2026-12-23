// Baixar: the link, its analysis and the choices before it goes to the queue. The sections live
// in their own components (see the imports); this one holds the state and the request flow.
import { invoke } from "@tauri-apps/api/core";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import React, { useEffect, useMemo, useRef, useState } from "react";
import { AnimatePresence, motion } from "motion/react";
import { ArrowDownToLine, ListPlus, Scissors, Wrench } from "../../ui/icons";
import { OutputSummary, type OutputInfo } from "../../ui/OutputSummary";
import { emptyEdit } from "../studio/metadataModel";
import { FollowButton } from "../queue/Planning";
import { cpuReasonText, type CpuReason, sizeBytes } from "../studio/model";
import { useWords } from "../../i18n/words";
import { PLATFORM } from "../../lib/platform";
import { keyLabel } from "../../app/shortcuts";
import { Destination } from "../../app/MobileChip";
import { mobileText } from "../../i18n/mobile";
import { formatDateTime, useLang, useT } from "../../i18n";
import { isOnline, useMobile } from "../../stores/mobileStore";
import {
  api,
  type Classification,
  createDefaultDownloadSpec,
  type Delivery,
  type DownloadSpec,
  type LibraryEntry,
  type MediaMode,
  type PlaylistEntryPreview,
  type Preset,
  type ProbeResult,
  type ProbeScope,
} from "../../lib/ipc";
import { useAppStore } from "../../stores/appStore";
import { useReduceMotion } from "../../app/motion";
import { rootFor, useSettingsStore } from "../../stores/settingsStore";
import { Button, Disclosure, Kbd, Segmented, SPRING_PANEL } from "../../ui/Primitives";
import { ActiveJobs } from "./ActiveJobs";
import { BatchNames } from "./BatchNames";
import { BatchPanel, type Review } from "./BatchPanel";
import { ExtrasPanel } from "./ExtrasPanel";
import { FormatChoices } from "./FormatChoices";
import { MediaCard } from "./MediaCard";
import { DrmNotice, DuplicateNotice, InfoNotice, MigratedNotice, type Notice, ProbeError, type ProbeErrorInfo, ProbeSkeleton, WarnNotice } from "./Notices";
import { OutputRow } from "./OutputRow";
import { PlaylistPicker } from "./PlaylistPicker";
import { PresetRow } from "./PresetRow";
import { Schedule } from "./Schedule";
import { UrlField } from "./UrlField";
import { useStable } from "./useStable";
import { WorkshopPanel } from "./WorkshopPanel";
import {
  audioNote,
  batchNames,
  codecWarning,
  estimatedBytes,
  extrasCount,
  hasEdits,
  recheckPreview,
  outputExtension,
  type Rect,
  renamedPath,
  sameRect,
  scheduleAt,
  submitErrorText,
  visibleEntries,
  workshopCount,
} from "./model";
import "./download.css";

/**
 * Memoized: the app shell renders on every queue event while downloads run; this screen only
 * needs its own state and stores.
 */
export const DownloadTab = React.memo(function DownloadTab({ urlInputRef }: {
  urlInputRef: React.RefObject<HTMLInputElement | null>;
}) {
  const t = useT();
  const w=useWords();
  const [customSize,editSize]=useState(""),[sizeUnit,setUnit]=useState("MB");
  const lang = useLang();
  const mobile = mobileText(lang);
  const [delivery, setDelivery] = useState<Delivery>();
  const destination = <Destination value={delivery} set={setDelivery}/>;
  const stageElRef = useRef<HTMLDivElement | null>(null);
  const urlPlateRef = useRef<HTMLDivElement | null>(null);

  const settings = useSettingsStore((s) => s.settings);
  // The app setting or the system preference, like the shader.
  const reduceMotion = useReduceMotion();
  const presets = useSettingsStore((s) => s.presets);
  const updateSettings = useSettingsStore((s) => s.updateSettings);
  const refreshPresets = useSettingsStore((s) => s.refreshPresets);

  const setStageRect = useAppStore((s) => s.setStageRect);
  const setUrlTargetCenter = useAppStore((s) => s.setUrlTargetCenter);
  const setActiveTab = useAppStore((s) => s.setActiveTab);
  const pendingUrlToLoad = useAppStore((s) => s.pendingUrlToLoad);
  const setPendingUrlToLoad = useAppStore((s) => s.setPendingUrlToLoad);
  const binsStatus = useAppStore((s) => s.binsStatus);

  const revision = React.useRef(0);
  const ready = React.useRef<number | null>(null);
  const submitting = React.useRef(false);
  useEffect(() => () => { revision.current++; }, []);
  const [rawUrl, setRawUrl] = useState("");
  const [later,planTime]=useState("");
  const [edits,amend]=useState(emptyEdit),[editing,editName]=useState(false);
  useEffect(()=>{amend(emptyEdit);editName(false);editSize("")},[rawUrl]);
  const [pattern,changePattern]=useState("");
  const [custom,overwrite]=useState<Record<number,string>>({});
  useEffect(()=>{changePattern("");overwrite({});planTime("")},[rawUrl]);
  const [batchUrls, setBatchUrls] = useState<string[]>([]);
  const [classification, setClassification] = useState<Classification | null>(null);
  const [urlError, setUrlError] = useState<string | null>(null);

  const [probeScope, setProbeScope] = useState<ProbeScope>("single_video");
  const [probing, setProbing] = useState(false);
  const [probeResult, setProbeResult] = useState<ProbeResult | null>(null);
  useEffect(()=>{
    if(!probeResult||probeResult.is_playlist||probeResult.is_live)return;
    const share=(event:Event)=>{
      if(useAppStore.getState().activeTab!=="download")return;
      event.preventDefault();
      setDelivery({device:(event as CustomEvent<string>).detail,temporary:false});
    };
    window.addEventListener("send-to-phone",share);
    return ()=>window.removeEventListener("send-to-phone",share);
  },[probeResult]);
  const [probeError, setProbeError] = useState<ProbeErrorInfo | null>(null);
  const [updating, setUpdating] = useState(false);

  const [spec, setSpec] = useState<DownloadSpec>(() =>
    createDefaultDownloadSpec("video", settings.music_root, settings.video_root)
  );
  const [resolvedPathPreview, setResolvedPathPreview] = useState("");

  // Playlist selection & filtering state
  const [selectedIndices, setSelectedIndices] = useState<Set<number>>(new Set());
  const [hideShorts, setHideShorts] = useState(false);
  const [hideLives, setHideLives] = useState(false);

  // Levels 2 and 3, closed until asked for
  const [extrasOpen, setExtrasOpen] = useState(false);
  const [workshopOpen, setWorkshopOpen] = useState(false);
  const [duplicateEntry, setDuplicateEntry] = useState<{
    entry: LibraryEntry;
    highPriority: boolean;
  } | null>(null);
  const scheduleControl = <Schedule later={later} setLater={planTime} />;
  // A confirmation (with "Ver Fila") or a problem with the request (beside its buttons).
  const [notice, setNotice] = useState<Notice | null>(null);
  const info = (text: string) => setNotice({ tone: "info", text });
  const warn = (text: string) => setNotice({ tone: "warn", text });

  const hasActiveLink =
    rawUrl.trim().length > 0 ||
    batchUrls.length > 0 ||
    probing ||
    probeResult !== null ||
    probeError !== null;

  // Measure Op-Art full-contrast stage rectangle (including smooth 60fps tracking during hero rise/center spring!)
  // Only a real change reaches the store: the shader renders on every new rectangle.
  const lastStage = useRef<Rect | null>(null);
  const lastCenter = useRef<Rect | null>(null);
  useEffect(() => {
    // Returns whether anything moved, so the spring tracking below can stop early.
    const syncRects = () => {
      let moved = false;
      if (stageElRef.current) {
        const r = stageElRef.current.getBoundingClientRect();
        const next = { x: r.left, y: r.top, width: r.width, height: r.height };
        if (!sameRect(lastStage.current, next)) {
          lastStage.current = next;
          setStageRect(next);
          moved = true;
        }
      }
      if (urlPlateRef.current) {
        const u = urlPlateRef.current.getBoundingClientRect();
        const center = { x: u.left + u.width / 2, y: u.top + u.height / 2, width: 0, height: 0 };
        if (!sameRect(lastCenter.current, center)) {
          lastCenter.current = center;
          setUrlTargetCenter(center.x, center.y);
          moved = true;
        }
      }
      return moved;
    };
    syncRects();

    // Track FLIP spring animation frames for 750ms whenever centered/active state changes.
    // Three frames without movement end it: no two forced layouts per frame for
    // 750 ms after every analysis that changes nothing on screen.
    let rafId = 0;
    const t0 = performance.now();
    let still = 0;
    const trackSpring = (now: number) => {
      still = syncRects() ? 0 : still + 1;
      if (now - t0 < 750 && still < 3) {
        rafId = requestAnimationFrame(trackSpring);
      }
    };
    rafId = requestAnimationFrame(trackSpring);

    const ro = new ResizeObserver(() => void syncRects());
    if (stageElRef.current) ro.observe(stageElRef.current);
    const onResize = () => void syncRects();
    window.addEventListener("resize", onResize);
    return () => {
      if (rafId) cancelAnimationFrame(rafId);
      ro.disconnect();
      window.removeEventListener("resize", onResize);
    };
  }, [setStageRect, setUrlTargetCenter, hasActiveLink, probeResult, probing]);

  // Consume external URL paste/drop/re-download triggers
  useEffect(() => {
    if (pendingUrlToLoad) {
      handleUrlInput(pendingUrlToLoad);
      setPendingUrlToLoad(null);
    }
  }, [pendingUrlToLoad]);

  // Sync roots when settings finish loading if user hasn't typed a URL yet
  useEffect(() => {
    if (!rawUrl) {
      setSpec((prev) => ({
        ...prev,
        output_root: prev.mode === "audio" ? settings.music_root : settings.video_root,
        output_template:
          prev.mode === "audio" ? settings.audio_template : settings.video_template,
      }));
    }
  }, [settings.music_root, settings.video_root, settings.audio_template, settings.video_template]);

  const applyPlatformDefaults = (cls: Classification) => {
    const remembered = settings.last_spec_by_platform[cls.platform_id];
    const platformRule = settings.platform_rules.find(
      (r) => r.enabled && r.platform === cls.platform_id
    );
    if (remembered) {
      setSpec({
        ...remembered,
        output_root:
          platformRule?.custom_root ??
          (remembered.mode === "audio" ? settings.music_root : settings.video_root),
        output_template:
          platformRule?.template ??
          (remembered.mode === "audio" ? settings.audio_template : settings.video_template),
      });
    } else {
      const mode = cls.default_mode;
      const fresh = createDefaultDownloadSpec(mode, settings.music_root, settings.video_root);
      fresh.output_template =
        platformRule?.template ??
        (mode === "audio" ? settings.audio_template : settings.video_template);
      if (platformRule?.custom_root) {
        fresh.output_root = platformRule.custom_root;
      }
      setSpec(fresh);
    }
  };

  const triggerProbe = async (targetUrl: string, scope: ProbeScope) => {
    const request = ++revision.current;
    ready.current = null;
    setProbeResult(null);
    setDuplicateEntry(null);
    setProbing(true);
    setProbeError(null);
    try {
      const res = await api.probe(targetUrl, scope);
      if (request !== revision.current) return;
      ready.current = request;
      setNotice(null);
      setProbeResult(res);
      setClassification(res.classification);
      if (res.is_playlist) {
        setSelectedIndices(new Set(res.entries.map((e) => e.index)));
        setSpec((prev) => ({
          ...prev,
          playlist_numbering: true,
          output_template:
            prev.mode === "audio"
              ? settings.playlist_audio_template
              : settings.playlist_video_template,
        }));
      }
      if (res.is_upcoming) {
        setSpec((prev) => ({ ...prev, live_mode: "wait_for_premiere" }));
      }
    } catch (err: any) {
      if (request !== revision.current) return;
      setProbeResult(null);
      setProbeError({
        message: err?.message_pt || String(err),
        hint: err?.hint_pt ?? null,
        code: err?.code,
      });
    } finally {
      if (request === revision.current) setProbing(false);
    }
  };

  const handleUrlInput = async (val: string) => {
    const request = ++revision.current;
    ready.current = null;
    setClassification(null);
    setProbeResult(null);
    setBatchUrls([]);
    setProbing(false);
    setSelectedIndices(new Set());
    setRawUrl(val);
    setUrlError(null);
    setProbeError(null);
    setDuplicateEntry(null);
    setNotice(null);

    let trimmed = val.trim();
    if (!trimmed) {
      setClassification(null);
      setProbeResult(null);
      setBatchUrls([]);
      return;
    }

    // Check if pasted text contains multiple URLs
    if (trimmed.includes("\n") || (trimmed.match(/https?:\/\//g)?.length ?? 0) > 1) {
      const urls = await api.extractUrls(trimmed).catch(() => []);
      if (request !== revision.current) return;
      if (urls.length > 1) {

        const firstCls = await api.classifyUrl(urls[0]).catch(() => null);
        if (request !== revision.current) return;
        ready.current = request;
        setBatchUrls(urls);
        if (firstCls) {
          setClassification(firstCls);
          applyPlatformDefaults(firstCls);
        }
        setProbeResult(null);
        return;
      } else if (urls.length === 1 && urls[0] !== trimmed) {
        trimmed = urls[0];
        setRawUrl(trimmed);
      }
    }
    setBatchUrls([]);

    try {
      const cls = await api.classifyUrl(trimmed);
      if (request !== revision.current) return;
      setClassification(cls);
      applyPlatformDefaults(cls);
      setProbeScope("single_video");

      if (cls.is_drm) {
        setProbeResult(null);
        return;
      }
      triggerProbe(cls.normalized_url, "single_video");
    } catch (e: any) {
      if (request !== revision.current) return;
      setClassification(null);
      setProbeResult(null);
      if (trimmed.length > 8) {
        setUrlError(typeof e === "string" ? e : t.download.invalidLink);
      }
    }
  };

  const switchMode = (mode: MediaMode) => {
    if(mode==="audio") editSize("");
    const isPlaylist = probeResult?.is_playlist ?? false;
    setSpec((prev) => ({
      ...prev,
      mode,
      workshop: mode==="audio" ? {...prev.workshop,target_size_mb:null,target_bytes:null} : prev.workshop,
      output_root: mode === "audio" ? settings.music_root : settings.video_root,
      output_template: isPlaylist
        ? mode === "audio"
          ? settings.playlist_audio_template
          : settings.playlist_video_template
        : mode === "audio"
        ? settings.audio_template
        : settings.video_template,
    }));
  };

  // Live resolved destination path preview
  useEffect(() => {
    let cancelled = false;
    const ext = outputExtension(spec, probeResult?.best_audio_acodec);

    const uploadYear = probeResult?.upload_date?.slice(0, 4) || "2026";
    const uploadMonth = probeResult?.upload_date?.slice(5, 7) || "11";

    api
      .previewPath(spec.output_root, spec.output_template, {
        media_type: spec.mode === "audio" ? t.settings.previewSample.music : t.settings.previewSample.videos,
        platform: classification?.platform_name || "YouTube",
        creator: probeResult?.channel_or_artist || t.download.sampleCreator,
        playlist: probeResult?.playlist_title || null,
        index: 1,
        title: probeResult?.title || t.download.sampleTitle,
        track: probeResult?.title || null,
        id: probeResult?.id || "id",
        year: uploadYear,
        month: uploadMonth,
        ext,
      })
      .then((res) => {
        if (!cancelled) setResolvedPathPreview(res);
      })
      .catch(() => {});

    return () => {
      cancelled = true;
    };
  }, [spec, probeResult, classification, t]);

  // Filtered playlist items
  const filteredPlaylistEntries = useMemo(
    () => visibleEntries(probeResult?.entries ?? [], hideShorts, hideLives),
    [probeResult, hideShorts, hideLives],
  );
  const chosenEntries = useMemo(
    () => filteredPlaylistEntries.filter((e) => selectedIndices.has(e.index)),
    [filteredPlaylistEntries, selectedIndices],
  );

  // Smart 4K VP9/AV1 vs MP4 H.264 compatibility warning
  const compatCodecWarning = useMemo(() => codecWarning(spec, probeResult), [spec, probeResult]);

  // Estimated output size
  const estimatedSizeBytes = useMemo(
    () => estimatedBytes(spec, probeResult),
    [probeResult, spec.mode, spec.max_height],
  );

  // The download's summary; `cpu_reason` says why its video would encode on the CPU.
  const [effective,setEffective]=useState<OutputInfo & { encoder?: string | null; cpu_reason?: CpuReason | null }>();
  // Each request takes a number: an answer that is no longer the latest is dropped.
  const previewRev = useRef(0);
  const askPreview = () => {
    if (!probeResult || probeResult.is_playlist) return;
    const rev = ++previewRev.current;
    void invoke<OutputInfo & { encoder?: string | null; cpu_reason?: CpuReason | null }>("preview_download",{spec:{...spec,edits},title:probeResult.title,duration:probeResult.duration_s})
      .then(info=>{if(rev===previewRev.current)setEffective(info)})
      .catch(()=>{if(rev===previewRev.current)setEffective(undefined)});
  };
  useEffect(()=>{
    previewRev.current++;
    setEffective(undefined);
    if(!probeResult||probeResult.is_playlist)return;
    const timer=window.setTimeout(askPreview,150);
    return ()=>{previewRev.current++;window.clearTimeout(timer)};
  },[probeResult,spec,edits]);
  // While the first GPU test runs the summary says "checking" (F6); ask again once it is done.
  const gpuChecked = binsStatus.capabilities.gpu_checked !== false;
  useEffect(() => {
    if (recheckPreview(gpuChecked, effective?.cpu_reason)) askPreview();
  }, [gpuChecked, effective?.cpu_reason]);
  const chooseCustomFolder = async () => {
    try {
      const picked = await openDialog({
        directory: true,
        multiple: false,
        defaultPath: spec.output_root,
        title: t.download.pickFolderTitle,
      });
      if (typeof picked === "string" && picked.trim()) {
        setSpec((prev) => ({ ...prev, output_root: picked }));
      }
    } catch (error) {
      warn(submitErrorText(error, mobile("offline")));
    }
  };

  const namesFor = (items: { index: number; title: string }[]) => batchNames(pattern, items, custom);
  const [reviewBatch,reviewDuplicates]=useState<Review>();
  const batchItems = useMemo(() => batchUrls.map((_, i) => ({ index: i + 1, title: "" })), [batchUrls]);
  const batchNamesList = useMemo(() => namesFor(batchItems), [batchItems, pattern, custom]);
  const playlistNames = useMemo(() => namesFor(chosenEntries), [chosenEntries, pattern, custom]);
  const batchKey=batchUrls.length>1?JSON.stringify([batchUrls,spec,delivery,batchNamesList]):"";
  const reviewed=reviewBatch?.key===batchKey?reviewBatch:undefined;
  const naming = (items: { index: number; title: string }[], names: string[] | undefined, links: boolean) => (
    <BatchNames items={items} names={names} pattern={pattern} setPattern={changePattern} custom={custom} setCustom={overwrite} links={links} />
  );
  const handleSubmit = async (highPriority: boolean, forceDuplicate = false) => {
    const request = revision.current;
    if (submitting.current) return;
    if (ready.current !== request || (!probeResult && batchUrls.length < 2)) {
      if (rawUrl.trim()) warn(w("Aguarde a análise deste link terminar.","Wait for this link to be checked.","Espera a que termine el análisis de este enlace."));
      return;
    }
    const at = scheduleAt(later, highPriority);
    if (at === "past") { warn(w("Escolha um horário futuro.","Choose a future time.","Elige una hora futura.")); return; }
    if (spec.mode === "video" && customSize && !sizeBytes(customSize, sizeUnit)) {
      setWorkshopOpen(true);
      warn(w("Confira o tamanho máximo na Oficina.","Check the maximum size in the Workshop.","Revisa el tamaño máximo en el Taller."));
      return;
    }
    // The destination already went back to the computer if its phone left; this covers a status
    // that changed between the last render and the click.
    if (delivery && !isOnline(useMobile.getState(), delivery.device)) {
      warn(mobile("offline"));
      return;
    }
    submitting.current = true;
    try {
      setDuplicateEntry(null);
      setNotice(null);

      if (batchUrls.length > 1) {
        const names=batchNamesList;
        const id=crypto.randomUUID();
        const result=await api.enqueueSelection(batchUrls.map((url,i)=>({
          url,spec:names?{...spec,edits:{...emptyEdit,name:names[i]}}:spec,at,delivery,high_priority:highPriority,
          force_duplicate:reviewed?.repeat.includes(i)??false,group_id:id,group_title:t.download.batchDetected(batchUrls.length),
        })),false,reviewed?.duplicates);
        if(request!==revision.current)return;
        if(result.duplicates.length){
          reviewDuplicates({key:batchKey,duplicates:result.duplicates,repeat:[]});
          return;
        }
        reviewDuplicates(undefined);
        if (request !== revision.current) return;
        planTime("");
        ready.current = null;
        setRawUrl("");
        setBatchUrls([]);
        setClassification(null);
        info(t.download.batchAdded(result.added));
        return;
      }

      const targetUrl = probeResult?.url || classification?.normalized_url || rawUrl.trim();
      if (!targetUrl || classification?.is_drm) return;

      if (probeResult?.is_playlist && !spec.concat_playlist) {
        const chosen: PlaylistEntryPreview[] = chosenEntries;
        if (chosen.length === 0) {
          warn(t.download.selectPlaylistItem);
          return;
        }
        const created = await api.enqueuePlaylist(
          probeResult.playlist_title || probeResult.title,
          targetUrl,
          chosen,
          spec,
          highPriority,
          delivery,at,playlistNames
        );
        if (request !== revision.current) return;
        planTime("");
        info(t.download.playlistAdded(created.length));
        return;
      }

      const outcome = await api.enqueue({at,
        delivery,
        url: targetUrl,
        title: probeResult?.title ?? null,
        channel_or_artist: probeResult?.channel_or_artist ?? null,
        thumb_url: probeResult?.thumb_url ?? null,
        duration_s: probeResult?.duration_s ?? null,
        estimated_bytes: estimatedSizeBytes,
        extractor_key: probeResult?.extractor_key ?? null,
        spec: hasEdits(edits) ? { ...spec, edits } : spec,
        high_priority: highPriority,
        force_duplicate: forceDuplicate,
      });

      if (request !== revision.current) return;
      if(outcome.status==="enqueued")planTime("");
      if (outcome.status === "already_queued") {
        info(t.download.alreadyQueued);
      } else if (outcome.status === "already_in_library") {
        setDuplicateEntry({ entry: outcome.entry, highPriority });
      } else {
        info(
          at?w("Agendado","Scheduled","Programado")+" · "+formatDateTime(at*1000):highPriority ? t.download.startingNow : t.download.addedToQueue
        );
      }
    } catch (error) {
      // A refused spec comes back as its message (or { code, message }), already in the app language.
      if (request === revision.current) warn(submitErrorText(error, mobile("offline")));
    } finally {
      submitting.current = false;
    }
  };

  const note = useMemo(() => {
    const key = audioNote(spec);
    return key ? t.download.audioNotes[key] : null;
  }, [spec, t]);

  // Stable handlers for the memoized sections: a parent render does not render them again.
  const commitUrl = useStable((text: string) => void handleUrlInput(text));
  const submitFromField = useStable((now: boolean) => void handleSubmit(now));
  const onMode = useStable(switchMode);
  const applyPreset = useStable((p: Preset) => {
    editSize("");
    setSpec({ ...p.spec, output_root: rootFor(settings, p.spec.mode, classification?.platform_id) });
  });
  const savePreset = useStable(async (name: string) => {
    await api.saveCustomPreset(name, t.download.customPresetDesc, spec);
    await refreshPresets();
  });
  const setNumbering = useStable((v: boolean) => setSpec((prev) => ({ ...prev, playlist_numbering: v })));
  const retryProbe = () => {
    if (classification) void triggerProbe(classification.normalized_url, probeScope);
  };
  const updateEngine = async () => {
    setUpdating(true);
    try {
      await api.updateYtdlp();
      retryProbe();
    } catch (error) {
      setProbeError({ message: submitErrorText(error, mobile("offline")), hint: null });
    } finally {
      setUpdating(false);
    }
  };

  const showBatch = batchUrls.length > 1;
  const showCard = !!probeResult && !probing;
  const warnNode = notice?.tone === "warn" ? <WarnNotice text={notice.text} /> : null;
  const nExtras = extrasCount(spec);
  const nWorkshop = workshopCount(spec);
  // Same line as the Oficina's outputs: only when the video would encode on the CPU.
  // While the first GPU test still runs, "checking" is a wait, not a verdict yet.
  const cpuNote = !effective || !probeResult || probeResult.is_playlist
    ? ""
    : effective.cpu_reason === "checking" && !gpuChecked
      ? w("Verificando a GPU…", "Checking the GPU…", "Comprobando la GPU…")
      : cpuReasonText(effective.cpu_reason, lang);

  return (
    <div className="dl-tab">
      {/* Discreet yt2 migration notice */}
      {settings.migrated_from_yt2 && !settings.migration_banner_dismissed && (
        <MigratedNotice folder={settings.migrated_from_yt2} onClose={() => updateSettings({ migration_banner_dismissed: true })} />
      )}

      {/* Scrollable Main Area: vertically centered when empty; smoothly rises to top when a link enters! */}
      <div className="dl-scroll">
        <div className="dl-scroll-inner" data-active={hasActiveLink}>
          {/* Full-contrast Op-Art Stage around the hero URL input */}
          <motion.div
            ref={stageElRef}
            layout="position"
            transition={
              reduceMotion
                ? { duration: 0 }
                : { type: "spring", stiffness: 210, damping: 27, mass: 0.9 }
            }
            className="dl-stage"
            data-active={hasActiveLink}
          >
            <div className="dl-column">
              <UrlField
                inputRef={urlInputRef}
                plateRef={urlPlateRef}
                value={rawUrl}
                onCommit={commitUrl}
                onSubmit={submitFromField}
                classification={classification}
                playlistCount={probeResult?.is_playlist ? probeResult.playlist_count : null}
                invalid={!!urlError}
              />

              {/* Inline watch?v=...&list=... question */}
              {classification?.has_video_and_playlist && !classification.is_drm && (
                <div className="op-panel dl-scope">
                  <span>{t.download.insidePlaylist}</span>
                  <Segmented<ProbeScope>
                    id="watch-playlist-scope"
                    label={t.download.insidePlaylist}
                    value={probeScope}
                    onChange={(next) => {
                      setProbeScope(next);
                      triggerProbe(classification.normalized_url, next);
                    }}
                    options={[
                      { value: "single_video", label: t.download.onlyThisVideo },
                      {
                        value: "full_playlist",
                        label: t.download.wholePlaylist(probeResult?.playlist_count ?? null),
                      },
                    ]}
                  />
                </div>
              )}
            </div>
          </motion.div>

          {/* Main Content Area below Stage (only mounted when active so URL box centers cleanly when empty!) */}
          <AnimatePresence mode="popLayout">
            {hasActiveLink && (
              <motion.div
                key="active-download-panel"
                initial={reduceMotion ? { opacity: 1 } : { opacity: 0, y: 14 }}
                animate={{ opacity: 1, y: 0 }}
                exit={
                  reduceMotion
                    ? { opacity: 0 }
                    : { opacity: 0, y: 10, transition: { duration: 0.16, ease: [0.2, 0.8, 0.2, 1] } }
                }
                // Starts once the link field has mostly risen into place above it.
                transition={{ duration: 0.22, ease: [0.2, 0.8, 0.2, 1], delay: reduceMotion ? 0 : 0.14 }}
                className="dl-panel-wrap"
                data-natal-clear=""
              >
                <div className="dl-stack">
          {/* Direct DRM notice without probing */}
          {classification?.is_drm && (
            <DrmNotice
              message={classification.drm_message}
              onClear={() => {
                void handleUrlInput("");
                urlInputRef.current?.focus();
              }}
            />
          )}

          {/* Multi-URL batch paste banner */}
          {showBatch && (
            <BatchPanel
              urls={batchUrls}
              mode={spec.mode}
              onMode={onMode}
              review={reviewed}
              onReview={reviewDuplicates}
              onSubmit={() => void handleSubmit(false)}
              destination={destination}
              names={naming(batchItems, batchNamesList, true)}
              schedule={scheduleControl}
              notice={warnNode}
            />
          )}

          {/* Duplicate already-downloaded prompt */}
          {duplicateEntry && (
            <DuplicateNotice
              entry={duplicateEntry.entry}
              onReveal={() => void api.revealInExplorer(duplicateEntry.entry.primary_path).catch(() => {})}
              onAgain={() => void handleSubmit(duplicateEntry.highPriority, true)}
            />
          )}

          {/* Confirmation of the last request, with the way to the Queue */}
          {notice?.tone === "info" && <InfoNotice text={notice.text} onQueue={() => setActiveTab("queue")} />}
          {/* A problem with no request panel to sit in (Enter before the analysis ends) */}
          {!showBatch && !showCard && warnNode}

          {/* Probing skeleton ("Lendo o link...") */}
          {probing && <ProbeSkeleton />}

          {/* Probe Error with Human Recovery Action */}
          {probeError && !probing && (
            <ProbeError
              error={probeError}
              busy={updating}
              onAccounts={() => setActiveTab("settings", "accounts")}
              onUpdate={() => void updateEngine()}
              onRetry={retryProbe}
            />
          )}

          {/* Main Preview + 3-Level Selector Card */}
          {showCard && probeResult && (
            <motion.div
              initial={reduceMotion ? false : { opacity: 0, y: 12 }}
              animate={{ opacity: 1, y: 0 }}
              transition={SPRING_PANEL}
              className="op-panel dl-card"
            >
              <PresetRow presets={presets} spec={spec} onApply={applyPreset} onSave={savePreset} />

              {/* 2-Column Media Info + Selector (strictly bounded with minmax(0, 1fr) + minWidth: 0!) */}
              <div className="dl-media-grid">
                <MediaCard
                  probe={probeResult}
                  mode={spec.mode}
                  estimate={!spec.workshop.target_bytes && !spec.workshop.target_size_mb ? estimatedSizeBytes : null}
                />

                {/* Right Column: Level 1 + Level 2 (Extras) + Level 3 (Oficina) + Destination + Actions */}
                <div className="dl-choices">
                  <FormatChoices spec={spec} setSpec={setSpec} probe={probeResult} onMode={onMode} warning={compatCodecWarning} note={note} />

                  {/* Level 2 (Extras) and Level 3 (Oficina): the same open/close as the sections below. */}
                  <Disclosure
                    className="dl-section"
                    open={extrasOpen}
                    onOpenChange={setExtrasOpen}
                    summary={
                      <>
                        <Scissors size={13} aria-hidden="true" />
                        {w("Extras (legendas, trecho, SponsorBlock, capítulos)", "Extras (subtitles, clip, SponsorBlock, chapters)", "Extras (subtítulos, corte, SponsorBlock, capítulos)")}
                        {nExtras > 0 && <span className="dl-section-count">· {nExtras}</span>}
                      </>
                    }
                  >
                    {extrasOpen && (
                      <ExtrasPanel
                        id="download-extras"
                        spec={spec}
                        setSpec={setSpec}
                        probe={probeResult}
                        later={later}
                        source={rawUrl}
                        edits={edits}
                        delivery={delivery}
                        invalidSize={spec.mode === "video" && !!customSize && !sizeBytes(customSize, sizeUnit)}
                      />
                    )}
                  </Disclosure>

                  <Disclosure
                    className="dl-section"
                    open={workshopOpen}
                    onOpenChange={setWorkshopOpen}
                    summary={
                      <>
                        <Wrench size={13} aria-hidden="true" />
                        {t.download.workshopToggle}
                        {nWorkshop > 0 && <span className="dl-section-count">· {nWorkshop}</span>}
                      </>
                    }
                  >
                    {workshopOpen && (
                      <WorkshopPanel
                        id="download-workshop"
                        spec={spec}
                        setSpec={setSpec}
                        caps={binsStatus.capabilities}
                        customSize={customSize}
                        setCustomSize={editSize}
                        sizeUnit={sizeUnit}
                        setSizeUnit={setUnit}
                        cpu={cpuNote}
                      />
                    )}
                  </Disclosure>

                  {/* Destination: Computador or Celular, then the folder and the name */}
                  {destination}
                  {!delivery?.temporary && (
                    <OutputRow
                      key={probeResult.url}
                      path={renamedPath(resolvedPathPreview, edits.name)}
                      single={!probeResult.is_playlist}
                      edits={edits}
                      setEdits={amend}
                      editing={editing}
                      setEditing={editName}
                      recent={settings.recent_folders}
                      onPick={() => void chooseCustomFolder()}
                      onRecent={(folder) => setSpec((prev) => ({ ...prev, output_root: folder }))}
                    />
                  )}
                  {effective&&!probeResult.is_playlist&&(workshopOpen||effective.limit||effective.extras.length>0||effective.mute||effective.artwork||editing)&&
                    <OutputSummary outputs={[effective]} w={w}/>}
                  {cpuNote && !workshopOpen && <small className="dl-cpu">{cpuNote}</small>}

                  {scheduleControl}
                  {warnNode}
                  {/* Primary Action Buttons */}
                  <div className="dl-actions">
                    <span className="dl-kbd">
                      <Kbd>{keyLabel("Enter", PLATFORM)}</Kbd> {t.download.kbdQueue} · <Kbd>{keyLabel("Ctrl Enter", PLATFORM)}</Kbd> {t.download.kbdNow}
                    </span>
                    <Button variant="secondary" size="lg" onClick={() => void handleSubmit(false)}>
                      <ListPlus size={16} /> {t.download.addToQueue}
                    </Button>
                    <Button variant="primary" size="lg" onClick={() => void handleSubmit(true)}>
                      <ArrowDownToLine size={16} /> {t.download.downloadNow}
                    </Button>
                  </div>
                </div>
              </div>

              {/* Playlist Items Selector */}
              {probeResult.is_playlist && probeResult.entries.length > 0 && (
                <PlaylistPicker
                  key={probeResult.url}
                  entries={filteredPlaylistEntries}
                  total={probeResult.entries.length}
                  selected={selectedIndices}
                  onSelect={setSelectedIndices}
                  hideShorts={hideShorts}
                  hideLives={hideLives}
                  onHideShorts={setHideShorts}
                  onHideLives={setHideLives}
                  numbering={spec.playlist_numbering}
                  onNumbering={setNumbering}
                  names={spec.concat_playlist ? null : naming(chosenEntries, playlistNames, false)}
                  follow={<FollowButton probe={probeResult} spec={spec} />}
                />
              )}
            </motion.div>
          )}
                </div>
              </motion.div>
            )}
          </AnimatePresence>
        </div>
      </div>

      {/* Footer Strip: "Em andamento" (up to 3 active jobs right on the Download tab) */}
      <ActiveJobs />
    </div>
  );
});
