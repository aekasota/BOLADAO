import React, { useLayoutEffect, useRef, useState } from "react";

type Props<T> = {
  /** Below this many items the list renders directly (default 60). */
  min?: number;
  items: T[];
  rowKey: (item:T)=>string|number;
  estimate: number;
  gap?: number;
  children: (item:T)=>React.ReactNode;
};

// Keep natural row heights and tab order. A focused row stays mounted when the
// viewport moves away, along with its neighbours for Tab and Shift+Tab.
export function Windowed<T>(props:Props<T>){
  // Short lists render directly, still keyed by the item's stable key (never by position).
  if(props.items.length<(props.min??60)){
    const rows=props.items.map(item=><React.Fragment key={props.rowKey(item)}>{props.children(item)}</React.Fragment>);
    // The same distance between rows as in a long list.
    return props.gap?<div style={{display:"flex",flexDirection:"column",gap:props.gap}}>{rows}</div>:<>{rows}</>;
  }
  return <MeasuredRows {...props}/>;
}
function MeasuredRows<T>({items,rowKey,estimate,gap=0,children}:Props<T>){
  const root=useRef<HTMLDivElement>(null);
  const heights=useRef(new Map<string,number>());
  const [focus,setFocus]=useState<string>();
  // Unknown until the scroller is measured (before the first paint): no guessed height.
  const [viewport,setViewport]=useState<{top:number;bottom:number}|null>(null);
  const [,resize]=useState(0);
  useLayoutEffect(()=>{
    const el=root.current!;
    let scroller=el.parentElement!;
    while(scroller.parentElement&&!/auto|scroll/.test(getComputedStyle(scroller).overflowY))scroller=scroller.parentElement;
    let frame=0;
    const update=()=>{
      frame=0;
      const top=Math.floor(scroller.getBoundingClientRect().top-el.getBoundingClientRect().top);
      const bottom=top+scroller.clientHeight;
      setViewport(old=>old&&old.top===top&&old.bottom===bottom?old:{top,bottom});
    };
    const schedule=()=>{if(!frame)frame=requestAnimationFrame(update)};
    const observer=new ResizeObserver(schedule);
    observer.observe(scroller);
    observer.observe(el);
    for(let parent=el.parentElement;parent&&parent!==scroller;parent=parent.parentElement)observer.observe(parent);
    scroller.addEventListener("scroll",schedule,{passive:true});
    update();
    return ()=>{observer.disconnect();cancelAnimationFrame(frame);scroller.removeEventListener("scroll",schedule)};
  },[]);
  const keys=items.map(i=>String(rowKey(i)));
  const selected=focus===undefined?-10:keys.indexOf(focus);
  const positions=[0];
  for(const key of keys)positions.push(positions[positions.length-1]+(heights.current.get(key)??estimate)+gap);
  const nodes:React.ReactNode[]=[];
  for(let i=0;i<items.length;i++){
    if(Math.abs(i-selected)>1&&i!==0&&i!==items.length-1&&(!viewport||positions[i+1]<viewport.top-600||positions[i]>viewport.bottom+600))continue;
    nodes.push(<div key={keys[i]} data-row={keys[i]} style={{position:"absolute",left:0,right:0,top:positions[i],display:"flow-root"}}
      onFocusCapture={()=>setFocus(keys[i])} onBlurCapture={e=>{if(!e.currentTarget.contains(e.relatedTarget as Node|null))setFocus(undefined)}}>
      {children(items[i])}
    </div>);
  }
  useLayoutEffect(()=>{
    const observer=new ResizeObserver(entries=>{
      let changed=false;
      for(const entry of entries){
        const key=(entry.target as HTMLElement).dataset.row!;
        const height=entry.borderBoxSize?.[0]?.blockSize??entry.contentRect.height;
        if(height>0&&heights.current.get(key)!==height){heights.current.set(key,height);changed=true}
      }
      if(changed)resize(n=>n+1);
    });
    for(const child of root.current!.children)observer.observe(child);
    return ()=>observer.disconnect();
  });
  return <div data-windowed={items.length} ref={root} style={{height:positions[items.length]-gap,position:"relative",flexShrink:0}}>{nodes}</div>;
}
