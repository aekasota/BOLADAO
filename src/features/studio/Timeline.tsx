import React, { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { useLimiterStore } from "../../stores/limiterStore";
import { Cut } from "./model";
import { useWords } from "../../i18n/words";
type Props = {
  player: React.RefObject<HTMLVideoElement | null>;
  cut: Pick<Cut,"start"|"end">&{asset:Pick<Cut["asset"],"duration"|"token"|"audio">};
  offset?:number;
  spread?:boolean;
  position: number;
  zoom: number;
  audioIndex?:number;
  seek: (n: number) => void;
  save: (p: Partial<Cut>) => void;
};
import { MediaTimeline } from "../../ui/MediaTimeline";

export function Timeline(props: Props) {
  const w = useWords();
  const [wave, setWave] = useState("");
  const game = useLimiterStore((s) => s.gameMode.active);
  const {cut:{asset:a},audioIndex=0}=props;
  useEffect(() => {
    setWave("");
    if (game || !a.token || !a.audio.length) return;
    let live = true;
    const requestId=crypto.randomUUID();
    void invoke<string>("wave_preview", { token: a.token, audioIndex, requestId })
      .then((s) => { if(live)setWave(s) })
      .catch(() => { if(live)setWave("") });
    return () => {
      live = false;
      void invoke("cancel_wave",{requestId}).catch(()=>{});
    };
  }, [a.token, audioIndex, game]);
  return <MediaTimeline {...props} wave={wave} game={game} w={w} />;
}
