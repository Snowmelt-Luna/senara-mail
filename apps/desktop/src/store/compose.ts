import { create } from "zustand";
import type { ComposeDraftState } from "../lib/compose";

interface ComposeStore {
  draft: ComposeDraftState | null;
  open: (draft: ComposeDraftState) => void;
  close: () => void;
}

export const useCompose = create<ComposeStore>((set) => ({
  draft: null,
  open: (draft) => set({ draft }),
  close: () => set({ draft: null }),
}));
