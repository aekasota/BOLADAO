import * as Dialog from "@radix-ui/react-dialog";
import {open} from "@tauri-apps/plugin-dialog";
import {invoke} from "@tauri-apps/api/core";
import {X} from "../../ui/icons";
import React,{useEffect,useState} from "react";
import {Button,Toggle} from "../../ui/Primitives";
import {Asset,filename,studioError} from "../studio/model";
import {Metadata} from "../studio/Metadata";
import {emptyTags,safeStem} from "../studio/metadataModel";
import { useWords } from "../../i18n/words";

type Entry={asset:Asset;format:string;original:Record<string,string>};
export function TagCopies({paths,close}:{paths:string[];close:()=>void}){
 const w=useWords(), [rows,show]=useState<Entry[]>([]),[error,fail]=useState("");
 const [tags,set]=useState(emptyTags),[rename,toggle]=useState(false),[busy,wait]=useState(false);
 const [exceptions,change]=useState<Record<number,string>>({});
 useEffect(()=>{
    if(paths.length>256){
      fail(w("Selecione até 256 arquivos por lote.","Select up to 256 files per batch.","Elige hasta 256 archivos por lote."));
      return;
    }
    let live=true;
   void (async()=>{
    const entries:Entry[]=[];
    for(const path of paths){
      if(!live)return;
      try{
        const format=path.split(".").pop()!.toLowerCase();
        if(!["mp3","m4a","mp4","mkv","webm","wav","aiff","flac","opus"].includes(format))throw Error();
        const asset=await invoke<Asset>("inspect_media",{path});
        await invoke("revoke_media",{token:asset.token});
        const original=(asset.streams as {format?:{tags?:Record<string,string>}})?.format?.tags??{};
        entries.push({asset,format,original:Object.fromEntries(Object.entries(original).map(([k,v])=>[k.toLowerCase()==="year"?"date":k.toLowerCase(),v]))});
      }catch(e){
        // The Workshop's own message when it has one (StudioError); the format hint otherwise.
        if(live)fail((studioError(e).message||w("Confira o formato e o acesso ao arquivo","Check the format and file access","Revisa el formato y el acceso"))+" · "+filename(path));
        return;
      }
    }
    if(live)show(entries);
   })();
   return ()=>{live=false};
 },[paths]);
 const plans=rows.map(({asset,format,original},i)=>{
   const artist=tags.artist||(tags.clear_tags.includes("artist")?"":original.artist);
   const title=tags.title||(tags.clear_tags.includes("title")?"":original.title);
   const base=rename&&title?[artist,title].filter(Boolean).join(" - "):filename(asset.path);
   return {...tags,tags_only:true,format,name:Array.from(safeStem(exceptions[i]??base)).slice(0,128).join(''),parts:[{asset:{...asset,streams:undefined},start:0,end:asset.duration}]};
 });
 const submit=async()=>{
   wait(true);fail("");
   try{
     const root=await open({directory:true});
     if(root){await invoke("queue_media",{plans,root});close()}
   }catch(e){fail(studioError(e).message||w("Não foi possível adicionar à fila.","Couldn't add to the queue.","No se pudo añadir a la cola."))}finally{wait(false)}
 };
 const invalid=!!tags.cover&&plans.some(p=>!["mp3","m4a","mp4","flac"].includes(p.format));
 return <Dialog.Root open onOpenChange={v=>{if(!v&&!busy)close()}}><Dialog.Portal>
   <Dialog.Overlay className="st-dim"/><Dialog.Content className="op-panel st-modal" aria-describedby={undefined}>
    <header><Dialog.Title className="font-display">{w("Editar metadados","Edit metadata","Editar metadatos")}</Dialog.Title>
      <Dialog.Close asChild><button aria-label={w("Fechar","Close","Cerrar")}><X size={16}/></button></Dialog.Close></header>
    <div className="st-body"><section>
      <Metadata tags={tags} originals={rows.map(r=>r.original)} change={patch=>set(t=>({...t,...patch}))} reset={()=>set(emptyTags)}/>
      {invalid&&<small role="alert">{w("Capa disponível em MP3, MP4, M4A e FLAC.","Covers require MP3, MP4, M4A or FLAC.","Portada solo en MP3, MP4, M4A y FLAC.")}</small>}
    </section><section>
      <b>{w("Novas cópias","New copies","Copias nuevas")} · {paths.length}</b>
      <small>{w("Os originais ficam intactos. Campos vazios mantêm os valores de cada arquivo.","Originals are preserved. Blank fields keep each file’s values.","Los originales se conservan. Los campos vacíos mantienen cada valor.")}</small>
      <Toggle checked={rename} onChange={toggle} label={w("Usar artista e título no nome","Name by artist and title","Nombrar por artista y título")}/>
      {plans.map((p,i)=><label key={i}>{i+1} · {p.format.toUpperCase()}<input spellCheck={false} autoCorrect="off" maxLength={128} value={exceptions[i]??p.name} onChange={e=>change({...exceptions,[i]:e.target.value})}/><small>{p.name}.{p.format}</small></label>)}
      {error&&<small role="alert">{error}</small>}
    </section></div>
    <footer><small>{w("Sem recodificar","No re-encoding","Sin recodificar")}</small><Button size="sm" disabled={invalid||busy||!plans.length||plans.some(p=>!p.name)} onClick={()=>void submit()}>{w("Escolher pasta e enfileirar","Choose a folder and queue","Elegir carpeta y encolar")}</Button></footer>
   </Dialog.Content></Dialog.Portal></Dialog.Root>;
}
