import { create } from "zustand";
import { api } from "../lib/api";
import type { ShortcutAction, ShortcutMap } from "../lib/types";
import { useFeatures } from "./features";

export const DEFAULT_SHORTCUTS: ShortcutMap = {
  next: "j",
  prev: "k",
  compose: "c",
  reply: "r",
  replyAll: "a",
  forward: "f",
  star: "s",
  search: "/",
};

export const SHORTCUT_ACTIONS: ShortcutAction[] = [
  "next",
  "prev",
  "compose",
  "reply",
  "replyAll",
  "forward",
  "star",
  "search",
];

interface ShortcutState {
  shortcuts: ShortcutMap;
  load: () => Promise<void>;
  rebind: (action: ShortcutAction, key: string) => Promise<void>;
  reset: () => Promise<void>;
  actionForKey: (key: string) => ShortcutAction | null;
}

export const useShortcuts = create<ShortcutState>((set, get) => ({
  shortcuts: { ...DEFAULT_SHORTCUTS },
  load: async () => {
    try {
      const saved = await api.getShortcuts();
      const merged: ShortcutMap = { ...DEFAULT_SHORTCUTS };
      for (const action of SHORTCUT_ACTIONS) {
        if (saved[action] && saved[action]!.length === 1) {
          merged[action] = saved[action]!;
        }
      }
      set({ shortcuts: merged });
    } catch {
      set({ shortcuts: { ...DEFAULT_SHORTCUTS } });
    }
  },
  rebind: async (action, key) => {
    const next = { ...get().shortcuts, [action]: key.toLowerCase() };
    set({ shortcuts: next });
    try {
      await api.setShortcuts(next);
    } catch {
      // Keep optimistic state; retry on next launch.
    }
  },
  reset: async () => {
    set({ shortcuts: { ...DEFAULT_SHORTCUTS } });
    try {
      await api.setShortcuts({});
    } catch {
      // Ignore persistence errors.
    }
  },
  actionForKey: (key) => {
    const map = useFeatures.getState().flags.customShortcuts
      ? get().shortcuts
      : DEFAULT_SHORTCUTS;
    const lower = key.toLowerCase();
    return (
      SHORTCUT_ACTIONS.find((action) => map[action].toLowerCase() === lower) ?? null
    );
  },
}));
