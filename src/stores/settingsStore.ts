import { create } from "zustand";
import { setNostalgia } from "../theme/nostalgia/active";
import { api, AppSettings, fallbackSettings, MediaMode, Preset } from "../lib/ipc";

/**
 * The folder a new download goes to today. A preset keeps the folder from when it was saved;
 * the current folders in Settings (or an active platform rule) win, as in the Download tab.
 */
export function rootFor(settings: AppSettings, mode: MediaMode, platform?: string) {
  const rule = settings.platform_rules.find((r) => r.enabled && r.platform === platform);
  return rule?.custom_root || (mode === "audio" ? settings.music_root : settings.video_root);
}

interface SettingsState {
  settings: AppSettings;
  presets: Preset[];
  loaded: boolean;
  loadSettings: () => Promise<void>;
  updateSettings: (patch: Partial<AppSettings>) => Promise<void>;
  refreshPresets: () => Promise<void>;
}

function applyDomTheme(s: AppSettings) {
  if (typeof document === "undefined") return;
  document.documentElement.setAttribute("data-theme", s.theme);
  setNostalgia(s.theme === "nostalgia");
  document.documentElement.setAttribute(
    "data-reduce-motion",
    s.reduce_motion ? "true" : "false"
  );
}

let writes = Promise.resolve();

export const useSettingsStore = create<SettingsState>((set, get) => ({
  settings: fallbackSettings(),
  presets: [],
  loaded: false,

  loadSettings: async () => {
    const [settings, presets] = await Promise.all([api.getSettings(), api.getPresets()]);
    applyDomTheme(settings);
    set({ settings, presets, loaded: true });
  },

  updateSettings: async (patch) => {
    const next: AppSettings = { ...get().settings, ...patch };
    applyDomTheme(next);
    set({ settings: next });
    const write = writes.then(() => api.saveSettings(patch));
    writes = write.catch(() => undefined);
    try {
      await write;
    } catch (error) {
      if (get().settings === next) await get().loadSettings();
      throw error;
    }
  },

  refreshPresets: async () => {
    const presets = await api.getPresets();
    set({ presets });
  },
}));
