import {ScreenBoundary} from "../ui/ScreenBoundary";
import { Tools } from "./Tools";
import { Studio } from "../features/studio/Studio";
import React, { useEffect, useMemo, useRef, useState } from "react";
import { AnimatePresence, motion } from "motion/react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { ClipboardPaste, Maximize2, Minus, Square, X } from "../ui/icons";
import {
  api,
  AppUpdateInfo,
  BinsStatusPayload,
  GameModeStatus,
  isTauriRuntime,
  Job,
  JobState,
  LaunchMode,
  LimiterStatsPayload,
  Progress,
  readInitialLaunchMode,
  safeListen,
} from "../lib/ipc";
import { formatSpeedPrimary } from "../lib/format";
import { OpArtCanvas } from "../shader/OpArtCanvas";
import { UpdateChip } from "./UpdateNotice";
import { MobileChip } from "./MobileChip";
import { LanguageChip } from "./LanguageChip";
import { ResourcesChip } from "./ResourcesChip";
import { ResizeEdges } from "./ResizeEdges";
import { StartupNotice } from "./StartupNotice";
import { PLATFORM } from "../lib/platform";
import { HTML_LANG, loadSystemLanguage, useLang, useT } from "../i18n";
import { AppTab, useAppStore } from "../stores/appStore";
import { useLimiterStore } from "../stores/limiterStore";
import { attempt, useQueueStore } from "../stores/queueStore";
import { useSettingsStore } from "../stores/settingsStore";
import { DownloadTab } from "../features/download/DownloadTab";
const QueueTab = React.lazy(() => import("../features/queue/QueueTab").then(m => ({default:m.QueueTab})));
const LibraryTab = React.lazy(() => import("../features/library/LibraryTab").then(m => ({default:m.LibraryTab})));
const SettingsTab = React.lazy(() => import("../features/settings/SettingsTab").then(m => ({default:m.SettingsTab})));
const InstallerView = React.lazy(() => import("../features/installer/InstallerView").then(m => ({default:m.InstallerView})));
import { SPRING_UI, StripeProgress, TooltipProvider } from "../ui/Primitives";
import type { Variants } from "motion/react";
import { reducesMotionNow, useReduceMotion } from "./motion";
import { countLabel, TabCount } from "./TabCount";
import { useWords } from "../i18n/words";
import { useChristmas } from "./christmas";
import { useNostalgia } from "../theme/nostalgia/active";
// Seasonal, and gone on 3 January: out of the first chunk, loaded only inside the date window
// (christmasAvailable and the setting stay the gate below).
const NatalLayer = React.lazy(() => import("../theme/natal/Natal").then((m) => ({ default: m.Natal })));
const GreetingLayer = React.lazy(() =>
  import("../theme/natal/StatusGreeting").then((m) => ({ default: m.Greeting })),
);
const Nostalgia = React.lazy(() => import("../theme/nostalgia/Nostalgia").then((m) => ({ default: m.Nostalgia })));
const StartMenu = React.lazy(() => import("../theme/nostalgia/StartMenu").then((m) => ({ default: m.StartMenu })));
function Natal(props: React.ComponentProps<typeof NatalLayer>) {
  return (
    <React.Suspense fallback={null}>
      <NatalLayer {...props} />
    </React.Suspense>
  );
}
function Greeting(props: React.ComponentProps<typeof GreetingLayer>) {
  return (
    <React.Suspense fallback={null}>
      <GreetingLayer {...props} />
    </React.Suspense>
  );
}
import "./app.css";

// Page change: a short fade with a small slide; the old page leaves faster than the new one arrives.
const TAB_ORDER: AppTab[] = ["download", "queue", "library", "settings"];
const PAGE_EASE = [0.2, 0.8, 0.2, 1] as const;
const PAGE_ENTER = { duration: 0.22, ease: PAGE_EASE };
const PAGE_VARIANTS: Variants = {
  enter: (dir: number) => ({ opacity: 0, x: dir * 14 }),
  center: { opacity: 1, x: 0 },
  exit: (dir: number) => ({ opacity: 0, x: dir * -8, transition: { duration: 0.14, ease: PAGE_EASE } }),
};

