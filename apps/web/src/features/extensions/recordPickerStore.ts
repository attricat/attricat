import { create } from 'zustand';
import { extensionProtocolErrors } from './constants';

/** The blueprint a picker is restricted to, as the caller named it. */
export type RecordPickerBlueprint = { id: string; code: string; name: string };

/** What the host asks the person, after the broker validated the request. */
export type RecordPickerRequest = {
  /** The extension's title, or none for the host's own. */
  title?: string;
  /** Unset: the person picks one of the blueprints they may read first. */
  blueprint?: RecordPickerBlueprint;
  /** Also asks which context the record is seen from. */
  context: boolean;
};

/** The record the person chose, as the calling contribution receives it. */
export type RecordPick = {
  record_id: string;
  blueprint: { id: string; code: string; version: number; name: string };
  label: string;
  context_id?: string;
};

type PendingPick = RecordPickerRequest & {
  resolve: (pick: RecordPick | null) => void;
};

type RecordPickerStore = {
  /** Set from the call's start, while its request is still being checked. */
  busy: boolean;
  pending: PendingPick | null;
  /**
   * Opens the picker once `prepare` has checked the request, and resolves
   * with the person's choice, or `null` when they cancel. Rejects while
   * another picker is open or being prepared.
   */
  pick: (
    prepare: () => Promise<RecordPickerRequest>,
  ) => Promise<RecordPick | null>;
  answer: (pick: RecordPick | null) => void;
};

/**
 * The single host-drawn record picker. Only one is open at a time, and only
 * the call that opened it receives the answer.
 */
export const useRecordPickerStore = create<RecordPickerStore>((set, get) => ({
  busy: false,
  pending: null,
  pick: async (prepare) => {
    if (get().busy) throw new Error(extensionProtocolErrors.recordPickerOpen);
    set({ busy: true });
    let request: RecordPickerRequest;
    try {
      request = await prepare();
    } catch (error) {
      set({ busy: false });
      throw error;
    }
    return new Promise<RecordPick | null>((resolve) =>
      set({ pending: { ...request, resolve } }),
    );
  },
  answer: (pick) => {
    get().pending?.resolve(pick);
    set({ busy: false, pending: null });
  },
}));
