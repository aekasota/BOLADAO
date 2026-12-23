import React, { useEffect, useState } from "react";
import {
  Bell,
  Scissors,
  Search,
  Palette,
  Gamepad2,
  Wrench,
  RefreshCw,
  Command,
  Clock3,
  Download,
  FileAudio,
  FileVideo,
  FolderOpen,
  Library,
  Pause,
  Play,
  Rss,
  Settings,
  Smartphone,
  X,
  ListMusic,
  ArrowLeft,
  Star,
  Archive,
} from "../ui/icons";
import * as Dialog from "@radix-ui/react-dialog";
import { invoke } from "@tauri-apps/api/core";
import { open, save } from "@tauri-apps/plugin-dialog";
import { api, MediaMode } from "../lib/ipc";
import { useQueueStore } from "../stores/queueStore";
import { useAppStore } from "../stores/appStore";
import { rootFor, useSettingsStore } from "../stores/settingsStore";
import { chosenPhone, connectedPhones, onlyPhone, phoneBySession, rememberPhone, useMobile } from "../stores/mobileStore";
import { moveInList } from "./MobileChip";
import { useT } from "../i18n";
import { launchStudio } from "../features/studio/launch";
import { useWords } from "../i18n/words";
import { PowerChoices, PowerNotice } from "../features/queue/Power";
import { Agenda, Following, useChecks } from "../features/queue/Planning";
import { NotificationChip } from "./NotificationChip";
import { AppVersions, newsDue, newsMoment } from "./notifications";
import { getVersion } from "@tauri-apps/api/app";
import { Button, Chip, Disclosure, Toggle, Tooltip, TooltipKey } from "../ui/Primitives";
import { chord, conflict, defaults, fixedCommand, ids, keyLabel, useShortcuts } from "./shortcuts";
import { PLATFORM } from "../lib/platform";
import { openPhonePanel } from "./phonePanel";
import { NEWS_2_0_0, NEWS_2_1_0, NEWS_BEFORE, NEWS_TITLE, NEWS_VERSION, NewsAction, NewsItem } from "./news";
import { christmasAvailable } from "../theme/natal/availability";
import "./tools.css";

