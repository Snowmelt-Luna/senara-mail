import { create } from "zustand";
import { invoke } from "@tauri-apps/api/core";

export interface AppSettings {
  closeToTray: boolean;
  density: "comfortable" | "compact";
  readingWidth: "normal" | "wide" | "full";
}

const isTauri = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

interface SettingsStore {
  settings: AppSettings;
  loaded: boolean;
  load: () => Promise<void>;
  setCloseToTray: (enabled: boolean) => Promise<void>;
  setAppearance: (density: AppSettings["density"], readingWidth: AppSettings["readingWidth"]) => Promise<void>;
  quit: () => Promise<void>;
}

export const useSettings = create<SettingsStore>((set) => ({
  settings: {
    closeToTray: true,
    density: "comfortable",
    readingWidth: "normal",
  },
  loaded: false,

  load: async () => {
    if (!isTauri) {
      set({ loaded: true });
      return;
    }
    try {
      const settings = await invoke<AppSettings>("get_settings");
      set({
        settings: {
          ...settings,
          density: settings.density === "compact" ? "compact" : "comfortable",
          readingWidth:
            settings.readingWidth === "wide" || settings.readingWidth === "full"
              ? settings.readingWidth
              : "normal",
        },
        loaded: true,
      });
    } catch {
      set({ loaded: true });
    }
  },

  setCloseToTray: async (enabled) => {
    if (!isTauri) {
      set((state) => ({
        settings: { ...state.settings, closeToTray: enabled },
      }));
      return;
    }
    try {
      const settings = await invoke<AppSettings>("set_close_to_tray", { enabled });
      set({ settings });
    } catch {
      // Keep the previous value when the backend rejects the write.
    }
  },

  setAppearance: async (density, readingWidth) => {
    set((state) => ({
      settings: { ...state.settings, density, readingWidth },
    }));
    if (!isTauri) return;
    try {
      const settings = await invoke<AppSettings>("set_appearance", {
        density,
        readingWidth,
      });
      set({ settings });
    } catch {
      // Keep the optimistic UI state.
    }
  },

  quit: async () => {
    if (!isTauri) return;
    await invoke("quit_app");
  },
}));
