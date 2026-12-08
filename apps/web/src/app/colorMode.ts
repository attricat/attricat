import { create } from 'zustand';
import { colorModes, type DesignMode } from './theme';
import {
  readStored,
  writeStored,
  storageAreas,
} from '../components/browserStorage';

const storageKey = 'attricat.color-mode';

const savedMode = (): DesignMode | null => {
  const value = readStored(storageAreas.local, storageKey);
  return colorModes.find((mode) => mode === value) ?? null;
};

type ColorModeStore = {
  preference: DesignMode | null;
  /**
   * Applies the mode and remembers it in this browser, so the sign-in page
   * and the first paint match. `useChooseColorMode` also saves it to the
   * account.
   */
  setPreference: (mode: DesignMode) => void;
};

export const useColorMode = create<ColorModeStore>((set) => ({
  preference: savedMode(),
  setPreference: (mode) => {
    writeStored(storageAreas.local, storageKey, mode);
    set({ preference: mode });
  },
}));