export const App: React.FC = () => {
  const [launchMode] = useState<LaunchMode>(() => readInitialLaunchMode());
  const lang = useLang();
  useEffect(() => {
    loadSystemLanguage();
  }, []);
  useEffect(() => {
    document.documentElement.lang = HTML_LANG[lang];
  }, [lang]);
  if (launchMode.mode !== "app") {
    return (
      <TooltipProvider>
        <React.Suspense fallback={<ScreenLoading />}>
          <InstallerView launchMode={launchMode} />
        </React.Suspense>
      </TooltipProvider>
    );
  }
  return <MainApp />;
};

const MainApp: React.FC = () => {
  const t = useT();
  const w = useWords();
  const reduceMotion = useReduceMotion();
  // The Christmas layer exists only inside its date window and with the setting on.
  const christmas = useChristmas();
  const nostalgia = useNostalgia();
  // Windows of the Nostalgia era changed pages and tabs at once.
  const still = reduceMotion || nostalgia;
  const urlInputRef = useRef<HTMLInputElement | null>(null);

  const activeTab = useAppStore((s) => s.activeTab);
  const setActiveTab = useAppStore((s) => s.setActiveTab);

  // Pages slide toward the side of the tab you opened (1 = a tab to the right, -1 = to the left).
  const prevTabRef = useRef<AppTab>(activeTab);
  const tabDirection = TAB_ORDER.indexOf(activeTab) >= TAB_ORDER.indexOf(prevTabRef.current) ? 1 : -1;
  useEffect(() => {
    prevTabRef.current = activeTab;
  }, [activeTab]);
  const setStageRect = useAppStore((s) => s.setStageRect);
  const setDragOverActive = useAppStore((s) => s.setDragOverActive);
  const lastCompletion=useRef(0);
  const fireRipple = useAppStore((s) => s.fireRipple);
  const clipboardSuggestion = useAppStore((s) => s.clipboardSuggestion);
  const setClipboardSuggestion = useAppStore((s) => s.setClipboardSuggestion);
  const setPendingUrlToLoad = useAppStore((s) => s.setPendingUrlToLoad);
  const binsStatus = useAppStore((s) => s.binsStatus);
  const setBinsStatus = useAppStore((s) => s.setBinsStatus);

  const reduceMotionSetting = useSettingsStore((s) => s.settings.reduce_motion);
  const loadSettings = useSettingsStore((s) => s.loadSettings);

  // Only the counts: progress (10–30 Hz) and limiter:stats must not re-render the whole window.
  const countKey = useQueueStore((s) => queueCountKey(s.jobs));
  const loadQueue = useQueueStore((s) => s.loadQueue);
  const setJobs = useQueueStore((s) => s.setJobs);
  const applyProgressEvent = useQueueStore((s) => s.applyProgressEvent);

  const setLimiterStats = useLimiterStore((s) => s.setStats);
  const setGameMode = useLimiterStore((s) => s.setGameMode);

  const [updateBannerVer, setUpdateBannerVer] = useState<string | null>(null);
  const [appUpdate, setAppUpdate] = useState<AppUpdateInfo | null>(null);
  const [applyingUpdate, setApplyingUpdate] = useState(false);
  const [updateError, setUpdateError] = useState<string | null>(null);
  // The installer cannot replace a read-only or translocated copy: the chip says why.
  const [updateBlocker, setUpdateBlocker] = useState<string | null>(null);
  // Asked once at start: the chip shows it when an update arrives; Settings shows it anyway.
  useEffect(() => {
    void api.getUpdateBlocker().then(setUpdateBlocker).catch(() => setUpdateBlocker(null));
  }, []);
  const [updatingYtdlp, setUpdatingYtdlp] = useState(false);
  const [ytdlpUpdateError, setYtdlpUpdateError] = useState<string | null>(null);
  const [maximized, setMaximized] = useState(false);

  // Shrink stage to the top Notch crown strip whenever user switches away from Download tab
  useEffect(() => {
    if (activeTab !== "download") {
      setStageRect({ x: 0, y: 0, width: window.innerWidth, height: 52 });
    }
  }, [activeTab, setStageRect]);

  // Initial load + Tauri backend event subscriptions
  useEffect(() => {
    loadSettings();
    loadQueue();
    api.getBinsStatus().then(setBinsStatus);
    api.getGameModeStatus().then(setGameMode);
    api.getPendingUpdate().then((u) => u && setAppUpdate(u));

    let disposed=false;
    const unlisteners: (() => void)[] = [];
    const register=(off:()=>void)=>{if(disposed)off();else unlisteners.push(off)};
    (async () => {
      register(
        await safeListen<BinsStatusPayload>("bins:status", (st) => {
          setBinsStatus(st);
          if (st.update_available) setUpdateBannerVer(st.update_available);
        })
      );
      register(
        await safeListen<string>("bins:update_available", (ver) => {
          setUpdateBannerVer(ver);
        })
      );
      register(
        await safeListen<Job[]>("queue:changed", (list) => {
          setJobs(list);
        })
      );
      register(
        await safeListen<{
          id: string;
          attempts:number;
          sequence:number;
          state: JobState;
          progress: Progress;
          equivalent_cmd: string;
        }>("job:progress", (ev) => {
          applyProgressEvent(ev);
        })
      );
      register(
        await safeListen<string>("job:completed", (jobId) => {
          if(document.hidden||reducesMotionNow()||useLimiterStore.getState().gameMode.active||Date.now()-lastCompletion.current<3000)return;
          lastCompletion.current=Date.now();
          const el = document.querySelector(`[data-job-row-id="${jobId}"]`);
          if (el) {
            const r = el.getBoundingClientRect();
            fireRipple(r.left + r.width * 0.5, r.top + r.height * 0.5, 1.15);
          } else {
            fireRipple(window.innerWidth * 0.5, window.innerHeight * 0.65, 1.0);
          }
        })
      );
      register(
        await safeListen<LimiterStatsPayload>("limiter:stats", (st) => {
          setLimiterStats(st);
        })
      );
      register(
        await safeListen<GameModeStatus>("gamemode:changed", (gm) => {
          setGameMode(gm);
        })
      );
      register(
        await safeListen<AppUpdateInfo>("app:update_ready", (u) => {
          setAppUpdate(u);
        })
      );
      register(await safeListen("queue:storage-error",()=>useQueueStore.setState({storageError:true})));
    })();

    return () => {
      disposed=true;
      unlisteners.forEach((fn) => fn());
    };
  }, []);

  // Window Focus Clipboard Detector -> discreet 6s pill
  useEffect(() => {
    let hideTimer: ReturnType<typeof setTimeout> | null = null;
    const seenClipboard = new Set<string>();

    const checkClipboardOnFocus = async () => {
      try {
        const text = await navigator.clipboard.readText();
        const trimmed = text?.trim();
        if (!trimmed || !trimmed.startsWith("http") || seenClipboard.has(trimmed)) {
          return;
        }
        const alreadyInQueue = useQueueStore
          .getState()
          .jobs.some((j) => j.url === trimmed);
        if (alreadyInQueue) return;

        const cls = await api.classifyUrl(trimmed);
        if (cls && !cls.is_drm && cls.platform_id !== "generic") {
          seenClipboard.add(trimmed);
          setClipboardSuggestion({ url: trimmed, platformName: cls.platform_name });
          if (hideTimer) clearTimeout(hideTimer);
          hideTimer = setTimeout(() => setClipboardSuggestion(null), 6000);
        }
      } catch {
        // Ignore clipboard read denials when unfocused
      }
    };

    window.addEventListener("focus", checkClipboardOnFocus);
    return () => {
      window.removeEventListener("focus", checkClipboardOnFocus);
      if (hideTimer) clearTimeout(hideTimer);
    };
  }, [setClipboardSuggestion]);

  // Global keyboard shortcuts + Global Paste & Drag-and-Drop
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (document.querySelector('[role="dialog"]') || e.defaultPrevented || e.isComposing || e.getModifierState("AltGraph") || e.repeat || (e.target as HTMLElement)?.closest("[data-bind]")) return;
      const target = e.target as HTMLElement | null;
      const inInput =
        target && (target.tagName === "INPUT" || target.tagName === "TEXTAREA");

      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "l") {
        e.preventDefault();
        setActiveTab("download");
        setTimeout(() => urlInputRef.current?.focus(), 20);
        return;
      }
      if(target?.closest("button,[role=slider],[role=switch],[role=menuitem],[contenteditable=true],summary,a,select"))return;
      // Read at the key press: the window does not subscribe to the job list.
      const { jobs, selectedIds } = useQueueStore.getState();
      if (!inInput && activeTab === "queue" && selectedIds.length > 0) {
        if (e.key === " ") {
          e.preventDefault();
          const first = jobs.find((j) => j.id === selectedIds[0]);
          if (first) {
            if (first.state === "paused")
              void attempt(() => api.resume(first.id), t.app.jobFailed.resume);
            else void attempt(() => api.pause(first.id), t.app.jobFailed.pause);
          }
        } else if (e.key === "Delete" || (PLATFORM === "macos" && e.key === "Backspace")) {
          e.preventDefault();
          void attempt(() => api.removeJobs(selectedIds), t.app.jobFailed.remove);
        }
      }
    };

    const onPaste = (e: ClipboardEvent) => {
      const target = e.target as HTMLElement | null;
      if (target && (target.tagName === "INPUT" || target.tagName === "TEXTAREA")) {
        return;
      }
      if(document.querySelector('[role="dialog"]')||target?.isContentEditable)return;
      const pasted = e.clipboardData?.getData("text");
      if (pasted && pasted.trim()) {
        e.preventDefault();
        setActiveTab("download");
        setPendingUrlToLoad(pasted.trim());
      }
    };

    const onDragOver = (e: DragEvent) => {
      if (e.dataTransfer?.types.includes("text/uri-list") || e.dataTransfer?.types.includes("text/plain")) {
        e.preventDefault();
        setDragOverActive(true);
      }
    };
    const onDragLeave = (e: DragEvent) => {
      if (e.relatedTarget === null) {
        setDragOverActive(false);
      }
    };
    const onDrop = (e: DragEvent) => {
      setDragOverActive(false);
      if (e.dataTransfer?.files.length) {
        e.preventDefault();
        return;
      }
      const text =
        e.dataTransfer?.getData("text/uri-list") || e.dataTransfer?.getData("text/plain");
      if (text && text.trim()) {
        e.preventDefault();
        setActiveTab("download");
        setPendingUrlToLoad(text.trim());
      }
    };

    window.addEventListener("keydown", onKeyDown);
    window.addEventListener("paste", onPaste);
    // WebKit asks a new element with `dragenter` alone: a link let go right on its edge would open in the window.
    window.addEventListener("dragenter", onDragOver);
    window.addEventListener("dragover", onDragOver);
    window.addEventListener("dragleave", onDragLeave);
    window.addEventListener("drop", onDrop);
    return () => {
      window.removeEventListener("keydown", onKeyDown);
      window.removeEventListener("paste", onPaste);
      window.removeEventListener("dragenter", onDragOver);
      window.removeEventListener("dragover", onDragOver);
      window.removeEventListener("dragleave", onDragLeave);
      window.removeEventListener("drop", onDrop);
    };
  }, [activeTab, t]);

  const [activeCount, queuedCount] = countKey.split(":").map(Number);
  const queueCounts = { active: activeCount, queued: queuedCount, badge: activeCount + queuedCount };

  // The system also maximizes and restores on its own (double click on the top bar, a keyboard
  // shortcut, a screen edge), and the button follows.
  useEffect(() => {
    if (PLATFORM === "macos" || !isTauriRuntime()) return;
    const follow = () => void getCurrentWindow().isMaximized().then(setMaximized, () => undefined);
    follow();
    window.addEventListener("resize", follow);
    return () => window.removeEventListener("resize", follow);
  }, []);

  const winMinimize = () => isTauriRuntime() && getCurrentWindow().minimize();
  const winToggleMax = async () => {
    if (!isTauriRuntime()) return;
    const w = getCurrentWindow();
    await w.toggleMaximize();
    setMaximized(await w.isMaximized());
  };
  const winClose = () => isTauriRuntime() && getCurrentWindow().close();

  const applyAppUpdate = async () => {
    setApplyingUpdate(true);
    setUpdateError(null);
    try {
      await api.applyUpdateNow();
    } catch (e) {
      setApplyingUpdate(false);
      setUpdateError(
        typeof e === "string" && e
          ? e
          : t.app.updateFailed,
      );
    }
  };

  const applyYtdlpUpdate = async () => {
    setUpdatingYtdlp(true);
    setYtdlpUpdateError(null);
    try {
      await api.updateYtdlp();
      setUpdateBannerVer(null);
      setBinsStatus(await api.getBinsStatus());
    } catch (e) {
      setYtdlpUpdateError(String(e));
    } finally {
      setUpdatingYtdlp(false);
    }
  };

  const navTabs: { id: AppTab; label: string; badge?: number }[] = [
    { id: "download", label: t.app.tabs.download },
    { id: "queue", label: t.app.tabs.queue, badge: queueCounts.badge },
    { id: "library", label: t.app.tabs.library },
    { id: "settings", label: t.app.tabs.settings },
  ];

  // Right window controls pill (macOS keeps its own buttons, on the left).
  const windowControls =
    PLATFORM !== "macos" ? (
      <div className="window-controls-pill">
        <button type="button" onClick={winMinimize} aria-label={t.app.window.minimize} className="win-ctrl-btn">
          <Minus size={13} />
        </button>
        <button type="button" onClick={winToggleMax} aria-label={t.app.window.maximize} className="win-ctrl-btn">
          {maximized ? <Square size={11} /> : <Maximize2 size={12} />}
        </button>
        <button type="button" onClick={winClose} aria-label={t.app.window.close} className="win-ctrl-btn win-ctrl-close">
          <X size={14} />
        </button>
      </div>
    ) : null;

  return (
    <TooltipProvider>
      <div
        data-natal={christmas.on ? "on" : undefined}
        onClick={(e) => {
          // Click on empty background triggers a subtle ripple
          if (e.target === e.currentTarget) {
            fireRipple(e.clientX, e.clientY, 0.75);
          }
        }}
        style={{
          width: "100vw",
          height: "100vh",
          display: "flex",
          flexDirection: "column",
          position: "relative",
          overflow: "hidden",
        }}
      >
        {/* Fullscreen WebGL2 Op-Art Background */}
        {nostalgia ? (
          <React.Suspense fallback={null}>
            <Nostalgia />
          </React.Suspense>
        ) : (
          <OpArtCanvas />
        )}
        {christmas.available && (
          <Natal enabled={christmas.on} reduceMotion={reduceMotionSetting} paused={christmas.paused} />
        )}

        {/* Sculpted Top-Docked Architectural Notch + Corner Docks */}
        <ResizeEdges />

        <ScreenBoundary name="header">
        <header
          className="notch-header-shell"
          data-platform={PLATFORM}
          data-maximized={maximized || undefined}
          data-tauri-drag-region
        >
          <div className="notch-top-rim" />

          {/* Left Brand Corner Pill with Live Op-Art Cutout Hole ("furo") */}
          <div
            className="brand-corner-pill"
            data-tauri-drag-region
          >
            <div className="brand-pill-bg-mask" />
            <div className="brand-hole-badge" aria-hidden="true" />
            <span className="font-display brand-word" data-tauri-drag-region>
              BOLADÃO
            </span>
          </div>

          {/* Center Top-Docked Notch (G1-continuous concave shoulder fillets + sliding Op-Art pill) */}
          <motion.nav
            layout
            transition={still ? { duration: 0 } : SPRING_UI}
            aria-label={t.app.mainNav}
            className="notch-dock"
          >
            {/* Left Concave Shoulder Fillet */}
            <svg
              className="notch-ear notch-ear-left"
              viewBox="0 0 14 14"
              fill="none"
              aria-hidden="true"
            >
              <path d="M 0 0 L 14 0 L 14 14 A 14 14 0 0 0 0 0 Z" fill="var(--surface-1)" />
              <path
                d="M 0 0.5 A 13.5 13.5 0 0 1 13.5 14"
                stroke="var(--line)"
                strokeWidth="1"
              />
            </svg>

            {navTabs.map((t) => {
              const selected = activeTab === t.id;
              return (
                <button
                  key={t.id}
                  type="button"
                  data-active={selected ? "true" : "false"}
                  aria-current={selected ? "page" : undefined}
                  aria-label={typeof t.badge === "number" ? countLabel(w, t.label, t.badge) : undefined}
                  onClick={() => setActiveTab(t.id)}
                  className="notch-tab-btn font-display"
                  style={{
                    color: selected ? "var(--on-accent)" : "var(--text-2)",
                  }}
                >
                  {selected && (
                    <motion.span
                      layoutId="notch-active-pill"
                      transition={still ? { duration: 0 } : SPRING_UI}
                      style={{
                        position: "absolute",
                        inset: 0,
                        borderRadius: 8,
                        background: "var(--accent)",
                        zIndex: -1,
                      }}
                    />
                  )}
                  <span>{t.label}</span>
                  {/* No room at zero; it grows in when the queue gets work and rolls its digits. */}
                  {typeof t.badge === "number" && (
                    <TabCount value={t.badge} selected={selected} reduceMotion={still} />
                  )}
                </button>
              );
            })}

            {/* Right Concave Shoulder Fillet */}
            <svg
              className="notch-ear notch-ear-right"
              viewBox="0 0 14 14"
              fill="none"
              aria-hidden="true"
            >
              <path d="M 0 0 L 14 0 L 0 14 Z" fill="none" />
              <path d="M 0 0 L 14 0 A 14 14 0 0 0 0 14 Z" fill="var(--surface-1)" />
              <path
                d="M 14 0.5 A 13.5 13.5 0 0 0 0.5 14"
                stroke="var(--line)"
                strokeWidth="1"
              />
            </svg>
          </motion.nav>

          {windowControls}
        </header>
        </ScreenBoundary>

        <StartupNotice />

        {/* Discreet 6-second Clipboard Pill when window regains focus */}
        <AnimatePresence>
          {clipboardSuggestion && (
            <motion.div
              initial={reduceMotion ? { opacity: 0 } : { opacity: 0, y: -12 }}
              animate={{ opacity: 1, y: 0 }}
              exit={reduceMotion ? { opacity: 0 } : { opacity: 0, y: -10 }}
              transition={reduceMotion ? { duration: 0 } : SPRING_UI}
              className="clip-pill-wrap"
            >
              <div className="op-panel clip-pill">
                <ClipboardPaste size={14} color="var(--accent-text)" aria-hidden="true" />
                <button
                  type="button"
                  className="clip-pill-main"
                  onClick={() => {
                    setActiveTab("download");
                    setPendingUrlToLoad(clipboardSuggestion.url);
                    setClipboardSuggestion(null);
                  }}
                >
                  {t.app.clipboardPaste(clipboardSuggestion.platformName)}
                </button>
                <button
                  type="button"
                  className="clip-pill-close"
                  aria-label={t.app.window.close}
                  onClick={() => setClipboardSuggestion(null)}
                >
                  <X size={13} />
                </button>
              </div>
            </motion.div>
          )}
        </AnimatePresence>

        {/* Main Viewport OR First-Run Extraction Screen ("Preparando os motores") */}
        <main style={{ flex: 1, minHeight: 0, position: "relative" }}>
          {binsStatus.extracting ? (
            <div
              style={{
                height: "100%",
                display: "flex",
                alignItems: "center",
                justifyContent: "center",
                padding: 24,
                position: "relative",
                zIndex: 10,
              }}
            >
              <div
                className="op-panel"
                style={{
                  width: "100%",
                  maxWidth: 460,
                  padding: 28,
                  display: "flex",
                  flexDirection: "column",
                  gap: 14,
                }}
              >
                <div className="font-display" style={{ fontSize: "var(--fs-2xl)" }}>
                  {t.app.enginesTitle}
                </div>
                <div style={{ fontSize: "var(--fs-md)", color: "var(--text-2)" }}>{t.app.enginesBody}</div>
                <StripeProgress
                  pct={binsStatus.progress_pct}
                  state="downloading"
                  speedBps={8 * 1024 * 1024}
                  height={12}
                />
                <div
                  className="font-mono-num"
                  style={{
                    display: "flex",
                    justifyContent: "space-between",
                    fontSize: "var(--fs-sm)",
                    color: "var(--text-2)",
                  }}
                >
                  <span>{binsStatus.stage}</span>
                  <span>{Math.floor(binsStatus.progress_pct * 100)}%</span>
                </div>
              </div>
            </div>
          ) : (
            <AnimatePresence mode="popLayout" initial={false} custom={tabDirection}>
              <motion.div
                key={activeTab}
                custom={tabDirection}
                variants={still ? undefined : PAGE_VARIANTS}
                initial={still ? false : "enter"}
                animate={still ? undefined : "center"}
                exit={still ? undefined : "exit"}
                transition={PAGE_ENTER}
                style={{ height: "100%" }}
              >
                <ScreenBoundary key={activeTab} name={activeTab}>
                  <React.Suspense fallback={<ScreenLoading />}>
                    {activeTab === "download" && <DownloadTab urlInputRef={urlInputRef} />}
                    {activeTab === "queue" && <QueueTab />}
                    {activeTab === "library" && <LibraryTab />}
                    {activeTab === "settings" && <SettingsTab />}
                  </React.Suspense>
                </ScreenBoundary>
              </motion.div>
            </AnimatePresence>
          )}
        </main>

        {/* Bottom 32px Status Bar — Always Visible. Its own boundary: a failing chip never blanks the window. */}
        <ScreenBoundary name="footer">
        <footer className="status-bar" data-natal-ground="">
          {/* Left: Total Speed + 60s Sparkline */}
          <div className="status-left">
            {nostalgia && (
              <React.Suspense fallback={null}>
                <StartMenu onExit={() => void winClose()} />
              </React.Suspense>
            )}
            <FooterSpeed />
          </div>

          {/* Center: Active & Queued Summary */}
          <div className="font-mono-num status-center">
            {t.app.activeCount(queueCounts.active)} · {t.app.queuedCount(queueCounts.queued)}
          </div>

          {/* Right: updates ready, then language and bandwidth + disk, each with its own popover */}
          <div className="status-right">
            {/* Updates ready: Boladão (downloaded and verified) and the yt-dlp engine */}
            {appUpdate && (
              <UpdateChip
                label={t.update.appChip(appUpdate.version)}
                ariaLabel={t.update.appAria(appUpdate.version)}
                title={t.update.appTitle(appUpdate.version)}
                body={t.update.appBody}
                actionLabel={t.update.restartNow}
                busyLabel={t.update.restarting}
                laterLabel={t.common.later}
                busy={applyingUpdate}
                error={updateError}
                blocked={updateBlocker}
                autoOpen
                onAction={applyAppUpdate}
              />
            )}
            {updateBannerVer && (
              <UpdateChip
                label={`yt-dlp ${updateBannerVer}`}
                ariaLabel={t.update.ytdlpAria(updateBannerVer)}
                title={t.update.ytdlpTitle}
                body={t.update.ytdlpBody(updateBannerVer)}
                actionLabel={t.update.updateNow}
                busyLabel={t.update.updating}
                laterLabel={t.common.later}
                busy={updatingYtdlp}
                error={ytdlpUpdateError}
                autoOpen={!appUpdate}
                onAction={applyYtdlpUpdate}
              />
            )}
            <div className="status-chips">
              <MobileChip />
              <LanguageChip />
              <ResourcesChip />
              <Tools update={appUpdate?.version||updateBannerVer||undefined}/>
            </div>

            <span aria-hidden="true" className="status-sep" />
            {christmas.available && <Greeting enabled={christmas.on} reduceMotion={reduceMotionSetting} />}
            <span
              role="link"
              tabIndex={0}
              aria-label={t.app.authorLink}
              onClick={() => api.openAuthorProfile()}
              onKeyDown={(e) => {
                if (e.key === "Enter" || e.key === " ") {
                  e.preventDefault();
                  api.openAuthorProfile();
                }
              }}
              className="font-mono-num status-author"
            >
              <span>@</span>
              <span>aekasota</span>
            </span>
          </div>
        </footer>
        </ScreenBoundary>

        {/* The Workshop opens as a dialog; a failure in it never takes the app down. */}
        <ScreenBoundary name="studio" overlay>
          <Studio />
        </ScreenBoundary>
      </div>
    </TooltipProvider>
  );
};

