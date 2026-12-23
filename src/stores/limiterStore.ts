import { create } from "zustand";
import { BandwidthProfile, GameModeStatus, LimiterStatsPayload } from "../lib/ipc";

interface LimiterState {
  stats: LimiterStatsPayload;
  gameMode: GameModeStatus;
  setStats: (stats: LimiterStatsPayload) => void;
  setGameMode: (gameMode: GameModeStatus) => void;
}

/** limiter:stats arrives every tick; an unchanged payload keeps the same object, so nothing re-renders. */
export function sameStats(a: LimiterStatsPayload, b: LimiterStatsPayload): boolean {
  if (
    a.speed_bps !== b.speed_bps ||
    a.limit_bps !== b.limit_bps ||
    a.profile !== b.profile ||
    a.peak_7d_bps !== b.peak_7d_bps ||
    a.proxy_port !== b.proxy_port ||
    a.fallback_mode !== b.fallback_mode ||
    a.game_mode_override_active !== b.game_mode_override_active
  )
    return false;
  const x = a.sparkline_60s,
    y = b.sparkline_60s;
  if (x === y) return true;
  if (!x || !y || x.length !== y.length) return false;
  for (let i = 0; i < x.length; i++) if (x[i] !== y[i]) return false;
  return true;
}

export const useLimiterStore = create<LimiterState>((set) => ({
  stats: {
    speed_bps: 0,
    limit_bps: 0,
    profile: "unlimited" as BandwidthProfile,
    peak_7d_bps: 0,
    sparkline_60s: new Array(60).fill(0),
    proxy_port: null,
    fallback_mode: false,
    game_mode_override_active: false,
  },
  gameMode: {
    active: false,
    override_mode: "auto",
    reason: null,
  },
  setStats: (stats) => set((s) => (sameStats(s.stats, stats) ? s : { stats })),
  setGameMode: (gameMode) => set({ gameMode }),
}));
