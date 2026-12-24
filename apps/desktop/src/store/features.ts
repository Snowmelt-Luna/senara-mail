import { create } from "zustand";
import { api } from "../lib/api";

export const FEATURE_KEYS = [
  "threading",
  "rules",
  "signatures",
  "templates",
  "scheduledSend",
  "undoSend",
  "contactAutocomplete",
  "savedSearches",
  "commandPalette",
  "customShortcuts",
  "exports",
] as const;

export type FeatureKey = (typeof FEATURE_KEYS)[number];

export function toFrontendKey(rustKey: string): FeatureKey {
  return rustKey.replace(/_([a-z])/g, (_, ch: string) => ch.toUpperCase()) as FeatureKey;
}

export function toRustKey(frontendKey: FeatureKey): string {
  return frontendKey.replace(/[A-Z]/g, (ch) => `_${ch.toLowerCase()}`);
}

const ALL_ON: Record<FeatureKey, boolean> = {
  threading: true,
  rules: true,
  signatures: true,
  templates: true,
  scheduledSend: true,
  undoSend: true,
  contactAutocomplete: true,
  savedSearches: true,
  commandPalette: true,
  customShortcuts: true,
  exports: true,
};

interface FeatureState {
  flags: Record<FeatureKey, boolean>;
  loaded: boolean;
  load: () => Promise<void>;
  set: (key: FeatureKey, enabled: boolean) => Promise<void>;
  enabled: (key: FeatureKey) => boolean;
}

export const useFeatures = create<FeatureState>((set, get) => ({
  flags: { ...ALL_ON },
  loaded: false,
  load: async () => {
    try {
      const raw = await api.getFeatures();
      const flags: Record<FeatureKey, boolean> = { ...ALL_ON };
      for (const key of FEATURE_KEYS) {
        const rustKey = toRustKey(key);
        if (Object.prototype.hasOwnProperty.call(raw, rustKey)) {
          flags[key] = Boolean(raw[rustKey]);
        }
      }
      set({ flags, loaded: true });
    } catch {
      set({ loaded: true });
    }
  },
  set: async (key, enabled) => {
    set((state) => ({ flags: { ...state.flags, [key]: enabled } }));
    try {
      const raw = await api.setFeature(toRustKey(key), enabled);
      const flags: Record<FeatureKey, boolean> = { ...get().flags };
      for (const item of FEATURE_KEYS) {
        const rustKey = toRustKey(item);
        if (Object.prototype.hasOwnProperty.call(raw, rustKey)) {
          flags[item] = Boolean(raw[rustKey]);
        }
      }
      set({ flags });
    } catch {
      // Keep the optimistic UI state; retry on next launch.
    }
  },
  enabled: (key) => Boolean(get().flags[key]),
}));