const favorite = (mode: string) => "boladao.favorite." + mode;
function ShortcutSettings() {
  const w = useWords(),
    { keys, save } = useShortcuts();
  const [warning, set] = useState("");
  const labels = {
    menu: w("Comandos", "Commands", "Comandos"),
    studio: w("Oficina", "Workshop", "Taller"),
    paste: w("Colar e baixar", "Paste and download", "Pegar y descargar"),
    audio: w("Áudio", "Audio", "Audio"),
    video: w("Vídeo", "Video", "Video"),
    phone: w("Celular", "Phone", "Teléfono"),
  };
  return (
    <Disclosure className="shortcut-settings" summary={w("Atalhos da janela", "Window shortcuts", "Atajos de la ventana")}>
      <p>
        {w(
          `Clique no campo e pressione ${keyLabel("Ctrl Shift", PLATFORM)} ou ${keyLabel("Ctrl Alt", PLATFORM)} e uma letra.`,
          `Click a field and press ${keyLabel("Ctrl Shift", PLATFORM)} or ${keyLabel("Ctrl Alt", PLATFORM)} with a letter.`,
          `Haz clic en un campo y usa ${keyLabel("Ctrl Shift", PLATFORM)} o ${keyLabel("Ctrl Alt", PLATFORM)} con una letra.`,
        )}
      </p>
      {ids.map((id) => (
        <label key={id}>
          {labels[id]}
          <input
            readOnly
            spellCheck={false}
            className="op-input font-mono-num"
            data-bind={id}
            value={keyLabel(keys[id], PLATFORM)}
            onKeyDown={(e) => {
              if (e.key === "Tab" || e.key === "Escape" || e.nativeEvent.isComposing) return;
              e.preventDefault();
              if (e.repeat || ["Control", "Shift", "Alt", "Meta"].includes(e.key)) return;
              const next = chord(e.nativeEvent);
              if (conflict(keys, id, next))
                return set(
                  w(
                    "Combinação reservada ou em uso. Escolha outra.",
                    "Reserved or already in use. Choose another.",
                    "Combinación reservada o en uso. Elige otra.",
                  ),
                );
              save({ ...keys, [id]: next });
              set("");
            }}
          />
        </label>
      ))}
      <div role="status">{warning}</div>
      <Button
        size="sm"
        onClick={() => {
          save(defaults);
          set("");
        }}
      >
        {w("Restaurar atalhos", "Reset shortcuts", "Restablecer atajos")}
      </Button>
    </Disclosure>
  );
}
function diffLabel(field:string,w:ReturnType<typeof useWords>){
  const keys=["theme","reduce_motion","intensity","density","speed_unit","language","concurrency","game_concurrency","cache_mb","bands","mode","max_height","audio_format","video_profile","workshop"];
  return w("Tema|Movimento reduzido|Intensidade|Densidade|Unidade de velocidade|Idioma|Tarefas simultâneas|Modo Jogo|Cache · MB|Faixas de banda|Modo|Altura máxima|Áudio|Vídeo|Oficina",
    "Theme|Reduced motion|Intensity|Density|Speed unit|Language|Concurrent jobs|Game Mode|Cache · MB|Bandwidth periods|Mode|Max height|Audio|Video|Workshop",
    "Tema|Movimiento reducido|Intensidad|Densidad|Unidad de velocidad|Idioma|Tareas simultáneas|Modo Juego|Caché · MB|Franjas de ancho de banda|Modo|Altura máxima|Audio|Video|Taller").split("|")[keys.indexOf(field)]??field.replaceAll("_"," ");
}
function diffValue(value:unknown,w:ReturnType<typeof useWords>):string{
  if(value==null)return "—";
  if(typeof value==="boolean")return value?w("Sim","Yes","Sí"):w("Não","No","No");
  if(Array.isArray(value))return value.map(v=>diffValue(v,w)).join(" · ")||"—";
  if(typeof value==="object")return Object.entries(value).filter(([,v])=>v!=null).map(([k,v])=>diffLabel(k,w)+" "+diffValue(v,w)).join(" · ")||"—";
  return String(value);
}
export function Backup() {
  const w = useWords(),
    store = useSettingsStore(),
    [msg, set] = useState("");
  type Review = {
    path: string;
    hash: string;
    names: string[];
    theme: string;
    motion: boolean;
    baseline:string;
    compatible:string[];
    changes:{key:string;name?:string;before:unknown;after:unknown;replace:boolean;details?:{field:string;before:unknown;after:unknown}[]}[];
    repeated: number;
    existing: number;
  };
  const [preserveLinks,preserve]=useState(true);
  const [review, setReview] = useState<Review>(),
    [busy, lock] = useState(false);
  const apply = async (replace: boolean) => {
    if (!review || busy) return;
    lock(true);
    try {
      const n = await invoke<number>("portable_settings", {
        import: true,
        path: review.path,
        expected: review.hash,
        baseline:review.baseline,
        preserveLinks,
        replace,
      });
      await store.loadSettings();
      set(w("Restaurado", "Restored", "Restaurado") + " · " + n + " presets");
    } catch {
      set(
        w(
          "Confira o arquivo e o espaço disponível.",
          "Check the file and disk space.",
          "Revisa el archivo y el espacio disponible.",
        ),
      );
    } finally {
      setReview(undefined);
      lock(false);
    }
  };
  const transact = async (restore: boolean) => {
    setReview(undefined);
    set("");
    const filters = [{ name: "JSON", extensions: ["json"] }];
    const path = restore ? await open({ filters }) : await save({ filters, defaultPath: "Boladao.json" });
    if (!path) return;
    try {
      if (restore) {
        const data = await invoke<Omit<Review, "path">>("inspect_backup", { path });
        setReview({ ...data, path });
        return;
      }
      const count = await invoke<number>("portable_settings", { path, import: false });
      set(w("Concluído", "Done", "Listo") + " · " + count + " presets");
    } catch {
      set(
        w(
          "Confira o JSON ou escolha um nome novo.",
          "Check the JSON or choose a new name.",
          "Revisa el JSON o elige otro nombre.",
        ),
      );
    }
  };
  return (
    <div className="tools-row">
      <p>
        {w(
          "Tema, movimento e presets pessoais. Nomes repetidos são mantidos. Sem contas, caminhos ou argumentos extras.",
          "Theme, motion and custom presets. Existing names are kept. No accounts, paths or extra arguments.",
          "Tema, movimiento y presets personales. Se conservan nombres repetidos. Sin cuentas, rutas ni argumentos extra.",
        )}
      </p>
      <div className="st-line">
        <Button variant="secondary" size="sm" onClick={() => transact(false)}>
          {w("Exportar", "Export", "Exportar")}
        </Button>
        <Button variant="secondary" size="sm" onClick={() => transact(true)}>
          {w("Restaurar", "Restore", "Restaurar")}
        </Button>
        <small role="status">{msg}</small>
      </div>
      {review && (
        <div className="tools-row">
          <b>{w("Revisar backup", "Review backup", "Revisar copia")}</b>
          <small>{w("Usa as pastas e os padrões de nome deste computador. Inclui aparência e unidade de velocidade, se disponíveis. Não importa contas, regras de energia ou argumentos extras.",
            "Uses this computer’s folders and naming templates. Includes appearance and speed units when available. Excludes accounts, power rules and extra arguments.",
            "Usa las carpetas y los patrones de nombre de este equipo. Incluye apariencia y unidad de velocidad si están disponibles. Excluye cuentas, energía y argumentos extra.")}</small>
          <span>
            {review.theme} ·{" "}
            {review.motion
              ? w("Movimento reduzido", "Reduced motion", "Movimiento reducido")
              : w("Movimento normal", "Normal motion", "Movimiento normal")}
          </span>
          <span>
            <small>{w("Substituir também restaura idioma, downloads simultâneos, cache e faixas de banda, se disponíveis.","Replace also restores language, simultaneous downloads, cache and bandwidth periods when included.","Reemplazar también restaura idioma, descargas simultáneas, caché y franjas de ancho de banda si están disponibles.")}</small>{" "}
            {review.names.length} presets · {review.repeated} {w("repetidos", "duplicates", "repetidos")}
          </span>
          <Disclosure className="backup-diff" summary={<>{w("Conferir mudanças","Review changes","Revisar cambios")} · {review.changes.length}</>}>
            {review.changes.map((c,i)=><div key={i}>
              <b>{c.name||diffLabel(c.key,w)}</b>
              <small>{diffValue(c.before,w)} → {diffValue(c.after,w)}</small>
              {c.replace&&<small>{w("Só ao substituir","Replace only","Solo al reemplazar")}</small>}
              {c.details?.length?<Disclosure summary={<>{w("Opções","Options","Opciones")} · {c.details.length}</>}>
                {c.details.map(d=><small key={d.field}>{diffLabel(d.field,w)} · {diffValue(d.before,w)} → {diffValue(d.after,w)}</small>)}
              </Disclosure>:null}
            </div>)}
          </Disclosure>
          {!!review.compatible.length&&<>
            <Toggle checked={preserveLinks} onChange={preserve} label={w("Manter vínculos ao substituir","Keep links on replace","Conservar vínculos al reemplazar")}/>
            <small>{w("Favoritos e acompanhamentos com mesmo nome e modo. Os acompanhamentos mantêm o preset salvo.","Favorites and followed sources with matching name and mode. Followed sources keep their saved settings.","Favoritos y seguimientos con el mismo nombre y modo. Se conserva la configuración del seguimiento.")} {review.compatible.join(" · ")}</small>
          </>}
          {!!review.names.length && (
            <small style={{ maxHeight: 80, overflow: "auto", overflowWrap: "anywhere" }}>
              {review.names.join(" · ")}
            </small>
          )}
          <small>
            {w(
              "Mesclar preserva os existentes. Substituir remove os presets pessoais atuais. Antes da mudança, o app salva uma cópia local em backups.",
              "Merge keeps existing presets. Replace removes current personal presets. A local copy is saved in backups first.",
              "Combinar conserva los existentes. Reemplazar elimina tus presets actuales. Se guarda una copia local en backups.",
            )}
          </small>
          <div className="st-line">
            <Button size="sm" disabled={busy} onClick={() => apply(false)}>
              {w("Mesclar", "Merge", "Combinar")}
            </Button>
            <Button size="sm" disabled={busy} variant="warn" onClick={() => apply(true)}>
              {w("Substituir", "Replace", "Reemplazar")} · {review.existing}
            </Button>
            <Button size="sm" disabled={busy} onClick={() => setReview(undefined)}>
              {w("Cancelar", "Cancel", "Cancelar")}
            </Button>
          </div>
        </div>
      )}
      <ShortcutSettings />
      <b>{w("Favoritos dos atalhos", "Shortcut favorites", "Favoritos de los atajos")}</b>
      {(["audio", "video"] as const).map((mode) => (
        <Favorites key={mode} mode={mode} />
      ))}
    </div>
  );
}
function Favorites({ mode,chosen }: { mode: MediaMode;chosen?:()=>void }) {
  const list = useSettingsStore((s) => s.presets).filter((p) => p.spec.mode === mode);
  const [id, set] = useState(localStorage.getItem(favorite(mode)));
  return (
    <div className="tools-chips">
      {list.map((p) => (
        <Chip
          key={p.id}
          active={id === p.id}
          aria-pressed={id === p.id}
          onClick={() => {
            localStorage.setItem(favorite(mode), p.id);
            set(p.id);chosen?.();
          }}
        >
          {p.name}
        </Chip>
      ))}
    </div>
  );
}
const clean = (s: string) => s.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();
export function Tools({ update }: { update?: string }) {
  useChecks();
  const keys = useShortcuts((s) => s.keys);
  const w = useWords(),
    t = useT(),
    [view, show] = useState(""),
    [query, search] = useState(""),
    [index, select] = useState(0),
    [msg, report] = useState("");
  const phones = useMobile(connectedPhones);
  const [news, unseen] = useState(false);
  const initialized = useQueueStore(s=>s.initialized);
  useEffect(() => {
    if (!initialized) return;
    let alive = true;
    let timer: ReturnType<typeof setTimeout>|undefined;
    const store = (key: string, value: string) => {
      try {
        localStorage.setItem(key, value);
      } catch {
        /* Without storage the news simply shows again next time. */
      }
    };
    // The backend knows the version that ran before, including 1.3.0, which kept nothing in
    // localStorage. The local mark is only a fallback for a backend without the command.
    const versions = invoke<AppVersions>("app_versions").catch(async () => ({
      current: await getVersion(),
      previous: localStorage.getItem("boladao.news.healthy"),
      first_run: false,
    }));
    void versions
      .then((v) => {
        if (!alive) return;
        const due = newsDue(
          v,
          localStorage.getItem("boladao.news.seen"),
          localStorage.getItem("boladao.news.pending"),
          NEWS_VERSION,
        );
        if (due) store("boladao.news.pending", NEWS_VERSION);
        store("boladao.news.healthy", v.current);
        unseen(due);
        if (!due) return;
        const started = Date.now();
        const wait = () => {
          if (!alive) return;
          const moment = newsMoment(
            {
              hidden: document.hidden,
              dialog: !!document.querySelector("[role=dialog]"),
              busy:
                !!useMobile.getState().url ||
                useQueueStore.getState().jobs.some((j) => !["done", "failed", "canceled"].includes(j.state)),
            },
            Date.now() - started,
          );
          if (moment === "wait") timer = setTimeout(wait, 30000);
          else if (moment === "show" && localStorage.getItem("boladao.news.seen") !== NEWS_VERSION) show("news");
        };
        timer=setTimeout(wait, 4000);
      })
      .catch(() => {});
    return () => {
      alive = false;
      clearTimeout(timer);
    };
  }, [initialized]);
  const go = useAppStore((s) => s.setActiveTab);
  // Always to an explicit phone: the only one connected, the one picked last (while connected) or
  // the one picked now in the "phone" view. Without anything to send, the Phones panel opens.
  const phone = async (picked?: string) => {
    const status = useMobile.getState();
    const target = phoneBySession(status, picked) ?? onlyPhone(status) ?? chosenPhone(status);
    const tab = useAppStore.getState().activeTab;
    const { selectedIds, jobs } = useQueueStore.getState();
    const selected = jobs.filter((j) => selectedIds.includes(j.id) && j.state === "done");
    const sendable = tab === "queue" ? selected.length > 0 : tab === "download" || tab === "library";
    if (!target && sendable && connectedPhones(status).length > 1) {
      show("phone");
      return;
    }
    const device = target?.device;
    if (device && tab === "queue" && selected.length) {
      for (const j of selected) await api.mobile("share", { id: j.id, device });
    }
    if (device && !window.dispatchEvent(new CustomEvent("send-to-phone",{detail:device,cancelable:true}))) return;
    openPhonePanel();
  };
  const pickPhone = (device: string) => {
    rememberPhone(device);
    show("");
    void phone(device).catch(() => {
      report(w("Não foi possível enviar. Confira a conexão com o celular.", "Couldn't send. Check the phone connection.", "No se pudo enviar. Revisa la conexión con el teléfono."));
      show("menu");
    });
  };
  const [quick,setQuick]=useState<{mode:MediaMode;urls:string[]}>();
  const blocked=(id:string)=>{
    const rows=useQueueStore.getState().jobs;
    if(id==="pause"&&!rows.some(j=>!["paused","failed","canceled","done"].includes(j.state)))return w("Sem tarefas ativas","No active jobs","Sin tareas activas");
    if(id==="resume"&&!rows.some(j=>j.state==="paused"))return w("Sem pausas","Nothing paused","Sin pausas");
    if(id==="folder"&&!useSettingsStore.getState().settings.video_root)return w("Defina a pasta","Choose a folder","Elige una carpeta");
    return "";
  };
  const paste = async (mode?: MediaMode, supplied?:string[]) => {
    const urls = supplied??await api.extractUrls(await navigator.clipboard.readText());
    if (!urls.length) throw Error("empty");
    const cls = await api.classifyUrl(urls[0]);
    const m = mode || cls.default_mode;
    const list = useSettingsStore.getState().presets.filter((p) => p.spec.mode === m);
    const preset = list.find((p) => p.id === localStorage.getItem(favorite(m)));
    if(urls.length===1&&!preset&&list.length&&!cls.is_drm&&!cls.has_video_and_playlist&&!["playlist","channel","live"].includes(cls.kind)){
      setQuick({mode:m,urls});show("favorite");return;
    }
    if (
      urls.length === 1 &&
      preset &&
      !cls.is_drm &&
      !cls.has_video_and_playlist &&
      !["playlist", "channel", "live"].includes(cls.kind)
    ) {
      const media=await api.probe(urls[0]).catch(()=>null);
      if(!media||media.is_playlist||media.is_live||media.is_upcoming||(m==="audio"&&!media.best_audio_acodec)||(m==="video"&&!media.video_resolutions.length)){
        go("download");useAppStore.getState().setPendingUrlToLoad(urls[0]);return;
      }
      const result = await api.enqueue({
        title:media.title,duration_s:media.duration_s,channel_or_artist:media.channel_or_artist,
        url: urls[0],
        spec: { ...preset.spec, output_root: rootFor(useSettingsStore.getState().settings, m, cls.platform_id) },
        high_priority: false,
        force_duplicate: false,
      });
      if (result.status === "enqueued") {
        go("queue");
        return;
      }
    }
    go("download");
    useAppStore.getState().setPendingUrlToLoad(urls.join("\n"));
  };
  useEffect(()=>{if(view!=="favorite")setQuick(undefined)},[view]);
  const screens: Record<string, string> = {
    phone: t.phones.which,
    favorite:w("Escolher favorito","Choose favorite","Elegir favorito"),
    menu: w("Comandos", "Commands", "Comandos"),
    sources: w("Acompanhamentos", "Following", "Seguimiento"),
    time: w("Agenda", "Schedule", "Horario"),
    alerts: w("Avisos", "Notifications", "Avisos"),
    backup: w("Backup e favoritos", "Backup and favorites", "Copia y favoritos"),
    news: w(...NEWS_TITLE),
  };
  const themes = ["sangue", "papel", "acido", "cobalto", "breu", "nostalgia"] as const;
  const aliases: Record<string, string> = {
    studio: "converter convertir convert audio video arquivos cortar recortar archivo files",
    sources: "seguir playlist acompanhar canal channel follow inscrições",
    backup: "atalhos favoritos shortcuts presets importar restaurar",
    time: "horário programar limite banda energia suspender desligar timer agenda",
    news: "novidades novedades release versão whats new",
    phone: "celular telefone móvil enviar send conexão parear conectar qr",
    alerts: "avisos notificações notificaciones sino notification bell",
    components: "atualizar motores verificar yt-dlp deno ffmpeg update whisper",
    find: "search procurar buscar pesquisa biblioteca library",
  };
  const commands = [
    { id: "download", label: t.app.tabs.download, icon: Download, key: "Ctrl 1", run: () => go("download") },
    { id: "queue", label: t.app.tabs.queue, icon: ListMusic, key: "Ctrl 2", run: () => go("queue") },
    { id: "library", label: t.app.tabs.library, icon: Library, key: "Ctrl 3", run: () => go("library") },
    { id: "settings", label: t.app.tabs.settings, icon: Settings, key: "Ctrl ,", run: () => go("settings") },
    {
      id: "studio",
      label: w("Oficina · Abrir arquivos", "Workshop · Open files", "Taller · Abrir archivos"),
      icon: FolderOpen,
      key: keys.studio,
      run: () => launchStudio(),
    },
    {
      id: "paste",
      label: w("Colar e baixar", "Paste and download", "Pegar y descargar"),
      icon: Download,
      key: keys.paste,
      run: () => paste(),
    },
    {
      id: "audio",
      label: w("Baixar áudio", "Download audio", "Descargar audio"),
      icon: FileAudio,
      key: keys.audio,
      run: () => paste("audio"),
    },
    {
      id: "video",
      label: w("Baixar vídeo", "Download video", "Descargar video"),
      icon: FileVideo,
      key: keys.video,
      run: () => paste("video"),
    },
    { id: "phone", label: w("Celulares", "Phones", "Teléfonos"), icon: Smartphone, key: keys.phone, run: phone },
    { id: "pause", label: t.queue.pauseAll, icon: Pause, key: "Ctrl Shift P", run: api.pauseAll },
    { id: "resume", label: t.queue.resumeAll, icon: Play, key: "", run: api.resumeAll },
    {
      id: "find",
      label: w("Pesquisar na Biblioteca", "Search the Library", "Buscar en la Biblioteca"),
      icon: Search,
      key: "",
      run: () => {
        go("library");
        let tries = 0;
        const focus = () => {
          const e = document.getElementById("library-query");
          if (e) e.focus();
          else if (++tries < 35 && useAppStore.getState().activeTab === "library")
            requestAnimationFrame(focus);
        };
        requestAnimationFrame(focus);
      },
    },
    {
      id: "edit",
      label: w("Editar trechos", "Edit clips", "Editar cortes"),
      icon: Scissors,
      key: "",
      run: () => {
        const q = useQueueStore.getState();
        const paths = q.jobs
          .filter((j) => q.selectedIds.includes(j.id) && j.state === "done")
          .map((j) => j.outputs[0])
          .filter(Boolean);
        launchStudio(useAppStore.getState().activeTab === "queue" && paths.length ? paths : undefined);
      },
    },
    {
      id: "folder",
      label: w("Abrir pasta de vídeos", "Open videos folder", "Abrir carpeta de videos"),
      icon: FolderOpen,
      key: "",
      run: () => api.revealInExplorer(useSettingsStore.getState().settings.video_root),
    },
    {
      id: "theme",
      label: w("Alternar tema", "Switch theme", "Cambiar tema"),
      icon: Palette,
      key: "",
      run: () => {
        const s = useSettingsStore.getState();
        return s.updateSettings({ theme: themes[(themes.indexOf(s.settings.theme) + 1) % themes.length] });
      },
    },
    {
      id: "game",
      label: w("Configurar Modo Jogo", "Game Mode settings", "Configurar Modo Juego"),
      icon: Gamepad2,
      key: "",
      run: () => go("settings", "gamemode"),
    },
    {
      id: "components",
      label: w("Verificar e atualizar motores", "Check and update engines", "Revisar y actualizar motores"),
      icon: RefreshCw,
      key: "",
      run: () => go("settings", "components"),
    },
    {
      id: "diagnostic",
      label: w("Executar diagnóstico", "Run diagnostics", "Ejecutar diagnóstico"),
      icon: Wrench,
      key: "",
      run: async () => {
        useAppStore.setState({
          activeTab: "settings",
          settingsSection: "components",
          pendingDiagnostic: true,
        });
      },
    },
    ...Object.entries({ sources: Rss, time: Clock3, alerts: Bell, backup: Archive, news: Star }).map(
      ([id, icon]) => ({
        id,
        icon,
        label: screens[id],
        key: "",
        run: () =>
          id === "alerts" ? setTimeout(() => window.dispatchEvent(new Event("notices-open")), 60) : show(id),
      }),
    ),
  ];
  const rows = commands.filter((c) =>
    clean(c.label + " " + c.id + " " + c.key + " " + (aliases[c.id] || "")).includes(clean(query)),
  );
  const execute = async (c: (typeof commands)[number]) => {
    if (!c) return;
    if(blocked(c.id)){report(blocked(c.id));show("menu");return}
    show("");
    search("");
    select(0);
    report("");
    try {
      await c.run();
    } catch {
      report(
        w(
          "Não foi possível concluir. Confira o link ou a conexão.",
          "Couldn't finish. Check the link or the connection.",
          "No se pudo completar. Revisa el enlace o la conexión.",
        ),
      );
      show("menu");
    }
  };
  // Each news item runs what already exists in this menu.
  const runNews = (run: NewsAction) => {
    if ("screen" in run) return show(run.screen);
    if ("settings" in run) {
      show("");
      return go("settings", run.settings);
    }
    if (run.command === "phone") {
      show("");
      setTimeout(() => openPhonePanel(), 50);
      return;
    }
    const c = commands.find((cmd) => cmd.id === run.command);
    if (c) void execute(c);
  };
  const newsRow = (item: NewsItem) => (
    <div className="news-item" key={item.id}>
      <div>
        <b>{w(...item.title)}</b>
        <p>{w(...item.body)}</p>
      </div>
      <Button size="sm" variant="secondary" onClick={() => runNews(item.run)}>
        {w(...item.action)}
      </Button>
    </div>
  );
  useEffect(() => {
    const openView = (e: Event) => {
      const id = (e as CustomEvent<string>).detail;
      if (id !== "alerts" && Object.hasOwn(screens, id)) show(id);
    };
    const handle = (e: KeyboardEvent) => {
      if (
        e.isComposing ||
        e.defaultPrevented ||
        e.repeat ||
        e.getModifierState("AltGraph") ||
        !(e.ctrlKey || e.metaKey)
      )
        return;
      if (document.querySelector('[role="dialog"]')) return;
      const target = e.target as HTMLElement | null;
      if (target?.closest("[data-bind]")) return;
      const combo = chord(e);
      const fixed=fixedCommand(e);
      const id = fixed??ids.find((key) => keys[key] === combo);
      if (!id) return;
      if (id === "menu") {
        if (target?.closest("input,textarea,[contenteditable=true]") && combo !== "Ctrl K") return;
        e.preventDefault();
        show("menu");
        return;
      }
      if (!fixed && target?.closest("input,textarea,video,audio,select,[contenteditable=true]")) return;
      const c = commands.find((cmd) => cmd.id === id);
      if (c) {
        e.preventDefault();
        e.stopImmediatePropagation();
        void execute(c);
      }
    };
    window.addEventListener("tools-view", openView);
    window.addEventListener("keydown", handle, true);
    return () => {
      window.removeEventListener("tools-view", openView);
      window.removeEventListener("keydown", handle, true);
    };
  });
  useEffect(() => {
    select(0);
    search("");
    if (view === "news") {
      try {
        localStorage.setItem("boladao.news.seen", NEWS_VERSION);
        localStorage.removeItem("boladao.news.pending");
      } catch {
        /* Without storage the news simply shows again next time. */
      }
      unseen(false);
    }
  }, [view]);
  useEffect(() => {
    document.getElementById("tool-active")?.scrollIntoView({ block: "nearest" });
  }, [index]);
  return (
    <>
      <PowerNotice />
      <Tooltip content={<>{screens.menu}<TooltipKey>{keyLabel(keys.menu, PLATFORM)}</TooltipKey></>}>
        <button
          className="status-chip status-chip-icon"
          aria-label={screens.menu + (news ? " · " + screens.news : "")}
          aria-keyshortcuts={keys.menu.replace("Ctrl", PLATFORM === "macos" ? "Meta" : "Control").replaceAll(" ", "+")}
          onClick={() => show("menu")}
        >
          <Command size={14} />
          {news && <span className="status-chip-mark" />}
        </button>
      </Tooltip>
      <NotificationChip update={update} following={() => show("sources")} />
      <Dialog.Root
        open={!!view}
        onOpenChange={(v) => {
          if (!v) {
            show("");
            report("");
          }
        }}
      >
        <Dialog.Portal>
          <Dialog.Overlay className="st-dim" />
          <Dialog.Content className="op-panel st-modal tools" aria-describedby={undefined}>
            <header>
              <Dialog.Title className="font-display">
                {view !== "menu" && (
                  <button className="st-icon" aria-label={screens.menu} onClick={() => show("menu")}>
                    <ArrowLeft size={15} />
                  </button>
                )}
                {screens[view]}
              </Dialog.Title>
              <Dialog.Close asChild>
                <button className="st-icon" aria-label={w("Fechar", "Close", "Cerrar")}>
                  <X size={15} />
                </button>
              </Dialog.Close>
            </header>
            {view === "menu" && (
              <input
                autoFocus
                spellCheck={false}
                autoComplete="off"
                className="tool-search"
                role="combobox"
                aria-expanded="true"
                aria-controls="tool-results"
                aria-activedescendant={rows.length ? "tool-active" : undefined}
                aria-label={screens.menu}
                placeholder={w("Buscar comando…", "Find a command…", "Buscar comando…")}
                value={query}
                onChange={(e) => {
                  search(e.target.value);
                  select(0);
                }}
                onKeyDown={(e) => {
                  if (e.nativeEvent.isComposing || !rows.length || (e.repeat && e.key === "Enter")) return;
                  if (e.key === "ArrowDown" || e.key === "ArrowUp") {
                    e.preventDefault();
                    select((index + (e.key === "ArrowDown" ? 1 : -1) + rows.length) % rows.length);
                  }
                  if (e.key === "Enter") {
                    e.preventDefault();
                    void execute(rows[index]);
                  }
                }}
              />
            )}
            <div
              className="tools-list"
              id="tool-results"
              role={view === "menu" || view === "phone" ? "listbox" : undefined}
              aria-label={view === "phone" ? screens.phone : undefined}
              onKeyDown={
                view === "phone"
                  ? (e) => moveInList(e, Array.from(e.currentTarget.querySelectorAll<HTMLElement>(".phone-tool")), phones)
                  : undefined
              }
            >
              {msg && <p role="alert">{msg}</p>}
              {/* "Celulares" with two or more phones and none picked yet: which one receives. */}
              {view === "phone" &&
                phones.map((p, i) => (
                  <button
                    key={p.device}
                    className="tool-option phone-tool"
                    role="option"
                    aria-selected={false}
                    tabIndex={i === 0 ? 0 : -1}
                    autoFocus={i === 0}
                    onClick={() => pickPhone(p.device)}
                  >
                    <Smartphone size={15} />
                    <span>{p.name}</span>
                    {p.away && <span className="lang-tag">{t.phones.away}</span>}
                  </button>
                ))}
              {view === "menu" &&
                rows.map((c, i) => (
                  <button
                    key={c.id}
                    className="tool-option"
                    role="option"
                    aria-selected={i === index}
                    id={i === index ? "tool-active" : undefined}
                    onClick={() => execute(c)}
                  >
                    <c.icon size={15} />
                    <span>
                      {c.label}{blocked(c.id)&&<small> · {blocked(c.id)}</small>}
                      {c.id === "news" && news && <i className="tool-dot" aria-hidden="true" />}
                    </span>
                    <kbd>{keyLabel(c.key, PLATFORM)}</kbd>
                  </button>
                ))}
              {view === "menu" && !rows.length && (
                <p>{w("Nenhum resultado", "No results", "Sin resultados")}</p>
              )}
              {view==="favorite"&&quick&&<div className="tools-row">
                <small>{w("Escolha o preset para esta ação e as próximas.","Pick a preset for this and future downloads.","Elige un preset para esta y futuras descargas.")}</small>
                <Favorites mode={quick.mode} chosen={()=>{show("");void paste(quick.mode,quick.urls).catch(()=>{report(w("Confira o link","Check the link","Revisa el enlace"));show("menu")})}}/>
              </div>}
              {view === "time" && (
                <>
                  <Agenda />
                  <PowerChoices />
                </>
              )}
              {view === "sources" && <Following />}
              {view === "backup" && <Backup />}
              {view === "news" && (
                <div className="tools-row news-list">
                  {NEWS_2_1_0.map(newsRow)}
                  <h3 className="news-before">{w(...NEWS_BEFORE)}</h3>
                  {NEWS_2_0_0.filter((item) => !item.christmas || christmasAvailable(new Date())).map(newsRow)}
                  <p>
                    {keyLabel(keys.menu, PLATFORM)} · {screens.menu}
                  </p>
                </div>
              )}
            </div>
          </Dialog.Content>
        </Dialog.Portal>
      </Dialog.Root>
    </>
  );
}
