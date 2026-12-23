import { NostalgiaSettings } from "../../theme/nostalgia/NostalgiaSettings";
import {Maintenance} from "./Maintenance";
import {ReceivedSection} from "./ReceivedSection";
import { useWords } from "../../i18n/words";
import {useChristmasAvailable} from "../../app/christmas";
import {useReduceMotion} from "../../app/motion";
import "./settings.css";
import {Backup} from "../../app/Tools";
import React, { useEffect, useState } from "react";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import {
  AlertCircle,
  Cpu,
  FolderOpen,
  Gamepad2,
  Plus,
  X,
  Gauge,
  KeyRound,
  Palette,
  RefreshCw,
  RotateCcw,
  Sliders,
  Terminal,
  Trash2,
} from "../../ui/icons";
import {
  api,
  BandwidthProfile,
  CollisionPolicy,
  GameModeOverride,
  safeListen,
  SpeedUnit,
  ThemeId,
} from "../../lib/ipc";
import {
  bpsToLogSlider,
  formatDualBandwidth,
  logSliderToBps,
  quoteArgs,
} from "../../lib/format";
import { useAppStore } from "../../stores/appStore";
import { useLimiterStore } from "../../stores/limiterStore";
import { useSettingsStore } from "../../stores/settingsStore";
import {
  Button,
  Chip,
  PathPreview,
  PlatformIcon,
  NumberField,
  Segmented,
  SelectableCard,
  Slider,
  StableLabel,
  Toggle,
  Tooltip,
} from "../../ui/Primitives";
import { formatDate, formatDecimal, useT } from "../../i18n";
import { forPlatform, PLATFORM } from "../../lib/platform";
import { NEWS_TITLE } from "../../app/news";

// Where the profile lives on each system (paths/mod.rs).
const CONFIG_DIR = forPlatform({
  windows: "%APPDATA%\\Boladao",
  macos: "~/Library/Application Support/Boladao",
  linux: "~/.config/boladao",
});
const LOCAL_DIR = forPlatform({
  windows: "%LOCALAPPDATA%\\Boladao",
  macos: "~/Library/Application Support/Boladao",
  linux: "~/.local/share/boladao",
});

const HOST_NAMES: Record<string, string> = { youtube: "YouTube", instagram: "Instagram", tiktok: "TikTok" };

const ACCOUNT_PLATFORMS = [
  { id: "youtube", name: "YouTube / YouTube Music", slug: "youtube", color: "#FF0033" },
  { id: "instagram", name: "Instagram", slug: "instagram", color: "#E4405F" },
  { id: "tiktok", name: "TikTok", slug: "tiktok", color: "#00F2EA" },
  { id: "twitter", name: "X / Twitter", slug: "x", color: "#F2EEE6" },
  { id: "facebook", name: "Facebook", slug: "facebook", color: "#0866FF" },
  { id: "twitch", name: "Twitch", slug: "twitch", color: "#9146FF" },
  { id: "vimeo", name: "Vimeo", slug: "vimeo", color: "#1AB7EA" },
];

