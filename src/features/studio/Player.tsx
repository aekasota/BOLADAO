import { Playback } from "./Playback";
import React, { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { LibraryEntry } from "../../lib/ipc";
import { Asset, studioError } from "./model";
import { useWords } from "../../i18n/words";
import { PLATFORM } from "../../lib/platform";
import { useNostalgia } from "../../theme/nostalgia/active";

const Visualizer = React.lazy(() => import("../../theme/nostalgia/Visualizer").then((m) => ({ default: m.Visualizer })));

export function Player({
  entry,
  entries,
  select,nextPage,
}: {
  entry: LibraryEntry;
  entries: LibraryEntry[];
  select: (v: LibraryEntry) => void;
  nextPage?:()=>void;
}) {
  const w = useWords(),
    video = useRef<HTMLVideoElement>(null);
  const [asset, load] = useState<Asset>(),
    // The backend's own message, already in the app language; null = no failure.
    [error, fail] = useState<string | null>(null);
  useEffect(() => {
    let live = true,
      token: string | undefined;
    const pause = () => video.current?.pause();
    window.addEventListener("boladao-studio", pause);
    void invoke<Asset>("inspect_media", { path: entry.primary_path })
      .then((a) => {
        if (live) {
          token = a.token;
          load(a);
        } else void invoke("revoke_media", { token: a.token });
      })
      .catch((e) => {
        if (live) fail(studioError(e).message);
      });
    return () => {
      live = false;
      pause();
      if (token) void invoke("revoke_media", { token });
      window.removeEventListener("boladao-studio", pause);
    };
  }, [entry.primary_path]);
  const nostalgia = useNostalgia() && PLATFORM === "windows";
  const items = entries.filter((e) => e.file_exists),
    idx = items.findIndex((i) => i.id === entry.id);
  return (
    <div className="library-player">
      {error !== null ? (
        <small role="alert">
          {error ||
            w(
              "Prévia indisponível. Use Abrir arquivo.",
              "Preview unavailable. Use Open file.",
              "Vista previa no disponible. Usa Abrir archivo.",
            )}
        </small>
      ) : (
        asset && (
          <>
            <Playback
              asset={asset}
              mediaRef={video}
              preload="metadata"
              heading={entry.title}
              detail={[entry.channel_or_artist,entry.format_badge].filter(Boolean).join(" · ")}
              wave={entry.waveform_url??undefined}
              artwork={entry.thumb_url??undefined}
              visual={nostalgia && (
                <React.Suspense fallback={<div className="nos-visual"><div className="nos-visual-screen" /><div className="nos-visual-bar" /></div>}>
                  <Visualizer mediaRef={video} />
                </React.Suspense>
              )}
              navigation={{
                previous:idx>0?()=>select(items[idx-1]):undefined,
                next:idx<0?undefined:items[idx+1]?()=>select(items[idx+1]):nextPage
              }}
            />
          </>
        )
      )}
    </div>
  );
}
