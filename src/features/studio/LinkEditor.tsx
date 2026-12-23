import React, {useEffect,useRef,useState} from "react";
import * as Dialog from "@radix-ui/react-dialog";
import {AlertCircle, ArrowDown, ArrowUp, Copy, Plus, Redo2, Scissors, Trash2, Undo2, X} from "../../ui/icons";
import type {ProbeResult} from "../../lib/ipc";
import {Button,StableLabel,TimeField,Tooltip,TooltipKey} from "../../ui/Primitives";
import {keyLabel} from "../../app/shortcuts";
import {PLATFORM} from "../../lib/platform";
import {formatDecimal,useLang} from "../../i18n";
import { useWords } from "../../i18n/words";
import {sampleMessage,useRemoteClip} from "./RemoteSample";
import {Playback} from "./Playback";
import {Timeline} from "./Timeline";
import {combineMarks, decodeDraft, draftRows, Mark, moveMark, sampleBounds} from "./linkRange";
import {safeStem} from "./metadataModel";
import {keepLinkDraft} from "./cutDraft";
import {clock, commit, history as makeHistory, redo as redoStep, timeEdited, undo as undoStep} from "./model";

type Selection={rows:Mark[];index:number};
/** What the undo history keeps: the clips, the one in focus and the cutting mode. */
type State=Selection&{exact:boolean};
type Props={
  info:ProbeResult; initial:Mark[]; precise:boolean; speed:number; format:string;
  close:()=>void; apply:(selection:Selection,precise:boolean)=>void;
};
/** Most clips a link edit keeps (the backend joins at most this many). */
const MAX_ROWS=32;
const us=(seconds:number)=>Math.round(seconds*1e6);
const seconds=(t:number)=>t/1e6;