const ACTIVE_STATES = new Set<JobState>(["downloading", "probing", "postprocessing", "workshop", "waiting_premiere"]);
let countedJobs: Job[] | null = null;
let countedKey = "0:0";
/** "active:queued" for the tab badge and the status bar; a string, so the selector compares by value. */
function queueCountKey(jobs: Job[]): string {
  if (jobs === countedJobs) return countedKey;
  let active = 0;
  let queued = 0;
  for (const j of jobs) {
    if (ACTIVE_STATES.has(j.state)) active += 1;
    else if (j.state === "queued" || j.state === "paused") queued += 1;
  }
  countedJobs = jobs;
  countedKey = `${active}:${queued}`;
  return countedKey;
}

/** Total speed and the 60 s sparkline: the only part of the window that follows limiter:stats. */
function FooterSpeed() {
  const stats = useLimiterStore((s) => s.stats);
  const unit = useSettingsStore((s) => s.settings.speed_unit);
  const path = useMemo(() => {
    const pts = stats.sparkline_60s;
    if (!pts || pts.length === 0) return "";
    const max = Math.max(...pts, 64 * 1024);
    const w = 68;
    const h = 16;
    return pts
      .map((v, i) => {
        const x = (i / Math.max(1, pts.length - 1)) * w;
        const y = h - (v / max) * (h - 2) - 1;
        return `${i === 0 ? "M" : "L"}${x.toFixed(1)},${y.toFixed(1)}`;
      })
      .join(" ");
  }, [stats.sparkline_60s]);
  return (
    <>
      <span className="font-mono-num status-speed">{formatSpeedPrimary(stats.speed_bps, unit)}</span>
      {/* Idle for the whole minute: the line rests in the divider color, not the accent. */}
      <svg
        className="status-spark"
        width="68"
        height="16"
        aria-hidden="true"
        data-idle={stats.sparkline_60s?.some((v) => v > 0) ? undefined : ""}
      >
        <path d={path} fill="none" stroke="var(--accent)" strokeWidth="1.6" strokeLinejoin="round" />
      </svg>
    </>
  );
}

/** Lazy screens load in a few frames; the skeleton keeps the page from flashing empty. */
function ScreenLoading() {
  const t = useT();
  return (
    <div className="screen-loading" role="status" aria-label={t.app.loading}>
      <div className="op-skeleton" />
      <div className="op-skeleton" />
    </div>
  );
}
