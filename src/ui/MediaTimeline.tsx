import React, {useEffect, useRef, useState} from "react";
import "./media-timeline.css";
import { clockTime } from "./clock";

export { clockTime };

type Marks={start:number;end:number};

/** Tenths only when the zoom puts marks less than 10 s apart and off whole seconds. */
export function tickPlaces(spacing:number,start:number):0|1{
  const whole=(n:number)=>Math.abs(n-Math.round(n))<0.05;
  return spacing<10&&!(whole(spacing)&&whole(start))?1:0;
}
type Props={
  cut:Marks & {asset:{duration:number;token?:string|null}};
  wave?:string;
  player:React.RefObject<HTMLVideoElement|null>;
  seek:(n:number)=>void;
  save:(p:Partial<Marks>)=>void;
  w:(pt:string,en:string,es:string)=>string;
  position:number;
  zoom:number;
  spread?:boolean;
  offset?:number;
  game?:boolean;
};
export function MediaTimeline({player,cut,position,zoom,seek,save,spread=false,offset=0,wave,w,game=false}:Props){
  const track=useRef<HTMLDivElement>(null);
  const [drag,preview]=useState<Partial<Marks>>({});
  const [still, setStill] = useState<{ x: number; at: number; src: string }>();
  const timer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  const thumb = useRef<HTMLVideoElement>(null);
  const hide = () => {
    clearTimeout(timer.current);
    setStill(undefined);
  };
  useEffect(() => {
    hide();
    return () => clearTimeout(timer.current);
  }, [game, zoom]);
  useEffect(() => {
    const v = thumb.current;
    if (v && still && v.readyState >= 1) v.currentTime = still.at;
  }, [still]);
  const origin = useRef<{ type: string; x: number; from: number; to: number } | undefined>(undefined);
  const a = cut.asset,
    d = a.duration,
    from = drag.start ?? cut.start,
    to = drag.end ?? cut.end;
  const percent = (n: number) => (n / d) * 100 + "%";
  useEffect(() => {
    const el = track.current;
    if (el) el.scrollLeft = (position / d) * el.scrollWidth - el.clientWidth / 2;
  }, [zoom]);
  const ticks = !a.token && d>=1000 ? 3 : 5;
  // Decimals in the app language: comma in PT and ES, point in EN.
  const separator = w(",", ".", ",");
  const spacing = d / (ticks * zoom);
  const places = tickPlaces(spacing, offset);
  function update(e: React.PointerEvent<HTMLDivElement>) {
    const root = e.currentTarget.getBoundingClientRect(),
      o = origin.current;
    if (!o || !e.isPrimary) return;
    // Preserve the pointer's offset inside the handle, even at low zoom.
    const x = ((e.clientX - root.left) / root.width) * d;
    const delta = x - o.x;
    if (o.type === "in") preview({ start: Math.max(0, Math.min(o.to - 0.01, o.from + delta)) });
    else if (o.type === "out") preview({ end: Math.min(d, Math.max(o.from + 0.01, o.to + delta)) });
    else if (o.type === "move") {
      const shift = Math.max(-o.from, Math.min(d - o.to, x - o.x));
      preview({ start: o.from + shift, end: o.to + shift });
    } else seek(Math.max(0,Math.min(d,x)));
  }
  function hover(e: React.PointerEvent<HTMLDivElement>) {
    // A swipe outside the handles scrolls the zoomed view. Only a tap seeks.
    if (!(spread && e.pointerType === "touch" && origin.current?.type === "seek")) update(e);
    const v = player.current,
      box = track.current;
    if (!a.token || !box || !v || !v.videoWidth || e.pointerType !== "mouse" || e.buttons || game || origin.current)
      return;
    clearTimeout(timer.current);
    const bounds = e.currentTarget.getBoundingClientRect();
    const x = Math.max(68, Math.min(box.clientWidth - 68, e.clientX - box.getBoundingClientRect().left));
    const at = Math.max(0, Math.min(d - 0.001, ((e.clientX - bounds.left) / bounds.width) * d));
    const src = v.currentSrc;
    if (src) timer.current = setTimeout(() => setStill({ x, at, src }), 140);
  }
  return (
    <div className="st-scrub">
      {still && !game && (
        <div className="st-frame font-mono-num" aria-hidden="true" style={{ left: still.x }}>
          <video
            ref={thumb}
            src={still.src}
            muted
            playsInline
            preload="metadata"
            tabIndex={-1}
            disablePictureInPicture
            disableRemotePlayback
            onLoadedMetadata={(e) => {
              e.currentTarget.currentTime = still.at;
            }}
            onError={hide}
          />
          {clockTime(offset+still.at, 2, separator)}
        </div>
      )}
      <div className="st-track" ref={track} onScroll={hide}>
        <div
          role="group"
          aria-label={w("Trecho", "Clip", "Corte")}
          className="timeline"
          style={{ width: zoom * 100 + "%" }}
          onPointerDown={(e) => {
            if(!e.isPrimary || e.button!==0) return;
            hide();
            const rect = e.currentTarget.getBoundingClientRect(),
              x = ((e.clientX - rect.left) / rect.width) * d;
            const type = (e.target as HTMLElement).dataset.handle || "seek";
            origin.current = { type, x, from, to };
            e.currentTarget.setPointerCapture(e.pointerId);
            if (type === "seek" && !(spread && e.pointerType === "touch")) update(e);
          }}
          onPointerMove={hover}
          onPointerLeave={hide}
          onPointerCancel={() => {
            origin.current = undefined;
            preview({});
          }}
          onLostPointerCapture={()=>{origin.current=undefined;preview({})}}
          onPointerUp={(e) => {
            if(!e.isPrimary)return;
            const o=origin.current;
            const box=e.currentTarget.getBoundingClientRect();
            if(o?.type==="seek" && spread && e.pointerType==="touch") seek(Math.max(0,Math.min(d,o.x)));
            else if(o?.type==="move" && Math.abs(e.clientX-box.left-(o.x/d)*box.width)<3) seek(o.x);
            else if (o && Object.keys(drag).length) save(drag);
            origin.current = undefined;
            preview({});
          }}
        >
          {wave && <div className="st-wave" style={{ WebkitMaskImage: "url(" + wave + ")", maskImage: "url(" + wave + ")" }} />}
          <div className="time-selection" style={{ left: percent(from), width: percent(to - from) }}>
            <div data-handle="move" />
          </div>
          {(["in", "out"] as const).map((k, i) => (
            <div
              key={k}
              data-handle={k}
              className="time-handle"
              style={{ left: !spread ? percent(i?to:from) : i
                ? "clamp(32px, "+percent(to)+", calc(100% - 12px))"
                : "clamp(12px, "+percent(from)+", calc(100% - 32px))" }}
              role="slider"
              tabIndex={0}
              aria-label={i ? w("Fim", "End", "Fin") : w("Início", "Start", "Inicio")}
              aria-valuenow={offset+(i ? to : from)}
              aria-valuemin={offset+(i?from+.01:0)}
              aria-valuemax={offset+(i?d:to-.01)}
              aria-valuetext={clockTime(offset+(i ? to : from), 2, separator)}
              onKeyDown={(e) => {
                if (!["ArrowLeft", "ArrowRight"].includes(e.key)) return;
                e.preventDefault();
                e.stopPropagation();
                const delta = (e.key === "ArrowLeft" ? -1 : 1) * (e.shiftKey ? 1 : 0.01);
                save(
                  i
                    ? { end: Math.max(from + 0.01, Math.min(d, to + delta)) }
                    : { start: Math.min(to - 0.01, Math.max(0, from + delta)) },
                );
              }}
            />
          ))}
          <i style={{ left: percent(position) }} />
          <div className="st-ticks font-mono-num">
            {Array.from({ length: ticks * zoom + 1 }, (_, i) => (
              <span key={i}>{clockTime(offset + spacing * i, places, separator)}</span>
            ))}
          </div>
        </div>
      </div>
    </div>
  );
}
