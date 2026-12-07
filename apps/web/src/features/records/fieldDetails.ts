import { z } from 'zod';
import { create } from 'zustand';
import {
  readStoredJson,
  storageAreas,
  writeStoredJson,
} from '../../components/browserStorage';

export const fieldDetailsStorageKey = 'attricat.records.field-details';

type FieldDetailsStore = {
  /** Whether each field shows its details button on record pages. */
  shown: boolean;
  setShown: (shown: boolean) => void;
};

/**
 * The record Actions menu's field details switch, remembered in this
 * browser for every record. Off by default: the buttons are for people
 * building or debugging a blueprint.
 */
export const useFieldDetailsStore = create<FieldDetailsStore>((set) => ({
  shown:
    readStoredJson(storageAreas.local, fieldDetailsStorageKey, z.boolean()) ??
    false,
  setShown: (shown) => {
    writeStoredJson(storageAreas.local, fieldDetailsStorageKey, shown);
    set({ shown });
  },
}));