export const SettingsTab: React.FC = () => {
  const t = useT();
  const w = useWords();
  const reduceMotion = useReduceMotion();
  // The switch exists only inside the date window, re-checked on focus and at the boundary.
  const christmas = useChristmasAvailable();
  const [updateBlocker, setUpdateBlocker] = useState<string | null>(null);
  useEffect(() => {
    void api.getUpdateBlocker().then(setUpdateBlocker).catch(() => setUpdateBlocker(null));
  }, []);
  const settings = useSettingsStore((s) => s.settings);
  const presets = useSettingsStore((s) => s.presets);
  const updateSettings = useSettingsStore((s) => s.updateSettings);
  const loadSettings = useSettingsStore((s) => s.loadSettings);
  const refreshPresets = useSettingsStore((s) => s.refreshPresets);

  const activeSection = useAppStore((s) => s.settingsSection);
  // Each section opens at its top, not at the scroll position of the previous one.
  const box = React.useRef<HTMLDivElement>(null);
  useEffect(() => {
    box.current?.scrollTo({ top: 0 });
  }, [activeSection]);
  const setActiveTab = useAppStore((s) => s.setActiveTab);
  const binsStatus = useAppStore((s) => s.binsStatus);
  const setBinsStatus = useAppStore((s) => s.setBinsStatus);

  const limiterStats = useLimiterStore((s) => s.stats);
  const gameMode = useLimiterStore((s) => s.gameMode);
  const setGameMode = useLimiterStore((s) => s.setGameMode);

  const [audioPreview, setAudioPreview] = useState("");
  const [videoPreview, setVideoPreview] = useState("");
  const [runningProcs, setRunningProcs] = useState<string[]>([]);
  const [newGameExe, setNewGameExe] = useState("");
  const [openLoginPlatform, setOpenLoginPlatform] = useState<string | null>(null);
  const [accountMsg, setAccountMsg] = useState<string | null>(null);

  useEffect(() => {
    let unlisten: (() => void) | null = null;
    safeListen<string>("accounts:login_window_closed", (closedId) => {
      setOpenLoginPlatform((cur) => (cur === closedId ? null : cur));
    }).then((fn) => {
      unlisten = fn;
    });
    return () => {
      unlisten?.();
    };
  }, []);

  // Components & supported sites state
  const [diagOutput, setDiagOutput] = useState<string | null>(null);
  const pendingDiagnostic = useAppStore((s) => s.pendingDiagnostic);
  const [testing, setTesting] = useState(false);
  const runDiagnostic = React.useCallback(async () => {
    setTesting(true);
    setDiagOutput(t.settings.components.running);
    try {
      setDiagOutput(await api.runYtdlpDiagnostic());
    } catch {
      setDiagOutput(t.settings.components.diagnosticError);
    } finally {
      setTesting(false);
    }
  }, [t]);
  useEffect(() => {
    if (!pendingDiagnostic || !useAppStore.getState().pendingDiagnostic) return;
    useAppStore.setState({ pendingDiagnostic: false });
    if (!testing) void runDiagnostic();
  }, [pendingDiagnostic, runDiagnostic, testing]);
  const [updatingYtdlp, setUpdatingYtdlp] = useState(false);
  const [extractors, setExtractors] = useState<string[]>([]);
  const [extractorSearch, setExtractorSearch] = useState("");
  const [extraArgsText, setExtraArgsText] = useState(() => quoteArgs(settings.global_extra_ytdlp_args));
  const [argsIssue, setArgsIssue] = useState("");
  const [argsCount, setArgsCount] = useState(0);
  // Immediate feedback while typing, from the same parser the queue uses.
  useEffect(() => {
    let live = true;
    const timer = setTimeout(() => {
      api
        .parseExtraArgs(extraArgsText)
        .then((args) => {
          if (!live) return;
          setArgsIssue("");
          setArgsCount(args.length);
        })
        .catch((e) => {
          if (!live) return;
          setArgsIssue(typeof e === "string" ? e : "");
          setArgsCount(0);
        });
    }, 250);
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [extraArgsText]);

  // Live path previews for Audio and Video templates
  useEffect(() => {
    api
      .previewPath(settings.music_root, settings.audio_template, {
        media_type: t.settings.previewSample.music,
        platform: "YouTube Music",
        creator: "Jorge Ben Jor",
        playlist: "A Tábua de Esmeralda",
        index: 1,
        title: "O Homem da Gravata Florida",
        track: "O Homem da Gravata Florida",
        id: "yt987654",
        year: "2026",
        month: "11",
        ext: "mp3",
      })
      .then(setAudioPreview);

    api
      .previewPath(settings.video_root, settings.video_template, {
        media_type: t.settings.previewSample.videos,
        platform: "YouTube",
        creator: t.settings.previewSample.channel,
        playlist: t.settings.previewSample.playlist,
        index: 3,
        title: t.settings.previewSample.title,
        track: null,
        id: "dQw4w9WgXcQ",
        year: "2026",
        month: "11",
        ext: "mp4",
      })
      .then(setVideoPreview);
  }, [
    settings.music_root,
    settings.video_root,
    settings.audio_template,
    settings.video_template,
    t,
  ]);

  useEffect(() => {
    if (activeSection === "gamemode") {
      api.listRunningProcesses().then(setRunningProcs);
    }
    if (activeSection === "components" && extractors.length === 0) {
      api.listSupportedSites().then(setExtractors).catch(() => {});
    }
  }, [activeSection]);

  const navItems = [
    { id: "folders", label: t.settings.nav.folders, icon: FolderOpen },
    { id: "received", label: t.phones.section, icon: ReceivedSection.icon },
    { id: "network", label: t.settings.nav.network, icon: Gauge },
    { id: "gamemode", label: t.settings.nav.gamemode, icon: Gamepad2 },
    { id: "accounts", label: t.settings.nav.accounts, icon: KeyRound },
    { id: "presets", label: t.settings.nav.presets, icon: Sliders },
    { id: "appearance", label: t.settings.nav.appearance, icon: Palette },
    { id: "components", label: t.settings.nav.components, icon: Cpu },
    { id: "advanced", label: t.settings.nav.advanced, icon: Terminal },
  ];

  const pickRootFolder = async (key: "music_root" | "video_root") => {
    const dir = await openDialog({
      directory: true,
      multiple: false,
      defaultPath: settings[key],
    });
    if (typeof dir === "string" && dir.trim()) {
      await updateSettings({ [key]: dir });
    }
  };

  return (
    <div
      ref={box}
      style={{
        height: "100%",
        overflowY: "auto",
        padding: "18px 24px 28px",
        position: "relative",
        zIndex: 2,
      }}
    >
      <div className="settings-layout">
        {/* Section Navigation */}
        <nav className="op-panel settings-nav">
          {navItems.map((item) => {
            const Icon = item.icon;
            const active = activeSection === item.id;
            return (
              <button
                key={item.id}
                type="button"
                className="settings-nav-item"
                data-active={active}
                aria-current={active ? "page" : undefined}
                onClick={() => setActiveTab("settings", item.id)}
              >
                <Icon size={15} />
                {item.label}
              </button>
            );
          })}
        </nav>

        {/* Active Section Body */}
        <div className="op-panel settings-body" data-natal-clear="">
          {/* 1. Pastas e organização */}
          {activeSection === "folders" && (
            <>
              <h2 className="font-display settings-title">
                {t.settings.nav.folders}
              </h2>

              <div className="settings-group">
                <span className="settings-label">{t.settings.folders.musicRoot}</span>
                <PathPreview
                  path={settings.music_root}
                  onClick={() => pickRootFolder("music_root")}
                />
              </div>

              <div className="settings-group">
                <span className="settings-label">{t.settings.folders.videoRoot}</span>
                <PathPreview
                  path={settings.video_root}
                  onClick={() => pickRootFolder("video_root")}
                />
              </div>

              <div className="settings-group">
                <span className="settings-label">
                  {t.settings.folders.chips}
                </span>
                <div className="settings-tags">
                  {t.settings.templateTokens.map((tk) => (
                    <Tooltip key={tk.token} content={t.settings.folders.insertToken(tk.token)}>
                      <Chip
                        onClick={() =>
                          updateSettings({
                            video_template: `${settings.video_template}\\${tk.token}`,
                          })
                        }
                      >
                        [{tk.label}]
                      </Chip>
                    </Tooltip>
                  ))}
                </div>
              </div>

              <div className="settings-group">
                <label className="settings-label" htmlFor="settings-audio-template">{t.settings.folders.audioTemplate}</label>
                <input
                  id="settings-audio-template"
                  className="op-input settings-field"
                  data-mono
                  spellCheck={false}
                  value={settings.audio_template}
                  onChange={(e) => updateSettings({ audio_template: e.target.value })}
                />
                <span className="settings-path-preview">
                  {t.settings.folders.preview(audioPreview)}
                </span>
              </div>

              <div className="settings-group">
                <label className="settings-label" htmlFor="settings-video-template">{t.settings.folders.videoTemplate}</label>
                <input
                  id="settings-video-template"
                  className="op-input settings-field"
                  data-mono
                  spellCheck={false}
                  value={settings.video_template}
                  onChange={(e) => updateSettings({ video_template: e.target.value })}
                />
                <span className="settings-path-preview">
                  {t.settings.folders.preview(videoPreview)}
                </span>
              </div>

              <div className="settings-group">
                <span className="settings-label">{t.settings.folders.collision}</span>
                <Segmented<CollisionPolicy>
                  id="collision-policy"
                  value={settings.collision_policy}
                  onChange={(v) => updateSettings({ collision_policy: v })}
                  options={[
                    { value: "keep_both", label: t.settings.folders.keepBoth },
                    { value: "overwrite", label: t.settings.folders.overwrite },
                    { value: "skip", label: t.settings.folders.skip },
                  ]}
                />
              </div>
            </>
          )}

          {/* 2. Rede e banda */}
          {activeSection === "network" && (
            <>
              <h2 className="font-display settings-title">
                {t.settings.nav.network}
              </h2>

              <div className="settings-group">
                <span className="settings-label">{t.settings.network.profile}</span>
                <div className="settings-tags">
                  {(
                    [
                      ["unlimited", t.settings.network.unlimited],
                      ["balanced", t.settings.network.balanced],
                      ["light", t.settings.network.light],
                      ["custom", t.settings.network.custom],
                    ] as [BandwidthProfile, string][]
                  ).map(([prof, lbl]) => (
                    <Chip
                      key={prof}
                      active={settings.bandwidth_profile === prof}
                      onClick={async () => {
                        await api.setLimit(prof, settings.custom_limit_bps);
                        await updateSettings({ bandwidth_profile: prof });
                      }}
                    >
                      {lbl}
                    </Chip>
                  ))}
                </div>
              </div>

              <div className="settings-group" style={settings.bandwidth_profile === "custom" ? undefined : { opacity: 0.45 }}>
                <div className="settings-slider-head">
                  <span className="settings-label">
                    {settings.bandwidth_profile === "custom"
                      ? t.settings.network.customLimit
                      : w("Arraste para usar um limite personalizado", "Drag to set a custom limit", "Arrastra para usar un límite personalizado")}
                  </span>
                  <strong>
                    {formatDualBandwidth(settings.custom_limit_bps, settings.speed_unit)}
                  </strong>
                </div>
                <Slider
                  ariaLabel={t.settings.network.customLimit}
                  min={0}
                  max={100}
                  step={0.5}
                  value={[bpsToLogSlider(settings.custom_limit_bps)]}
                  onValueChange={async ([v]) => {
                    const bps = logSliderToBps(v);
                    await api.setLimit("custom", bps);
                    await updateSettings({
                      bandwidth_profile: "custom",
                      custom_limit_bps: bps,
                    });
                  }}
                />
                <div className="settings-meta">
                  {t.settings.network.peak}{" "}
                  {limiterStats.peak_7d_bps > 0
                    ? formatDualBandwidth(limiterStats.peak_7d_bps, settings.speed_unit)
                    : t.settings.network.notMeasured}
                  {limiterStats.proxy_port
                    ? t.settings.network.proxyActive(limiterStats.proxy_port)
                    : t.settings.network.compatMode}
                </div>
              </div>

              <div className="settings-inline">
                <span className="settings-label">{t.settings.network.unit}</span>
                <Segmented<SpeedUnit>
                  id="speed-unit"
                  value={settings.speed_unit}
                  onChange={(u) => updateSettings({ speed_unit: u })}
                  options={[
                    { value: "bytes_per_sec", label: "MB/s" },
                    { value: "bits_per_sec", label: "Mbps" },
                  ]}
                />
              </div>

              <div className="settings-field-grid">
                <div className="settings-field-cell">
                  <span className="settings-sublabel">{t.settings.network.global}</span>
                  <NumberField
                    label={t.settings.network.global}
                    min={1}
                    max={6}
                    value={settings.global_concurrency}
                    onChange={(n) => {
                      if (n === null) return;
                      api.setConcurrency(n);
                      updateSettings({ global_concurrency: n });
                    }}
                  />
                </div>
                {["youtube", "instagram", "tiktok"].map((host) => (
                  <div key={host} className="settings-field-cell">
                    <span className="settings-sublabel">
                      {t.settings.network.perHost(HOST_NAMES[host] ?? host)}
                    </span>
                    <NumberField
                      label={t.settings.network.perHost(HOST_NAMES[host] ?? host)}
                      min={1}
                      max={4}
                      value={settings.host_concurrency[host] ?? 2}
                      onChange={(n) => {
                        if (n !== null)
                          updateSettings({ host_concurrency: { ...settings.host_concurrency, [host]: n } });
                      }}
                    />
                  </div>
                ))}
              </div>
            </>
          )}

          {activeSection === "received" && <ReceivedSection />}

          {/* 3. Modo jogo */}
          {activeSection === "gamemode" && (
            <>
              <h2 className="font-display settings-title">
                {t.settings.nav.gamemode}
              </h2>
              <p className="settings-text">
                {t.settings.gamemode.introBefore}{" "}
                <code>IDLE_PRIORITY_CLASS</code>{" "}
                {t.settings.gamemode.introAfter}
              </p>

              <div className="settings-inline">
                <span className="settings-label">{t.settings.gamemode.control}</span>
                <Segmented<GameModeOverride>
                  id="gm-override"
                  value={settings.game_mode_override}
                  onChange={async (ovr) => {
                    const st = await api.setGameModeOverride(ovr);
                    setGameMode(st);
                    await updateSettings({ game_mode_override: ovr });
                  }}
                  options={[
                    { value: "auto", label: t.settings.gamemode.auto },
                    { value: "force_on", label: t.settings.gamemode.forceOn },
                    { value: "force_off", label: t.settings.gamemode.forceOff },
                  ]}
                />
                {gameMode.active && (
                  <span style={{ fontSize: "var(--fs-sm)", color: "var(--accent-text)", fontWeight: "var(--fw-strong)" }}>
                    {t.settings.gamemode.activeNow(gameMode.reason || t.settings.gamemode.fallbackReason)}
                  </span>
                )}
              </div>

              <Toggle
                checked={settings.game_mode_auto}
                onChange={(v) => updateSettings({ game_mode_auto: v })}
                label={t.settings.gamemode.autoToggle}
              />

              <div className="settings-group">
                <span className="settings-label">
                  {t.settings.gamemode.exeList}
                </span>
                <div className="settings-tags">
                  {settings.game_exe_list.map((exe) => (
                    <Tooltip key={exe} content={t.settings.gamemode.clickToRemove}>
                      <Chip
                        aria-label={t.settings.gamemode.clickToRemove + " · " + exe}
                        onClick={() =>
                          updateSettings({
                            game_exe_list: settings.game_exe_list.filter((x) => x !== exe),
                          })
                        }
                      >
                        {exe} <X size={12} aria-hidden="true" />
                      </Chip>
                    </Tooltip>
                  ))}
                </div>
                <div className="settings-actions" style={{ flexWrap: "nowrap" }}>
                  <input
                    className="op-input settings-field"
                    data-mono
                    spellCheck={false}
                    aria-label={t.settings.gamemode.exeList}
                    placeholder={forPlatform(t.settings.gamemode.exePlaceholder)}
                    value={newGameExe}
                    onChange={(e) => setNewGameExe(e.target.value)}
                  />
                  <Button
                    variant="secondary"
                    onClick={() => {
                      const clean = newGameExe.trim();
                      if (clean && !settings.game_exe_list.includes(clean)) {
                        updateSettings({
                          game_exe_list: [...settings.game_exe_list, clean],
                        });
                        setNewGameExe("");
                      }
                    }}
                  >
                    {t.settings.gamemode.add}
                  </Button>
                </div>

                {runningProcs.length > 0 && (
                  <div className="settings-group" style={{ marginTop: 4, gap: 6 }}>
                    <span className="settings-meta">
                      {t.settings.gamemode.runningNow}
                    </span>
                    <div className="settings-tags" style={{ maxHeight: 102, overflowY: "auto" }}>
                      {runningProcs
                        .filter(
                          (p) =>
                            !p.toLowerCase().startsWith("svchost") &&
                            !p.toLowerCase().startsWith("system") &&
                            !settings.game_exe_list.includes(p.toLowerCase())
                        )
                        .slice(0, 18)
                        .map((proc) => (
                          <Chip
                            key={proc}
                            onClick={() =>
                              updateSettings({
                                game_exe_list: [...settings.game_exe_list, proc.toLowerCase()],
                              })
                            }
                          >
                            <Plus size={12} aria-hidden="true" />
                            {proc}
                          </Chip>
                        ))}
                    </div>
                  </div>
                )}
              </div>
            </>
          )}

          {/* 4. Contas e cookies */}
          {activeSection === "accounts" && (
            <>
              <h2 className="font-display settings-title">
                {t.settings.accounts.title}
              </h2>

              <div className="settings-alert">
                <AlertCircle size={16} aria-hidden="true" />
                <div>
                  <strong style={{ color: "var(--warn)" }}>{t.settings.accounts.youtubeWarnTitle}</strong>{" "}
                  {forPlatform(t.settings.accounts.youtubeWarnBody)} <strong>Firefox</strong>{" "}
                  {t.settings.accounts.youtubeWarnOr} <code>cookies.txt</code>.
                </div>
              </div>

              <p className="settings-text">
                {forPlatform(t.settings.accounts.cookiesNote)}
              </p>

              {accountMsg && (
                <p className="settings-text" role="status" style={{ color: "var(--accent-text)" }}>{accountMsg}</p>
              )}

              <div className="settings-list">
                {ACCOUNT_PLATFORMS.map((plat) => {
                  const acc = settings.accounts[plat.id];
                  const isWindowOpen = openLoginPlatform === plat.id;
                  return (
                    <div key={plat.id} className="settings-item">
                      <div style={{ display: "flex", alignItems: "center", gap: 12, minWidth: 0 }}>
                        <PlatformIcon slug={plat.slug} color={plat.color} size={18} />
                        <div style={{ minWidth: 0 }}>
                          <div className="settings-item-name">{plat.name}</div>
                          <div className="settings-item-meta">
                            {acc
                              ? t.settings.accounts.connected(
                                  acc.auth_kind === "firefox_browser"
                                    ? "Firefox"
                                    : acc.auth_kind === "imported_cookies_file"
                                    ? t.settings.accounts.importedCount(acc.cookie_count)
                                    : t.settings.accounts.cookieCount(acc.cookie_count)
                                ) +
                                (acc.earliest_expiry_ts
                                  ? t.settings.accounts.expires(formatDate(acc.earliest_expiry_ts * 1000))
                                  : "")
                              : t.settings.accounts.notConnected}
                          </div>
                        </div>
                      </div>

                      <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
                        {plat.id === "youtube" && !acc && (
                          <>
                            <Button
                              size="sm"
                              variant="secondary"
                              onClick={async () => {
                                await api.connectFirefoxCookies("youtube");
                                await loadSettings();
                                setAccountMsg(t.settings.accounts.firefoxConnected);
                              }}
                            >
                              {t.settings.accounts.useFirefox}
                            </Button>
                            <Button
                              size="sm"
                              variant="secondary"
                              onClick={async () => {
                                const f = await openDialog({
                                  multiple: false,
                                  filters: [{ name: t.settings.accounts.netscapeFilter, extensions: ["txt"] }],
                                });
                                if (typeof f === "string") {
                                  await api.importCookiesFile("youtube", f);
                                  await loadSettings();
                                  setAccountMsg(t.settings.accounts.imported);
                                }
                              }}
                            >
                              {t.settings.accounts.importCookies}
                            </Button>
                          </>
                        )}

                        {!acc && !isWindowOpen && (
                          <Button
                            size="sm"
                            variant={plat.id === "youtube" ? "ghost" : "secondary"}
                            onClick={async () => {
                              try {
                                setAccountMsg(null);
                                await api.loginPlatform(plat.id);
                                setOpenLoginPlatform(plat.id);
                                setAccountMsg(t.settings.accounts.windowOpened(plat.name));
                              } catch (e: any) {
                                setAccountMsg(String(e));
                              }
                            }}
                          >
                            {plat.id === "youtube" ? t.settings.accounts.embeddedWindow : t.settings.accounts.signIn}
                          </Button>
                        )}

                        {isWindowOpen && (
                          <Button
                            size="sm"
                            variant="secondary"
                            onClick={async () => {
                              try {
                                await api.finishLoginPlatform(plat.id);
                                setOpenLoginPlatform(null);
                                await loadSettings();
                                setAccountMsg(t.settings.accounts.accountConnected(plat.name));
                              } catch (e: any) {
                                setAccountMsg(String(e));
                              }
                            }}
                          >
                            {t.settings.accounts.finishLogin}
                          </Button>
                        )}

                        {acc && (
                          <Button
                            size="sm"
                            variant="warn"
                            onClick={async () => {
                              await api.logoutPlatform(plat.id);
                              setOpenLoginPlatform(null);
                              await loadSettings();
                            }}
                          >
                            {t.settings.accounts.signOut}
                          </Button>
                        )}
                      </div>
                    </div>
                  );
                })}
              </div>
            </>
          )}

          {/* 5. Padrões e presets */}
          {activeSection === "presets" && (
            <>
              <h2 className="font-display settings-title">
                {t.settings.presets.title}
              </h2>
              <Backup/>
              <div className="settings-list">
                {presets.map((p) => (
                  <div key={p.id} className="settings-item">
                    <div style={{ minWidth: 0, flex: "1 1 240px" }}>
                      <div className="settings-item-name">
                        {p.name}{" "}
                        {p.builtin && (
                          <span className="settings-meta" style={{ fontWeight: "var(--fw-body)" }}>
                            {t.settings.presets.builtin}
                          </span>
                        )}
                      </div>
                      <div className="settings-sublabel">{p.description}</div>
                    </div>
                    {!p.builtin && (
                      <Button
                        size="sm"
                        variant="ghost"
                        onClick={async () => {
                          await api.deleteCustomPreset(p.id);
                          await refreshPresets();
                        }}
                      >
                        <Trash2 size={14} /> {t.settings.presets.delete}
                      </Button>
                    )}
                  </div>
                ))}
              </div>
            </>
          )}

          {/* 6. Aparência */}
          {activeSection === "appearance" && (
            <>
              <h2 className="font-display settings-title">
                {t.settings.appearance.title}
              </h2>

              <div className="theme-grid">
                {(
                  [
                    { id: "sangue", name: t.settings.appearance.themes.sangue, swA: "#FA023E", swB: "#161616" },
                    { id: "papel", name: t.settings.appearance.themes.papel, swA: "#161616", swB: "#F2EEE6" },
                    { id: "acido", name: t.settings.appearance.themes.acido, swA: "#C6FF00", swB: "#121212" },
                    { id: "cobalto", name: t.settings.appearance.themes.cobalto, swA: "#2B4BFF", swB: "#0D0F1A" },
                    { id: "breu", name: t.settings.appearance.themes.breu, swA: "#000000", swB: "#1A1A1A" },
                    { id: "nostalgia", name: t.settings.appearance.themes.nostalgia },
                  ] as { id: ThemeId; name: string; swA?: string; swB?: string }[]
                ).map((th) => {
                  const selected = settings.theme === th.id;
                  return (
                    <SelectableCard
                      key={th.id}
                      className="theme-card"
                      selected={selected}
                      label={th.name}
                      onSelect={() => updateSettings({ theme: th.id })}
                    >
                      <span
                        className={th.swA ? "theme-swatch" : "theme-swatch theme-swatch-nostalgia"}
                        aria-hidden="true"
                        style={th.swA ? { background: `repeating-linear-gradient(-45deg, ${th.swA} 0 10px, ${th.swB} 10px 18px)` } : undefined}
                      />
                      <span className="theme-name">{th.name}</span>
                    </SelectableCard>
                  );
                })}
              </div>

              {settings.theme === "nostalgia" && <NostalgiaSettings />}

              {christmas && (
                <div className="natal-setting">
                  <Toggle
                    checked={settings.christmas_theme !== false}
                    onChange={(v) => updateSettings({ christmas_theme: v })}
                    label={w("Tema de Natal", "Christmas theme", "Tema navideño")}
                  />
                  <small>
                    {w(
                      "Neve que cai e se acumula, luzes, um gorro no logo e um “Feliz Natal” no rodapé. Disponível até 2 de janeiro.",
                      "Snow that falls and piles up, lights, a hat on the logo and a “Merry Christmas” in the status bar. Available until January 2.",
                      "Nieve que cae y se acumula, luces, un gorro en el logo y un “Feliz Navidad” en la barra inferior. Disponible hasta el 2 de enero.",
                    )}
                    {reduceMotion &&
                      " " +
                        w(
                          "Com Reduzir movimento, a neve não cai e as luzes ficam paradas.",
                          "With Reduce motion on, the snow doesn't fall and the lights stay still.",
                          "Con Reducir el movimiento, la nieve no cae y las luces quedan quietas.",
                        )}
                  </small>
                </div>
              )}

              {/* The Op-Art background: Nostalgia has its own. */}
              {settings.theme !== "nostalgia" && (
                <>
                  <div className="settings-group">
                    <div className="settings-slider-head">
                      <span className="settings-label">{t.settings.appearance.intensity}</span>
                      <span>
                        {Math.round((settings.shader_intensity ?? 1) * 100)}%
                      </span>
                    </div>
                    <Slider
                      ariaLabel={t.settings.appearance.intensity}
                      min={0.1}
                      max={1.0}
                      step={0.05}
                      value={[settings.shader_intensity ?? 1.0]}
                      onValueChange={([v]) => updateSettings({ shader_intensity: v })}
                    />
                  </div>

                  <div className="settings-group">
                    <div className="settings-slider-head">
                      <span className="settings-label">{t.settings.appearance.density}</span>
                      <span>
                        {formatDecimal(settings.shader_stripe_density, 2)}×
                      </span>
                    </div>
                    <Slider
                      ariaLabel={t.settings.appearance.density}
                      min={0.7}
                      max={1.4}
                      step={0.05}
                      value={[settings.shader_stripe_density]}
                      onValueChange={([v]) => updateSettings({ shader_stripe_density: v })}
                    />
                  </div>

                  <div className="settings-group">
                    <span className="settings-label">{t.settings.appearance.frameRate}</span>
                    <Segmented<"display" | "60" | "30">
                      id="background-fps"
                      label={t.settings.appearance.frameRate}
                      value={settings.background_fps === 60 ? "60" : settings.background_fps === 30 ? "30" : "display"}
                      onChange={(v) => updateSettings({ background_fps: v === "60" ? 60 : v === "30" ? 30 : null })}
                      disabled={reduceMotion}
                      options={[
                        { value: "display", label: t.settings.appearance.frameRateDisplay },
                        { value: "60", label: t.settings.appearance.frameRate60 },
                        { value: "30", label: t.settings.appearance.frameRate30 },
                      ]}
                    />
                    <span className="settings-meta">
                      {!reduceMotion
                        ? t.settings.appearance.frameRateHelp
                        : settings.reduce_motion
                          ? t.settings.appearance.frameRateStill
                          : t.settings.appearance.frameRateStillSystem}
                    </span>
                  </div>
                </>
              )}

              <Toggle
                checked={settings.reduce_motion}
                onChange={(v) => updateSettings({ reduce_motion: v })}
                label={
                  settings.theme === "nostalgia" && PLATFORM === "windows"
                    ? w("Reduzir movimento (sem animações, visualizador parado)", "Reduce motion (no animations, still visualizer)", "Reducir el movimiento (sin animaciones, visualizador quieto)")
                    : t.settings.appearance.reduceMotion
                }
              />
            </>
          )}

          {/* 7. Componentes */}
          {activeSection === "components" && (
            <>
              <div className="settings-head">
                <h2 className="font-display settings-title">
                  {t.settings.components.title}
                </h2>
                <Button size="sm" variant="secondary" onClick={()=>window.dispatchEvent(new CustomEvent("tools-view",{detail:"news"}))}>
                  {w(...NEWS_TITLE)}
                </Button>
              </div>
              {updateBlocker && (
                <div className="settings-alert" role="alert">
                  <AlertCircle size={16} aria-hidden="true" />
                  <span>{updateBlocker}</span>
                </div>
              )}

              <div className="settings-versions">
                {[
                  { label: "yt-dlp", ver: binsStatus.ytdlp_version },
                  { label: "Deno", ver: binsStatus.deno_version },
                  { label: "FFmpeg + FFprobe", ver: binsStatus.ffmpeg_version },
                ].map((c) => (
                  <div key={c.label} className="settings-version">
                    <span>{c.label}</span>
                    <strong>{c.ver}</strong>
                  </div>
                ))}
              </div>

              <div className="settings-actions">
                <Segmented<string>
                  id="ytdlp-channel"
                  value={settings.ytdlp_channel}
                  onChange={(ch) => updateSettings({ ytdlp_channel: ch })}
                  options={[
                    { value: "stable", label: t.settings.components.stable },
                    { value: "nightly", label: t.settings.components.nightly },
                  ]}
                />
                <Button
                  variant="primary"
                  disabled={updatingYtdlp}
                  onClick={async () => {
                    setUpdatingYtdlp(true);
                    try {
                      await api.updateYtdlp(settings.ytdlp_channel);
                      setBinsStatus(await api.getBinsStatus());
                    } finally {
                      setUpdatingYtdlp(false);
                    }
                  }}
                >
                  <RefreshCw size={14} aria-hidden="true" />
                  <StableLabel
                    options={[t.settings.components.update, t.settings.components.updating]}
                    value={updatingYtdlp ? t.settings.components.updating : t.settings.components.update}
                  />
                </Button>

                {binsStatus.ytdlp_previous_version && (
                  <Button
                    variant="secondary"
                    onClick={async () => {
                      await api.rollbackYtdlp();
                      setBinsStatus(await api.getBinsStatus());
                    }}
                  >
                    <RotateCcw size={14} aria-hidden="true" />
                    {t.settings.components.rollback(binsStatus.ytdlp_previous_version)}
                  </Button>
                )}

                <Button
                  variant="secondary"
                  disabled={testing}
                  onClick={runDiagnostic}
                >
                  {t.settings.components.test}
                </Button>
              </div>

              {diagOutput && (
                <pre aria-live="polite" id="diagnostic-output" className="settings-pre selectable">
                  {diagOutput}
                </pre>
              )}

              {/* Detected GPU Encoders & FFmpeg Filters: what was found, not buttons. */}
              <div className="settings-group">
                <span className="settings-label">
                  {t.settings.components.gpuEncoders}
                </span>
                <div className="settings-tags">
                  {/* The test runs in the background after start; bins:status brings the result. */}
                  {binsStatus.capabilities.gpu_checked === false ? (
                    <span className="settings-sublabel" role="status">
                      {w("Verificando a GPU…", "Checking the GPU…", "Comprobando la GPU…")}
                    </span>
                  ) : binsStatus.capabilities.hw_encoders.length > 0 ? (
                    binsStatus.capabilities.hw_encoders.map((enc) => (
                      <span key={enc} className="settings-tag font-mono-num">
                        {enc}
                      </span>
                    ))
                  ) : (
                    <span className="settings-sublabel">
                      {t.settings.components.noGpu}
                    </span>
                  )}
                </div>
              </div>

              <div className="settings-group">
                <span className="settings-label">
                  {t.settings.components.filters}
                </span>
                <div className="settings-tags">
                  {[
                    [t.settings.components.filterNames.soxr, binsStatus.capabilities.has_soxr],
                    [t.settings.components.filterNames.loudnorm, binsStatus.capabilities.has_loudnorm],
                    [t.settings.components.filterNames.rubberband, binsStatus.capabilities.has_rubberband],
                    [t.settings.components.filterNames.libass, binsStatus.capabilities.has_libass],
                    [t.settings.components.filterNames.whisper, binsStatus.capabilities.has_whisper],
                    [t.settings.components.filterNames.palettegen, binsStatus.capabilities.has_palettegen],
                  ].map(([name, ok]) => (
                    <span key={String(name)} className="settings-tag" data-off={ok ? undefined : ""}>
                      {String(name)}
                    </span>
                  ))}
                </div>
              </div>

              <Maintenance/>

              {/* Searchable Supported Sites (`yt-dlp --list-extractors`) */}
              <div className="settings-group">
                <label className="settings-label" htmlFor="settings-sites">
                  {t.settings.components.sites(extractors.length)}
                </label>
                <input
                  id="settings-sites"
                  className="op-input settings-field"
                  spellCheck={false}
                  placeholder={t.settings.components.sitesPlaceholder}
                  value={extractorSearch}
                  onChange={(e) => setExtractorSearch(e.target.value)}
                />
                <div className="settings-sites">
                  {extractors
                    .filter((e) =>
                      e.toLowerCase().includes(extractorSearch.trim().toLowerCase())
                    )
                    .slice(0, 120)
                    .map((ex) => (
                      <span key={ex}>{ex}</span>
                    ))}
                </div>
              </div>
            </>
          )}

          {/* 8. Avançado */}
          {activeSection === "advanced" && (
            <>
              <h2 className="font-display settings-title">
                {t.settings.advanced.title}
              </h2>

              <div className="settings-group">
                <label className="settings-label" htmlFor="settings-extra-args">
                  {t.settings.advanced.extraArgs}
                </label>
                <input
                  id="settings-extra-args"
                  className="op-input settings-field"
                  data-mono
                  spellCheck={false}
                  aria-invalid={!!argsIssue || undefined}
                  aria-describedby="extra-args-status"
                  placeholder={t.settings.advanced.extraArgsPlaceholder}
                  value={extraArgsText}
                  onChange={(e) => setExtraArgsText(e.target.value)}
                  onBlur={() => {
                    // The queue's own parser splits quotes and refuses blocked options.
                    void api
                      .parseExtraArgs(extraArgsText)
                      .then((args) => updateSettings({ global_extra_ytdlp_args: args }))
                      .catch(() => {});
                  }}
                />
                <span className="settings-meta">
                  {t.settings.advanced.blockedBefore}
                  <code>--exec</code>,{" "}
                  <code>-o</code>,{" "}
                  <code>--proxy</code>
                  {t.settings.advanced.blockedAfter}
                </span>
                <small id="extra-args-status" role="status" className={argsIssue ? "settings-field-error" : "settings-field-note"}>
                  {argsIssue ||
                    (argsCount === 1
                      ? w("1 argumento válido.", "1 valid argument.", "1 argumento válido.")
                      : argsCount
                        ? w(`${argsCount} argumentos válidos.`, `${argsCount} valid arguments.`, `${argsCount} argumentos válidos.`)
                        : "")}
                </small>
                {argsIssue && (
                  <div>
                    <Button size="sm" variant="secondary" onClick={() => setExtraArgsText(quoteArgs(settings.global_extra_ytdlp_args))}>
                      {w("Voltar ao que está salvo", "Restore saved arguments", "Volver a lo guardado")}
                    </Button>
                  </div>
                )}
              </div>

              <div className="settings-actions">
                <Button variant="secondary" onClick={() => api.openDataFolder("roaming")}>
                  <FolderOpen size={14} aria-hidden="true" /> {t.settings.advanced.openConfig(CONFIG_DIR)}
                </Button>
                <Button variant="secondary" onClick={() => api.openDataFolder("local")}>
                  <FolderOpen size={14} aria-hidden="true" /> {t.settings.advanced.openLocal(LOCAL_DIR)}
                </Button>
              </div>
            </>
          )}
        </div>
      </div>
    </div>
  );
};
