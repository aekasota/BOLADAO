import React from "react";
import { Film, Music } from "../../ui/icons";
import type { MediaMode, ProbeResult } from "../../lib/ipc";
import { formatBytes, formatDuration } from "../../lib/format";
import { formatDate, useT } from "../../i18n";
import { Cover } from "../../ui/Cover";
import { uploadDay } from "./model";

/** Cover, title, author, date and the estimated size of what was analyzed. */
export const MediaCard = React.memo(function MediaCard({ probe, mode, estimate }: { probe: ProbeResult; mode: MediaMode; estimate: number | null }) {
  const t = useT();
  const day = uploadDay(probe.upload_date);
  const shape = mode === "audio" ? "square" : probe.is_portrait ? "portrait" : "wide";
  return (
    <div className="dl-media">
      <div className="dl-cover" data-shape={shape}>
        <Cover src={probe.thumb_url} data-fit={mode !== "audio" && probe.is_portrait ? "contain" : "cover"}>
          {mode === "audio" ? <Music size={28} aria-hidden="true" /> : <Film size={28} aria-hidden="true" />}
        </Cover>
        {probe.duration_s ? <span className="font-mono-num dl-cover-time">{formatDuration(probe.duration_s)}</span> : null}
      </div>
      <div className="dl-media-text">
        <div className="selectable dl-media-title">
          {probe.title}
        </div>
        <div className="dl-media-meta">
          {[probe.channel_or_artist, day !== null ? formatDate(day) : null].filter(Boolean).join(" · ")}
        </div>
        {estimate ? <div className="font-mono-num dl-media-size">{t.download.estimatedSize(formatBytes(estimate))}</div> : null}
      </div>
    </div>
  );
});