export function LinkEditor({info,initial,precise,speed,format,close,apply}:Props){
  const w=useWords(),lang=useLang(),duration=info.duration_s!;
  const mod=(k:string)=>keyLabel(k,PLATFORM);
  const [h,setH]=useState(()=>makeHistory<State>({rows:initial,index:0,exact:precise}));
  const selection=h.present;
  const {rows,index,exact}=selection, current=rows[index];
  // Choosing another clip is not an edit: it changes the state on screen, not the history.
  const select=(next:State)=>setH(x=>({...x,present:next,group:undefined}));
  const [confirming,setConfirming]=useState(false);
  const [cursor,position]=useState(seconds(current.from)), [zoom,magnify]=useState(1);
  const sourceTrack=useRef<HTMLDivElement>(null);
  const [loop,repeat]=useState(false);
  const [key,setKey]=useState(""),[saved,setSaved]=useState<Mark[]>(),[{message,ok},setNotice]=useState({message:"",ok:false});
  const notify=(message:string,ok=false)=>setNotice({message,ok});
  const video=useRef<HTMLVideoElement>(null);
  const {clip,busy,error,sample,clear}=useRemoteClip(info.url);
  const start=seconds(current.from),end=seconds(current.to);
  const sampleStart=clip?.start??0;
  const sampleEnd=Math.min(duration,sampleStart+(clip?.asset.duration??0));
  const inside=!!clip&&cursor>=sampleStart&&cursor<sampleEnd;
  const left=Math.max(start,sampleStart),right=Math.min(end,sampleEnd);
  const bounds=sampleBounds(cursor,duration);
  const merged=combineMarks(rows);
  const length=rows.reduce((n,r)=>n+seconds(r.to-r.from),0)/speed;
  const invalid=rows.findIndex(r=>!safeStem(r.name)||r.to-r.from<10000);
  const valid=invalid===-1;
  const listRef=useRef<HTMLDivElement>(null);
  useEffect(()=>{
    const list=listRef.current;
    const active=list?.children.item(index);
    if(!list||!active)return;
    const top=active.getBoundingClientRect().top-list.getBoundingClientRect().top;
    if(top<0)list.scrollTop+=top;
    else if(top+active.clientHeight>list.clientHeight)list.scrollTop+=top+active.clientHeight-list.clientHeight;
  },[current.id,index]);
  // `group` joins the keystrokes of one name into a single undo step.
  const edit=(next:Partial<State>,group?:string)=>{
    setH(x=>commit(x,{...x.present,...next},group));notify("");
  };
  const change=(patch:Partial<Mark>,group?:string)=>{
    const updated=moveMark(current,patch,duration);
    if(updated===current){
      if(!("name" in patch))notify(w("Confira o intervalo: o trecho precisa de pelo menos 0,01 s dentro do vídeo.","Check the range: the clip needs at least 0.01 s inside the video.","Revisa el intervalo: el corte necesita al menos 0,01 s dentro del video."));
      return;
    }
    edit({index,rows:rows.map((m,i)=>i===index?updated:m)},group);
  };
  const seek=(value:number)=>{
    const next=Math.min(duration,Math.max(0,seconds(us(value))));
    const v=video.current;
    if(v&&clip){
      if(next>=sampleStart&&next<sampleEnd&&v.readyState>=1)v.currentTime=next-sampleStart;
      else v.pause();
    }
    const track=sourceTrack.current?.querySelector(".st-track");
    if(track){
      const x=next/duration*track.scrollWidth;
      if(x<track.scrollLeft||x>track.scrollLeft+track.clientWidth)track.scrollLeft=x-track.clientWidth/2;
    }
    position(next);
  };
  const restore=(state:State)=>{
    select(state);seek(seconds(state.rows[state.index].from));notify("");
  };
  const undo=()=>{
    const prev=h.past[h.past.length-1];
    if(!prev)return;
    setH(undoStep);seek(seconds(prev.rows[prev.index].from));notify("");
  };
  const redo=()=>{
    const next=h.future[0];
    if(!next)return;
    setH(redoStep);seek(seconds(next.rows[next.index].from));notify("");
  };
  const dirty=h.past.length>0;
  const move=(i:number)=>{
    const list=rows.slice();list.splice(index,1);list.splice(i,0,current);edit({rows:list,index:i});
  };
  const add=(duplicate:boolean)=>{
    const from=duplicate?current.from:Math.min(us(cursor),us(duration)-10000);
    const to=duplicate?current.to:Math.min(us(duration),from+10000000);
    const list=rows.slice();
    list.splice(index+1,0,{id:crypto.randomUUID(),name:duplicate?current.name:info.title.slice(0,112),from,to});
    edit({rows:list,index:index+1});seek(seconds(from));
  };
  const play=()=>{
    const v=video.current;
    if(!v||!clip)return;
    if(!v.paused){v.pause();return}
    if(!inside||loop&&(cursor<left||cursor>=right))seek(left<right?left:sampleStart);
    void v.play().catch(()=>notify(w("Prévia indisponível","Preview unavailable","Vista previa no disponible")));
  };
  const keyboard=(event:React.KeyboardEvent)=>{
    const node=event.target as HTMLElement;
    if(event.defaultPrevented||event.altKey||node.closest("input,textarea,select,[contenteditable=true],video"))return;
    const k=event.key.toLowerCase();
    if(event.ctrlKey||event.metaKey){
      if(k==="z")event.shiftKey?redo():undo();
      else if(k==="y")redo();else return;
    }else if(k==="i")change({from:us(cursor)});
    else if(k==="o")change({to:us(cursor)});
    else if(k===" "&&!node.closest("button,summary"))play();
    else if(k==="arrowleft"||k==="arrowright")seek(cursor+(k==="arrowleft"?-1:1)*(event.shiftKey?1:.01));
    else return;
    event.preventDefault();event.stopPropagation();
  };
  useEffect(()=>{
    let live=true;
    const source=JSON.stringify([info.classification.platform_id,info.extractor_key,info.id||info.url,info.upload_date,info.title,us(duration)]);
    void crypto.subtle.digest("SHA-256",new TextEncoder().encode(source)).then(hash=>{
      if(!live)return;
      const id="boladao.link.1."+Array.from(new Uint8Array(hash),b=>b.toString(16).padStart(2,"0")).join("");
      setKey(id);
      try{setSaved(decodeDraft(JSON.parse(localStorage.getItem(id)||"null"),duration))}catch{/* Invalid recipe. */}
    }).catch(()=>{});
    return ()=>{live=false};
  },[info,duration]);
  const store=(remove=false)=>{
    try{
      if(remove){keepLinkDraft(localStorage,key);setSaved(undefined)}
      else{
        const draft=draftRows(rows);
        keepLinkDraft(localStorage,key,draft);setSaved(decodeDraft(draft,duration));
      }
      notify(remove?w("Rascunho removido","Draft removed","Borrador eliminado"):w("Rascunho salvo","Draft saved","Borrador guardado"),true);
    }catch{notify(w("Armazenamento indisponível","Storage unavailable","Almacenamiento no disponible"))}
  };
  // Written when the field is left or with Enter (TimeField), so typing never fills the undo history;
  // arrow presses on one field join into one step. Leaving without editing keeps the finer mark.
  const markTime=(name:"from"|"to",title:string)=>(
    <label>{title}
      <TimeField key={current.id+name} size="sm" label={title} min={0} max={duration}
        value={seconds(current[name])} onChange={v=>{if(v!==null&&timeEdited(seconds(current[name]),v))change({[name]:us(v)},"time:"+current.id+":"+name)}}/>
    </label>
  );
  return <Dialog.Root open onOpenChange={v=>{
    // Closing without "Apply" drops the edits: ask first when there are any.
    if(v)return;
    if(dirty&&!confirming)setConfirming(true);else close();
  }}>
    <Dialog.Portal>
      <Dialog.Overlay className="st-dim"/>
      <Dialog.Content className="op-panel st-modal link-editor" aria-describedby={undefined} onKeyDown={confirming?undefined:keyboard}
        onEscapeKeyDown={e=>{if(confirming){e.preventDefault();setConfirming(false)}}}>
        <header>
          <Dialog.Title className="font-display"><Scissors size={17}/>{w("Editar trechos","Edit clips","Editar cortes")}</Dialog.Title>
          <div className="st-line">
            <Tooltip content={<>{w("Desfazer","Undo","Deshacer")}<TooltipKey>{mod("Ctrl Z")}</TooltipKey></>}>
              <button type="button" className="st-icon" aria-label={w("Desfazer","Undo","Deshacer")} aria-keyshortcuts="Control+Z" disabled={!h.past.length} onClick={undo}><Undo2 size={15}/></button>
            </Tooltip>
            <Tooltip content={<>{w("Refazer","Redo","Rehacer")}<TooltipKey>{mod("Ctrl Shift Z")}</TooltipKey></>}>
              <button type="button" className="st-icon" aria-label={w("Refazer","Redo","Rehacer")} aria-keyshortcuts="Control+Shift+Z Control+Y" disabled={!h.future.length} onClick={redo}><Redo2 size={15}/></button>
            </Tooltip>
            <Dialog.Close asChild><button type="button" className="st-icon" aria-label={w("Fechar","Close","Cerrar")}><X size={16}/></button></Dialog.Close>
          </div>
        </header>
        <div className="st-body">
          <section>
            <Tooltip content={info.title}><b className="link-title" tabIndex={0}>{info.title}</b></Tooltip>
            <div className="st-line st-transport">
              <span className="st-readout font-mono-num">{clock(cursor,lang)} / {clock(duration,lang)}</span>
              <span className="st-gap"/>
              <Tooltip content={w("Ampliação","Zoom","Ampliación")}><button type="button" aria-label={w("Ampliar a linha do tempo","Zoom the timeline","Ampliar la línea de tiempo")+" · "+zoom+"×"} onClick={()=>magnify(zoom>=32?1:zoom*2)}><span className="font-mono-num"><StableLabel options={["32×"]} value={zoom+"×"}/></span></button></Tooltip>
            </div>
            <div ref={sourceTrack}><Timeline spread player={video} position={cursor} zoom={zoom} seek={seek}
              cut={{asset:{token:"",duration,audio:[]},start,end}}
              save={v=>change({from:us(v.start??start),to:us(v.end??end)})}/></div>
            <div className="st-line">
              <Button variant="secondary" size="sm" disabled={!busy&&duration<.1} onClick={()=>void sample(bounds.start,bounds.end)}>
                {busy?w("Cancelar prévia","Cancel preview","Cancelar vista previa"):w("Obter prévia","Fetch preview","Obtener vista previa")+" · "+formatDecimal(bounds.end-bounds.start,1)+"\u00a0s"}
              </Button>
              {clip&&<button onClick={clear}>{w("Descartar prévia","Discard preview","Descartar vista previa")}</button>}
            </div>
            {!clip&&<small data-error={error||undefined} role={error?"alert":undefined}>{error?sampleMessage(error,w):
              w("A prévia usa até 30 s em torno do cursor. Nenhuma mídia é baixada ao abrir.","The preview uses up to 30 s around the cursor. Opening the editor doesn't download anything.","La vista previa usa hasta 30 s alrededor del cursor. Abrir el editor no descarga nada.")}</small>}
            {clip&&<>
              <Playback onSeeked={e=>{
                if(!e.currentTarget.paused||inside)position(Math.min(duration,sampleStart+e.currentTarget.currentTime));
              }} key={clip.asset.token} asset={clip.asset} mediaRef={video} editing offset={sampleStart} preload="metadata" className={clip.asset.video?"":"st-audio"}
                onLoadedMetadata={e=>{e.currentTarget.currentTime=inside?cursor-sampleStart:0}}
                onTimeUpdate={e=>{
                  const v=e.currentTarget,now=sampleStart+v.currentTime;
                  if(loop&&!v.paused&&left<right&&now>=right){v.currentTime=left-sampleStart;position(left)}
                  else if(!v.paused||v.seeking)position(Math.min(now,duration));
                }} onEnded={()=>{if(loop&&left<right){seek(left);void video.current?.play().catch(()=>{})}else position(sampleEnd)}}/>
              <div className="st-line">
                <button type="button" aria-pressed={loop} disabled={right<=left} onClick={()=>repeat(!loop)}>{w("Repetir","Loop","Repetir")}</button>
                <small>{w("Prévia","Preview","Vista previa")} · <span className="font-mono-num">{clock(sampleStart,lang)}–{clock(sampleEnd,lang)}</span></small>
              </div>
              {right<=left&&<small>{w("A prévia não cobre este trecho. Leve o cursor até ele e use Obter prévia.","The preview doesn't cover this clip. Move the cursor to it and use Fetch preview.","La vista previa no cubre este corte. Lleva el cursor hasta él y usa Obtener vista previa.")}</small>}
              {right-left>=.01&&<Timeline spread player={video} offset={sampleStart} position={Math.min(sampleEnd-sampleStart,Math.max(0,cursor-sampleStart))} zoom={1}
                seek={n=>seek(sampleStart+n)} cut={{asset:clip.asset,start:left-sampleStart,end:right-sampleStart}}
                save={v=>change({from:v.start===undefined?current.from:us(sampleStart+v.start),to:v.end===undefined?current.to:us(Math.min(duration,sampleStart+v.end))})}/>}
            </>}
            <small>{w(`Espaço toca e pausa · I e O marcam · ← → 0,01 s · ${mod("Shift")} 1 s`,`Space plays and pauses · I and O set marks · ← → 0.01 s · ${mod("Shift")} 1 s`,`Espacio reproduce y pausa · I y O marcan · ← → 0,01 s · ${mod("Shift")} 1 s`)}</small>
          </section>
          <section>
            <div className="st-line">
              <button type="button" disabled={rows.length>=MAX_ROWS} onClick={()=>add(false)}><Plus size={14}/>{w("Novo trecho","New clip","Nuevo corte")}</button>
              <button type="button" disabled={rows.length>=MAX_ROWS} onClick={()=>add(true)}><Copy size={14}/>{w("Duplicar","Duplicate","Duplicar")}</button>
              <span className="st-gap"/>
              <Tooltip content={w("Subir","Move up","Subir")}><button type="button" className="st-icon" disabled={!index} aria-label={w("Subir","Move up","Subir")} onClick={()=>move(index-1)}><ArrowUp size={15}/></button></Tooltip>
              <Tooltip content={w("Descer","Move down","Bajar")}><button type="button" className="st-icon" disabled={index===rows.length-1} aria-label={w("Descer","Move down","Bajar")} onClick={()=>move(index+1)}><ArrowDown size={15}/></button></Tooltip>
              <Tooltip content={w("Remover","Remove","Quitar")}><button type="button" className="st-icon" aria-label={w("Remover","Remove","Quitar")} disabled={rows.length===1} onClick={()=>{
                const next={rows:rows.filter(r=>r!==current),index:Math.min(index,rows.length-2)};
                edit(next);seek(seconds(next.rows[next.index].from));
              }}><Trash2 size={15}/></button></Tooltip>
            </div>
            {rows.length>=MAX_ROWS&&<small>{w(`Até ${MAX_ROWS} trechos por link.`,`Up to ${MAX_ROWS} clips per link.`,`Hasta ${MAX_ROWS} cortes por enlace.`)}</small>}
            <div className="st-pair">
              {markTime("from",w("Início","Start","Inicio"))}
              {markTime("to",w("Fim","End","Fin"))}
            </div>
            <div className="st-line">
              <Tooltip content={<>{w("Marcar o início no cursor","Set the start at the cursor","Marcar el inicio en el cursor")}<TooltipKey>I</TooltipKey></>}>
                <button type="button" aria-keyshortcuts="I" onClick={()=>change({from:us(cursor)})}>{w("Marcar início","Set start","Marcar inicio")}</button>
              </Tooltip>
              <Tooltip content={<>{w("Marcar o fim no cursor","Set the end at the cursor","Marcar el fin en el cursor")}<TooltipKey>O</TooltipKey></>}>
                <button type="button" aria-keyshortcuts="O" onClick={()=>change({to:us(cursor)})}>{w("Marcar fim","Set end","Marcar fin")}</button>
              </Tooltip>
              <span className="st-gap"/>
              <small>{w("Duração","Length","Duración")} · <span className="font-mono-num">{clock(end-start,lang)}</span></small>
            </div>
            <label>{w("Nome do trecho","Clip name","Nombre del corte")}
              <input spellCheck={false} autoCorrect="off" aria-invalid={!safeStem(current.name)||undefined} value={current.name} maxLength={112} onChange={e=>change({name:e.currentTarget.value},"name:"+current.id)}/>
            </label>
            <div ref={listRef} className="link-editor-list" role="list" aria-label={w("Trechos","Clips","Cortes")}>
              {rows.map((r,i)=><button type="button" role="listitem" key={r.id} aria-pressed={index===i} onClick={()=>restore({...selection,index:i})}>
                <span>{i+1} · {r.name}</span><span className="font-mono-num">{clock(seconds(r.from),lang)}–{clock(seconds(r.to),lang)}</span>
              </button>)}
            </div>
            {merged.length<rows.length&&<div className="st-notice" role="status">
              <span className="st-notice-text">{w("A montagem repetirá as sobreposições.","The montage repeats overlapping clips.","El montaje repetirá las superposiciones.")}</span>
              <span className="st-notice-actions"><button type="button" className="st-text-action" onClick={()=>{edit({rows:merged,index:0});seek(seconds(merged[0].from))}}>{w("Mesclar sobreposições","Merge overlaps","Combinar superposiciones")}</button></span>
            </div>}
            <div className="st-line" role="group" aria-label={w("Corte","Cutting","Corte")}>
              <button type="button" aria-pressed={!exact} onClick={()=>{if(exact)edit({exact:false})}}>{w("Rápido","Fast","Rápido")}</button>
              <button type="button" aria-pressed={exact} onClick={()=>{if(!exact)edit({exact:true})}}>{w("Preciso","Accurate","Preciso")}</button>
            </div>
            <small>{exact?w("Recodifica os trechos de vídeo. A montagem sempre usa o modo preciso.","Re-encodes video clips. The montage always uses accurate mode.","Recodifica los cortes de video. El montaje siempre usa el modo preciso."):
              w("Em arquivos separados, o corte pode mudar para o quadro-chave mais próximo.","Separate clips may snap to a nearby keyframe.","Los cortes separados pueden ajustarse a un fotograma clave cercano.")}</small>
            <div className="st-line">
              <button type="button" disabled={!key||!valid} onClick={()=>store()}>{w("Salvar rascunho","Save draft","Guardar borrador")}</button>
              {saved&&<>
                <button type="button" onClick={()=>{edit({rows:saved,index:0});seek(seconds(saved[0].from))}}>{w("Restaurar","Restore","Restaurar")}</button>
                <button type="button" onClick={()=>store(true)}>{w("Esquecer","Forget","Olvidar")}</button>
              </>}
            </div>
            {!valid||message?<div className="st-notice" data-tone="warn" data-done={valid&&ok||undefined} role="alert">
              <AlertCircle size={14} aria-hidden="true"/>
              <span className="st-notice-text">{!valid?w("Confira o nome e os tempos do trecho ","Check the name and times of clip ","Revisa el nombre y los tiempos del corte ")+(invalid+1)+".":message}</span>
            </div>:<small role="status">{w("Aplicar atualiza a lista e a seleção. Escolha como exportar em seguida.","Apply updates the list and selection. Then choose how to export.","Aplicar actualiza la lista y la selección. Después elige cómo exportar.")}</small>}
          </section>
        </div>
        <footer>
          {confirming?<>
            <span className="st-confirm" role="alert">{w("Fechar sem aplicar os trechos?","Close without applying the clips?","¿Cerrar sin aplicar los cortes?")}</span>
            <div className="st-line">
              <Button variant="secondary" size="sm" autoFocus onClick={()=>setConfirming(false)}>{w("Continuar editando","Keep editing","Seguir editando")}</Button>
              <Button variant="warn" size="sm" onClick={close}>{w("Descartar","Discard","Descartar")}</Button>
            </div>
          </>:<>
            <span className="st-sum">{format} · {rows.length} {rows.length===1?w("trecho","clip","corte"):w("trechos","clips","cortes")} · <span className="font-mono-num">{clock(length,lang)}</span></span>
            <Button variant="primary" size="sm" disabled={!valid} onClick={()=>apply({rows,index},exact)}>{w("Aplicar trechos","Apply clips","Aplicar cortes")}</Button>
          </>}
        </footer>
      </Dialog.Content>
    </Dialog.Portal>
  </Dialog.Root>
}
