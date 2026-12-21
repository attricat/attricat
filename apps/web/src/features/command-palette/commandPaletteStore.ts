import { create } from 'zustand';

type CommandPaletteStore = {
  open: boolean;
  setOpen: (open: boolean) => void;
};

/** Whether the command palette is open, for whatever opens it. */
export const useCommandPaletteStore = create<CommandPaletteStore>((set) => ({
  open: false,
  setOpen: (open) => set({ open }),
}));
