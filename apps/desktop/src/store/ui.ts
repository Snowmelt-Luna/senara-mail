import { create } from "zustand";
import type { LanguageSetting } from "../i18n";

const STORAGE_KEY = "senara.language";

function loadLanguage(): LanguageSetting {
  try {
    if (typeof localStorage === "undefined") return "system";
    const stored = localStorage.getItem(STORAGE_KEY);
    if (stored === "zh-CN" || stored === "en-US" || stored === "system") {
      return stored;
    }
  } catch {
    // Ignore storage errors (private mode / disabled storage).
  }
  return "system";
}

interface UiState {
  language: LanguageSetting;
  setLanguage: (language: LanguageSetting) => void;
}

export const useUi = create<UiState>((set) => ({
  language: loadLanguage(),
  setLanguage: (language) => {
    try {
      if (typeof localStorage !== "undefined") {
        localStorage.setItem(STORAGE_KEY, language);
      }
    } catch {
      // Preference just won't persist this session.
    }
    set({ language });
  },
}));
