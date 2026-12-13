import { create } from 'zustand';
import { extensionProtocolErrors } from './constants';

/** The blueprint a picker is restricted to, as the caller named it. */
export type RecordPickerBlueprint = { id: string; code: string; name: string };

/** The kinds of host-drawn picker an extension can open. */
export const pickerKinds = {
  record: 'record',
  blueprint: 'blueprint',
} as const;

/** What the record picker asks the person, after the broker validated it. */
export type RecordPickerRequest = {
  kind: typeof pickerKinds.record;
  /** The extension's title, or none for the host's own. */
  title?: string;
  /** Unset: the person picks one of the blueprints they may read first. */
  blueprint?: RecordPickerBlueprint;
  /** Also asks which context the record is seen from. */
  context: boolean;
};

/** What the blueprint picker asks the person. */
export type BlueprintPickerRequest = {
  kind: typeof pickerKinds.blueprint;
  /** The extension's title, or none for the host's own. */
  title?: string;
};

export type PickerRequest = RecordPickerRequest | BlueprintPickerRequest;

/** The record the person chose, as the calling contribution receives it. */
export type RecordPick = {
  record_id: string;
  blueprint: { id: string; code: string; version: number; name: string };
  label: string;
  context_id?: string;
};

/**
 * The blueprint the person chose, as the calling contribution receives it.
 * `version` is its current published revision.
 */
export type BlueprintPick = {
  id: string;
  code: string;
  name: string;
  version: number;
};

/** What a picker of the request's kind answers with. */
export type PickerAnswer<Request extends PickerRequest> =
  Request extends RecordPickerRequest ? RecordPick : BlueprintPick;

type PendingPick = PickerRequest & {
  resolve: (pick: RecordPick | BlueprintPick | null) => void;
};

type PickerStore = {
  /** Set from the call's start, while its request is still being checked. */
  busy: boolean;
  pending: PendingPick | null;
  /**
   * Opens the picker once `prepare` has checked the request, and resolves
   * with the person's choice, or `null` when they cancel. Rejects while
   * another picker, of either kind, is open or being prepared.
   */
  pick: <Request extends PickerRequest>(
    prepare: () => Promise<Request>,
  ) => Promise<PickerAnswer<Request> | null>;
  answer: (pick: RecordPick | BlueprintPick | null) => void;
};

/**
 * The single host-drawn picker. Only one is open at a time, and only the
 * call that opened it receives the answer.
 */
export const usePickerStore = create<PickerStore>((set, get) => ({
  busy: false,
  pending: null,
  pick: async <Request extends PickerRequest>(
    prepare: () => Promise<Request>,
  ) => {
    if (get().busy) throw new Error(extensionProtocolErrors.pickerOpen);
    set({ busy: true });
    let request: Request;
    try {
      request = await prepare();
    } catch (error) {
      set({ busy: false });
      throw error;
    }
    return new Promise<PickerAnswer<Request> | null>((resolve) =>
      set({
        pending: {
          ...request,
          // The dialog drawn for `request.kind` answers with that kind.
          resolve: resolve as PendingPick['resolve'],
        },
      }),
    );
  },
  answer: (pick) => {
    get().pending?.resolve(pick);
    set({ busy: false, pending: null });
  },
}));
