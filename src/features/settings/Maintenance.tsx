import React, { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { save } from "@tauri-apps/plugin-dialog";
import { Button, Disclosure, NumberField, StableLabel } from "../../ui/Primitives";
import { formatDateTime } from "../../i18n";
import { useWords } from "../../i18n/words";
import { useAppStore } from "../../stores/appStore";
import { useSettingsStore } from "../../stores/settingsStore";
import { formatBytes } from "../../lib/format";
export function Maintenance() {
  const { settings, updateSettings } = useSettingsStore();
  const transcribes = useAppStore((s) => s.binsStatus.capabilities.has_whisper);
  const w = useWords(),
    [extra,usage]=useState<number[]>([]),
    [used, update] = useState<number[]>([]),
    [limit, set] = useState<number | null>(settings.cache_limit_mb ?? 250),
    [report, preview] = useState(""),
    [status, mark] = useState("");
  const scan = async (max?: number) => {
    try {
      const result=await invoke<{used:number[];removed:number;freed:number;skipped:number;paused:boolean}>("cache_usage",{limit:max,details:true});
      update(result.used);
      usage(await invoke<number[]>("temporary_usage"));
      mark([max!=null?formatBytes(result.freed)+" · "+result.removed+" "+w("arquivos removidos","files removed","archivos eliminados"):"",
        result.skipped?result.skipped+" "+w("itens não verificados","items not verified","elementos sin verificar"):"",
        result.paused?w("Pausado por atividade","Paused while busy","En pausa por actividad"):""].filter(Boolean).join(" · "));
    } catch {
      mark(
        w("Aguarde o fim dos trabalhos.", "Wait for jobs to finish.", "Espera a que terminen las tareas."),
      );
    }
  };
  const inspect = async (write: boolean) => {
    const path = write
      ? await save({
          defaultPath: "Boladao-diagnostico.json",
          filters: [{ name: "JSON", extensions: ["json"] }],
        })
      : null;
    if (write && !path) return;
    try {
      preview(JSON.stringify(await invoke("diagnostic_report", { path }), null, 2));
      mark(write ? w("Salvo", "Saved", "Guardado") : "");
    } catch {
      mark(w("Escolha um nome novo.", "Choose a new filename.", "Elige otro nombre."));
    }
  };
  useEffect(() => {
    void scan();
  }, []);
  return (
    <div className="settings-maintenance">
      <YoutubeCheck />
      <div className="settings-usage">
        {[...used,...extra].map((n, i) => (
          <span key={i}>
            {
              w(
                "Miniaturas|Ondas|Espectrogramas|Prévias|Envios do celular|ZIP|Modelos",
                "Thumbnails|Waveforms|Spectrograms|Previews|Phone uploads|ZIP|Models",
                "Miniaturas|Ondas|Espectrogramas|Vistas previas|Envíos del teléfono|ZIP|Modelos",
              ).split("|")[i]
            }
            <b>{formatBytes(n)}</b>
          </span>
        ))}
      </div>
      <div className="settings-actions">
        <label className="settings-inline">
          <span className="settings-label">{w("Reduzir cache até", "Trim cache to", "Reducir caché a")}</span>
          <span style={{ width: 132 }}>
            <NumberField
              size="sm"
              label={w("Reduzir cache até", "Trim cache to", "Reducir caché a")}
              value={limit}
              onChange={set}
              min={0}
              max={100000}
              unit="MB"
            />
          </span>
        </label>
        <Button
          variant="secondary"
          disabled={limit === null}
          onClick={() => limit !== null && scan(Math.floor(limit * 1e6))}
        >
          {w("Limpar excedente", "Clear excess", "Limpiar excedente")}
        </Button>
        <Button
          variant="secondary"
          disabled={limit === null || !Number.isInteger(limit)}
          onClick={async () => {
            if (limit === null) return;
            try {
              await updateSettings({ cache_limit_mb: settings.cache_limit_mb === limit ? null : limit });
              mark("");
            } catch {
              mark(w("Não foi possível salvar o limite. Tente de novo.", "Couldn't save the limit. Try again.", "No se pudo guardar el límite. Inténtalo de nuevo."));
            }
          }}
        >
          <StableLabel
            options={[
              w("Desativar limite", "Disable limit", "Desactivar límite"),
              w("Aplicar automaticamente", "Apply automatically", "Aplicar automáticamente"),
            ]}
            value={
              settings.cache_limit_mb === limit
                ? w("Desativar limite", "Disable limit", "Desactivar límite")
                : w("Aplicar automaticamente", "Apply automatically", "Aplicar automáticamente")
            }
          />
        </Button>
        {settings.cache_limit_mb != null && (
          <span className="settings-meta">
            {w("Limite automático", "Automatic limit", "Límite automático")} · {settings.cache_limit_mb}{"\u00a0"}MB
          </span>
        )}
      </div>
      <div className="settings-actions">
        <Button variant="secondary" onClick={() => inspect(false)}>
          {w("Ver diagnóstico", "View diagnostics", "Ver diagnóstico")}
        </Button>
        {report && (
          <Button variant="secondary" onClick={() => inspect(true)}>
            {w("Exportar relatório", "Export report", "Exportar informe")}
          </Button>
        )}
      </div>
      {report && (
        <pre className="settings-pre selectable">
          {report}
        </pre>
      )}
      {/* Every transcription uses Base, where FFmpeg has the Whisper filter (not on Linux or macOS).
          Small stays only to free the space of a copy someone already downloaded. */}
      {transcribes && (
        <Disclosure summary={w("Modelos de transcrição", "Transcription models", "Modelos de transcripción")}>
          <SpeechModel model="base" mb={148} />
          <SpeechModel model="small" mb={488} offered={false} />
        </Disclosure>
      )}
      <small role="status" className="settings-meta">{status}</small>
    </div>
  );
}

function SpeechModel({ model, mb, offered = true }: { model: string; mb: number; offered?: boolean }) {
  const w = useWords(),
    [installed, set] = useState<boolean>(),
    [busy, lock] = useState(false),
    [confirm, ask] = useState(false),
    [error, fail] = useState(false);
  async function run(action: string) {
    lock(true);
    fail(false);
    ask(false);
    try {
      set(await invoke<boolean>("speech_model", { model, action }));
    } catch {
      fail(true);
    } finally {
      lock(false);
    }
  }
  useEffect(() => {
    void run("status");
  }, [model]);
  if (!offered && !installed) return null;
  return (
    <div className="settings-model">
      <span className="font-mono-num">
        Whisper {model} · {mb}{"\u00a0"}MB
      </span>
      <Button
        size="sm"
        disabled={busy}
        onClick={() => (installed && !confirm ? ask(true) : run(installed ? "remove" : "install"))}
      >
        {/* Every state reserves the widest label, so the row never shifts. */}
        <StableLabel
          options={[
            "…",
            w("Confirmar remoção", "Confirm removal", "Confirmar eliminación"),
            w("Remover", "Remove", "Eliminar"),
            w("Baixar e verificar", "Download and verify", "Descargar y verificar"),
          ]}
          value={busy
            ? "…"
            : confirm
              ? w("Confirmar remoção", "Confirm removal", "Confirmar eliminación")
              : installed
                ? w("Remover", "Remove", "Eliminar")
                : w("Baixar e verificar", "Download and verify", "Descargar y verificar")}
        />
      </Button>
      {confirm && (
        <Button size="sm" variant="ghost" onClick={() => ask(false)}>
          {w("Cancelar", "Cancel", "Cancelar")}
        </Button>
      )}
      {error && (
        <small role="alert" className="settings-field-error">
          {w(
            "Confira a rede, o espaço livre e a fila e tente de novo.",
            "Check the network, free space and queue, then try again.",
            "Revisa la red, el espacio y la cola, e inténtalo de nuevo.",
          )}
        </small>
      )}
    </div>
  );
}

type ProbeCheck = {bundled:string;stages:{dns:boolean;dnsMs:number;http:number|null;httpMs:number;metadataMs:number;sample:null|{code?:string;ok:boolean;ms:number;duration:number|null}};runtime:boolean;challenge:boolean; status:string; ms:number; date:string; audio:string|null; video:number; components:string[][];channel:string };
function YoutubeCheck(){
  const w=useWords();
  const [busy,setBusy]=useState(false), [url,setUrl]=useState(""), [result,setResult]=useState<ProbeCheck>(), [failure,setFailure]=useState("");
  const label=w("Testar YouTube","Test YouTube","Probar YouTube");
  const sample="https://www.youtube.com/watch?v=aqz-KE-bpKQ";
  const run=async(withSample=false)=>{
    setBusy(true);setResult(undefined);setFailure("");
    try{setResult(await invoke<ProbeCheck>("test_youtube",{url:url.trim()||sample,sample:withSample}))}
    catch(e){setFailure(String(e))}
    finally{setBusy(false)}
  };
  const code=result?.stages.sample?.code||result?.status||failure;
  const hint=code==="ok"?w("Faixas disponíveis","Streams available","Pistas disponibles"):
    code==="disk_full"?w("Libere espaço na unidade temporária.","Free space on the temporary drive.","Libera espacio en la unidad temporal."):
    code==="game"?w("Pause o Modo Jogo para testar a amostra.","Pause Game Mode to test the sample.","Pausa el Modo Juego para probar la muestra."):
    /format|media/.test(code)?w("Confira as faixas, o formato e o FFmpeg.","Check the streams, the format and FFmpeg.","Revisa las pistas, el formato y FFmpeg."):
    /engine|extractor/.test(code)?w("Confira o Deno e atualize o yt-dlp em Componentes.","Check Deno and update yt-dlp in Components.","Revisa Deno y actualiza yt-dlp en Componentes."):
    code==="url"?w("Use um link público HTTPS do YouTube.","Use a public YouTube HTTPS link.","Usa un enlace público HTTPS de YouTube."):
    /auth|login|bot/.test(code)?w("O serviço pediu login. Confira Ajustes → Contas.","The service asked for sign-in. See Settings → Accounts.","El servicio pidió iniciar sesión. Revisa Ajustes → Cuentas."):
    /429|rate/.test(code)?w("Muitas consultas. Aguarde alguns minutos e tente de novo.","Too many requests. Wait a few minutes and try again.","Demasiadas consultas. Espera unos minutos y vuelve a intentarlo."):
    /geo|region/.test(code)?w("Indisponível nesta região.","Unavailable in this region.","No disponible en esta región."):
    /network|timeout/.test(code)?w("Confira a conexão e tente de novo.","Check your connection and try again.","Revisa la conexión e inténtalo de nuevo."):
    /removed|unavailable|private/.test(code)?w("Escolha outro vídeo público.","Choose another public video.","Elige otro video público."):
    w("Confira os componentes e tente de novo.","Check the components and try again.","Revisa los componentes e inténtalo de nuevo.");
  return <Disclosure summary={label}>
    <p className="settings-text">{w("Consulta externa de formatos, sem conta ou download. Deixe vazio para testar Big Buck Bunny.","External format check without sign-in or download. Leave empty to test Big Buck Bunny.","Consulta externa de formatos sin cuenta ni descarga. Deja vacío para probar Big Buck Bunny.")}</p>
    <div className="settings-actions" style={{flexWrap:"nowrap"}}><input type="url" className="op-input settings-field" data-mono disabled={busy} style={{flex:1}} value={url} aria-label={w("Link do YouTube","YouTube link","Enlace de YouTube")} spellCheck={false} onChange={e=>{setUrl(e.target.value);setResult(undefined);setFailure("")}} placeholder={sample}/>
    <Button disabled={busy} onClick={()=>void run()}><StableLabel options={["…",label]} value={busy?"…":label}/></Button></div>
    <div role="status" className="settings-probe">{code && <p>{hint} · {code}</p>}
      {result && <><small>{formatDateTime(Date.parse(result.date))} · {result.ms}{"\u00a0"}ms · {result.channel}</small>
      <p>{w("Resoluções","Resolutions","Resoluciones")} {result.video} · {w("Áudio","Audio","Audio")} {result.audio||"—"}</p>
      <div className="diagnostic-steps">
        <span>DNS · {result.stages.dns?"OK":"—"} · {result.stages.dnsMs} ms</span>
        <span>HTTPS · {result.stages.http??"—"} · {result.stages.httpMs} ms</span>
        <span>{w("Metadados","Metadata","Metadatos")} · {result.stages.metadataMs} ms</span>
        <span>{w("yt-dlp incluído","Bundled yt-dlp","yt-dlp incluido")} · {result.bundled}</span>
      </div>
      {result.components.map(([id,v,path])=><div key={id}><b>{id} {v}</b> <small>{path}</small></div>)}
      <small>{result.challenge?w("O yt-dlp solicitou um desafio JS ao Deno.","yt-dlp requested a JS challenge from Deno.","yt-dlp pidió un desafío JS a Deno."):result.runtime?w("Deno detectado. Nenhum desafio JS observado.","Deno detected. No JS challenge observed.","Deno detectado. Sin desafío JS observado."):w("Execução do Deno não confirmada.","Deno execution unconfirmed.","Ejecución de Deno sin confirmar.")}</small>
      {result.stages.sample&&<p>{w("Amostra","Sample","Muestra")} · {result.stages.sample.ok?"OK":w("Indisponível","Unavailable","No disponible")} · {result.stages.sample.ms} ms</p>}
      {code==="ok"&&<div className="st-line"><Button variant="secondary" size="sm" disabled={busy} onClick={()=>void run(true)}>
        {w("Repetir baixando amostra de 5 s","Retry with a 5 s sample download","Repetir descargando una muestra de 5 s")}
      </Button></div>}
      </>}
    </div></Disclosure>
}
