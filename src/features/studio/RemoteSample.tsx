import React, { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { DownloadSpec, ProbeResult } from "../../lib/ipc";
import { Asset } from "./model";
import { Button } from "../../ui/Primitives";
import { useWords } from "../../i18n/words";
import { formatDecimal } from "../../i18n";
// The player loads with the first sample, not with the Download tab (out of the first chunk).
const PlaybackLayer = React.lazy(() => import("./Playback").then((m) => ({ default: m.Playback })));
function Playback(props: React.ComponentProps<typeof PlaybackLayer>) {
  return (
    <React.Suspense fallback={null}>
      <PlaybackLayer {...props} />
    </React.Suspense>
  );
}

export function RemoteSample({
  info,
  spec,
  update,
}: {
  info: ProbeResult;
  spec: DownloadSpec;
  update: (spec: DownloadSpec) => void;
}) {
  const w = useWords(),
    player = useRef<HTMLVideoElement>(null);
  const {clip,busy,error,sample,clear}=useRemoteClip(info.url);
  const start = spec.section_start_s || 0,
    end = Math.min(start + 30, spec.section_end_s || info.duration_s || 0);
  useEffect(()=>{
    window.addEventListener("link-editor:open",clear);
    return ()=>window.removeEventListener("link-editor:open",clear);
  });
  if (
    !info.duration_s ||
    info.is_playlist ||
    info.classification.is_drm ||
    info.classification.kind === "live"
  )
    return null;
  const mark = (left: boolean) => {
    if (!clip || !player.current) return;
    const current = Math.round((clip.start + player.current.currentTime) * 1000000) / 1000000;
    if (left && current < (spec.section_end_s ?? info.duration_s!))
      update({ ...spec, section_start_s: current });
    if (!left && current > start) update({ ...spec, section_end_s: Math.min(current, info.duration_s!) });
  };
  return (
    <div className="st-line">
      <Button size="sm" disabled={!busy && end - start < 0.1} onClick={()=>void sample(start,end)}>
        {busy
          ? w("Cancelar prévia", "Cancel preview", "Cancelar vista previa")
          : w("Obter prévia", "Fetch preview", "Obtener vista previa") +
            " · " +
            formatDecimal(Math.max(0, end - start), 1) +
            "\u00a0s"}
      </Button>
      {error && (
        <small role="alert" data-error={error}>
          {sampleMessage(error,w)}
        </small>
      )}
      {clip && (
        <>
          <Playback
            asset={clip.asset}
            mediaRef={player}
            key={clip.asset.token} offset={clip.start}
            preload="metadata"
            className="st-sample"
          />
          <Button size="sm" onClick={() => mark(true)}>
            {w("Marcar início", "Set start", "Marcar inicio")}
          </Button>
          <Button size="sm" onClick={() => mark(false)}>
            {w("Marcar fim", "Set end", "Marcar fin")}
          </Button>
          <Button variant="ghost" size="sm" onClick={clear}>
            {w("Fechar", "Close", "Cerrar")}
          </Button>
        </>
      )}
    </div>
  );
}

export function useRemoteClip(url:string){
  const request=useRef("");
  const [clip, set] = useState<{ asset: Asset; start: number }>(),
    [busy, wait] = useState(false),
    [error, fail] = useState("");
  const cancel = () => {
    const id = request.current;
    request.current = "";
    if (id) void invoke("cancel_sample", { id }).catch(() => {});
  };
  useEffect(() => () => cancel(), []);
  useEffect(
    () => () => {
      if (clip) void invoke("revoke_media", { token: clip.asset.token });
    },
    [clip],
  );
  const sample = async (start:number,end:number) => {
    if (busy) {
      cancel();
      wait(false);
      return;
    }
    const id = crypto.randomUUID();
    request.current = id;
    set(undefined);
    wait(true);
    fail("");
    try {
      const asset = await invoke<Asset>("remote_sample", { id, url, start, end });
      if (request.current === id) set({ asset, start });
      else void invoke("revoke_media", { token: asset.token });
    } catch (err) {
      if (request.current === id) fail(typeof err==="string"&&/^[a-z0-9_]{1,32}$/.test(err)?err:"unknown");
    } finally {
      if (request.current === id) {
        wait(false);
        request.current = "";
      }
    }
  };

  const clear=()=>{cancel();wait(false);set(undefined);fail("")};
  return {clip,busy,error,sample,clear};
}

export function sampleMessage(code:string,w:ReturnType<typeof useWords>){
  switch(code){
    case "game": return w("Prévia pausada no Modo Jogo.","Preview paused in Game Mode.","Vista previa en pausa en el Modo Juego.");
    case "busy": return w("Aguarde a outra prévia terminar.","Wait for the other preview to finish.","Espera a que termine la otra vista previa.");
    case "storage":
    case "disk_full": return w("Confira o espaço e as permissões da pasta temporária.","Check free space and temporary folder permissions.","Revisa el espacio y los permisos de la carpeta temporal.");
    case "network_transient": return w("Falha de rede. Confira a conexão e tente de novo.","Network error. Check your connection and try again.","Error de red. Revisa la conexión y vuelve a intentarlo.");
    case "http_429": return w("Muitas consultas. Tente mais tarde.","Too many requests. Try again later.","Demasiadas solicitudes. Inténtalo más tarde.");
    case "auth_required": return w("A origem exige login. Confira Ajustes → Contas.","Sign-in required. Check Settings → Accounts.","Se requiere iniciar sesión. Revisa Ajustes → Cuentas.");
    case "format_unavailable": return w("Sem formato compatível para a prévia. Use os tempos.","No compatible preview format. Use the time fields.","Sin formato compatible para la vista previa. Usa los tiempos.");
    default:return w("Prévia indisponível. Continue pelos tempos.","Preview unavailable. Use the time fields.","Vista previa no disponible. Usa los tiempos.");
  }
}
