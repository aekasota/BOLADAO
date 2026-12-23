import React, { useMemo } from "react";
import { useT } from "../../i18n";
import { useAppStore } from "../../stores/appStore";
import { useQueueStore } from "../../stores/queueStore";
import { StripeProgress } from "../../ui/Primitives";

const ACTIVE = new Set(["downloading", "postprocessing", "workshop", "probing", "waiting_premiere"]);

/**
 * "Em andamento": up to three running jobs under Baixar. It alone follows the queue, so a
 * progress event (several per second while downloading) never renders the rest of the screen.
 */
export const ActiveJobs = React.memo(function ActiveJobs() {
  const t = useT();
  const setActiveTab = useAppStore((s) => s.setActiveTab);
  const jobs = useQueueStore((s) => s.jobs);
  const active = useMemo(() => jobs.filter((j) => ACTIVE.has(j.state)).slice(0, 3), [jobs]);
  if (!active.length) return null;
  return (
    <div className="dl-active" data-natal-ground="">
      <div className="dl-active-inner">
        <span className="font-display dl-active-title">{t.download.inProgress}</span>
        <div className="dl-active-list" style={{ gridTemplateColumns: `repeat(${active.length}, minmax(0, 1fr))` }}>
          {active.map((j) => (
            <button key={j.id} type="button" className="dl-active-job" onClick={() => setActiveTab("queue")}>
              <span className="dl-active-row">
                <span className="dl-active-name">{j.title}</span>
                {/* Whole percent, rounded down: 100% only when the job is done. */}
                <span className="font-mono-num dl-active-pct">{Math.floor(j.progress.pct * 100)}%</span>
              </span>
              <StripeProgress pct={j.progress.pct} state={j.state} speedBps={j.progress.speed_bps} height={6} />
            </button>
          ))}
        </div>
      </div>
    </div>
  );
});
