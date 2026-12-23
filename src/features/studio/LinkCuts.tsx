import React, {useRef,useState} from "react";
import {api, DownloadSpec, ProbeResult, Delivery} from "../../lib/ipc";
import {Scissors,ArrowUp, Clock3, X} from "../../ui/icons";
import {Button,Tooltip} from "../../ui/Primitives";
import {clock,studioError} from "./model";
import {useLang} from "../../i18n";
import {safeStem,emptyEdit} from "./metadataModel";
const LinkEditor = React.lazy(()=>import("./LinkEditor").then(m=>({default:m.LinkEditor})));
import {linkStart,rangeUs,Mark,combineMarks} from "./linkRange";
import { useWords } from "../../i18n/words";


interface Props {
  later:string; source:string; info:ProbeResult; spec:DownloadSpec; edits:typeof emptyEdit;
  update:(s:DownloadSpec)=>void; delivery?:Delivery; invalidSize:boolean;
}
export function LinkCuts({later,source,info,spec,edits,update,delivery,invalidSize}:Props){
  const w=useWords(),lang=useLang();
  const [marks,setMarks]=useState<Mark[]>([]);
  const [editor,openEditor]=useState<Mark[]>();
  const submitted=useRef(false);
  const [busy,wait]=useState(false);
  const [message,notify]=useState("");
  const duration=info.duration_s??0;
  if(!duration||info.is_playlist||info.is_live||info.is_upcoming||info.classification.is_drm)return null;
  const start=spec.section_start_s??0, end=spec.section_end_s??duration;
  const position=linkStart(source,duration);
  const range=rangeUs(start,end,duration);
  const conflicts=spec.split_chapters||spec.sponsorblock_action!=="off";
  const speed=spec.workshop.speed_factor||1;
  const total=marks.reduce((n,m)=>n+(m.to-m.from)/1e6,0)/speed;
  const overlaps=combineMarks(marks).length<marks.length;
  const name=(m:Mark,i:number)=>String(i+1).padStart(2,"0")+" - "+safeStem(m.name);
  const canJoin=(spec.mode==="audio"?spec.audio_format!=="original":spec.video_profile!=="custom")&&
    spec.subtitle_mode==="off"&&!spec.workshop.burn_subtitles&&!spec.extra_ytdlp_args.length;
  const submit=async(join=false)=>{
    if(submitted.current||busy||invalidSize||conflicts||!marks.length)return;
    const at=later?Math.floor(Date.parse(later)/1000):undefined;
    if(at!==undefined&&(!Number.isFinite(at)||at*1000<=Date.now())){
      notify(w("Escolha um horário futuro.","Choose a future time.","Elige una hora futura."));return;
    }
    submitted.current=true;
    wait(true);
    notify("");
    let added=0, existing=0;
    const group=crypto.randomUUID();
    try{
      if(join){
        if(!canJoin||marks.length<2||marks.length>32)return;
        const title=safeStem(edits.name||info.title).slice(0,110);
        const result=await api.enqueue({
          at,delivery,url:info.url,title,channel_or_artist:info.channel_or_artist,
          thumb_url:info.thumb_url,duration_s:duration,extractor_key:info.extractor_key,
          spec:{...spec,section_start_s:null,section_end_s:null,use_download_archive:false,
            edits:{...edits,name:title,join_cuts:marks.map(m=>[m.from/1e6,m.to/1e6])}},
          high_priority:false,force_duplicate:false,
        });
        notify(result.status==="enqueued"?w("Montagem na fila","Montage queued","Montaje en cola"):w("Já existe","Already exists","Ya existe"));
        return;
      }
      const requests=marks.map((m,i)=>{
        const title=name(m,i);
        return {
          at,delivery,url:info.url,title,channel_or_artist:info.channel_or_artist,
          thumb_url:info.thumb_url,duration_s:(m.to-m.from)/1e6,extractor_key:info.extractor_key,
          spec:{...spec,section_start_s:m.from/1e6,section_end_s:m.to/1e6,
            use_download_archive:false,edits:{...edits,name:title}},
          high_priority:false,force_duplicate:false,group_id:group,group_title:info.title,
        };
      });
      const result=await api.enqueueSelection(requests,true);
      added=result.added;
      existing=requests.length-added;
      notify(w("Na fila","Queued","En cola")+" · "+added+" · "+w("Já existentes","Existing","Existentes")+" · "+existing);
    }catch(error){
      notify(w("Adicionados","Added","Añadidos")+" · "+added+" · "+(studioError(error).message||w("Não foi possível adicionar à fila.","Couldn't add to the queue.","No se pudo añadir a la cola.")));
    }finally{submitted.current=false;wait(false)}
  };
  // Times on screen use the editors' clock, in hundredths.
  const time=(s:number)=>clock(s,lang);
  return <>
    {position!==null&&<button type="button" className="cut-marker" onClick={()=>update({...spec,section_start_s:position,section_end_s:end>position?end:null})}>
      <Clock3 size={13}/>{w("Usar início do link","Use link start","Usar inicio del enlace")} · <span className="font-mono-num">{time(position)}</span></button>}
    <button type="button" className="edit-link" disabled={busy||duration<.01} onClick={()=>{
      window.dispatchEvent(new Event("link-editor:open"));
      const initial=range&&range.to-range.from>=10000?range:{from:0,to:Math.round(duration*1e6)};
      openEditor(marks.length?marks:[{...initial,id:crypto.randomUUID(),name:(edits.name||info.title).slice(0,112)}]);
    }}><Scissors size={14}/>{w("Editar trechos","Edit clips","Editar cortes")}</button>
    {editor&&<React.Suspense fallback={<small role="status">…</small>}><LinkEditor info={info} initial={editor} speed={speed} format={spec.mode==="audio"?spec.audio_format.toUpperCase():spec.video_profile==="compatible"?"MP4":spec.video_profile==="max_quality"?"MKV":spec.custom_container.toUpperCase()}
      precise={spec.force_keyframes_at_cuts} close={()=>openEditor(undefined)}
      apply={({rows,index},precise)=>{
        setMarks(rows);
        update({...spec,section_start_s:rows[index].from/1e6,section_end_s:rows[index].to/1e6,force_keyframes_at_cuts:precise});
        notify("");openEditor(undefined);
      }}/></React.Suspense>}
    {/* One way to mark clips: the Extras slider and fields cut one; "Edit clips" makes
        several. After "Apply clips" the list shows here, without a disclosure. */}
    {marks.length>0&&<section className="link-cuts" aria-label={w("Trechos","Clips","Cortes")}>
      <b className="link-cuts-title">{w("Trechos","Clips","Cortes")} · {marks.length}</b>
      <div className="link-cuts-body">
      <small>{w("Enfileirar lista baixa um arquivo por trecho. O botão principal usa só a seleção atual.",
      "Queue list downloads one file per clip. The main button uses only the current selection.",
      "Encolar lista descarga un archivo por corte. El botón principal usa solo la selección actual.")}</small>
      {marks.map((m,i)=><div key={m.id} className="link-cut-row">
        <input spellCheck={false} autoCorrect="off" aria-label={w("Nome","Name","Nombre")+" "+(i+1)} value={m.name} disabled={busy} maxLength={112}
          onChange={e=>setMarks(marks.map(v=>v===m?{...v,name:e.target.value}:v))}/>
        <Tooltip content={w("Selecionar este trecho","Select this clip","Seleccionar este corte")}>
          <button type="button" disabled={busy} onClick={()=>update({...spec,section_start_s:m.from/1e6,section_end_s:m.to/1e6})}>{time(m.from/1e6)}–{time(m.to/1e6)}</button>
        </Tooltip>
        <Tooltip content={w("Subir","Move up","Subir")}>
          <button type="button" aria-label={w("Subir","Move up","Subir")+" · "+(i+1)} disabled={busy||!i} onClick={()=>{const a=marks.slice();a.splice(i,1);a.splice(i-1,0,m);setMarks(a)}}><ArrowUp size={14}/></button>
        </Tooltip>
        <Tooltip content={w("Remover","Remove","Quitar")}>
          <button type="button" aria-label={w("Remover","Remove","Quitar")+" · "+(i+1)} disabled={busy} onClick={()=>setMarks(marks.filter(x=>x!==m))}><X size={14}/></button>
        </Tooltip>
        <small>{name(m,i)}</small>
      </div>)}
      {overlaps&&<small>{w("A montagem repete os trechos sobrepostos. Use Editar trechos para mesclar.","The montage repeats overlapping clips. Use Edit clips to merge them.","El montaje repite los cortes superpuestos. Usa Editar cortes para combinarlos.")}</small>}
      {conflicts&&<small>{w("Desative SponsorBlock e a divisão por capítulos para manter os tempos originais.","Disable SponsorBlock and chapter splitting to keep original times.","Desactiva SponsorBlock y la división por capítulos para conservar los tiempos originales.")}</small>}
      <Button size="sm" variant="primary" onClick={()=>void submit()}
        disabled={busy||conflicts||invalidSize||marks.some(m=>!safeStem(m.name))}>
        {busy?"…":w("Enfileirar lista","Queue list","Encolar lista")} · <span className="font-mono-num">{time(total)}</span></Button>
      {marks.length>1&&<>
        {canJoin&&marks.length<=32?<><small>{w("Juntar baixa a origem inteira uma vez e recodifica na ordem da lista. Apenas a montagem será entregue.","Joining downloads the full source once and re-encodes in list order. Only the montage is delivered.","Unir descarga el origen completo una vez y recodifica en el orden de la lista. Solo se entrega el montaje.")}</small>
          <Button size="sm" variant="secondary" disabled={busy||conflicts||invalidSize||!safeStem(edits.name||info.title)} onClick={()=>void submit(true)}>
            {w("Juntar em um arquivo","Join into one file","Unir en un archivo")} · {spec.mode==="audio"?spec.audio_format.toUpperCase():spec.video_profile==="compatible"?"MP4 · H.264":"MKV · H.264"} · <span className="font-mono-num">{time(total)}</span></Button>
        </>:<small>{w("Para juntar, escolha áudio convertido ou vídeo MP4/MKV sem legendas e argumentos extras.","To join, choose converted audio or MP4/MKV video without subtitles or extra arguments.","Para unir, elige audio convertido o video MP4/MKV sin subtítulos ni argumentos extra.")}</small>}
      </>}
      {message&&<small role="status">{message}</small>}
      </div>
    </section>}
  </>;
}
