import { useMutation, useQueryClient } from '@tanstack/react-query';
import { useCallback, useEffect, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { errorMessage } from '../../api/errors';
import { ApiRequestError } from '../../api/request';
import { useToast } from '../../components/useToast';
import { updateRecord, type Attribute } from './api';
import {
  conflictResolutions,
  fieldSaveStates,
  MAX_AUTOMATIC_REBASES,
  RECENT_SAVE_DURATION_MS,
  STALE_RECORD_ERROR_CODE,
  type ConflictResolution,
  type FieldSaveState,
} from './constants';
import type { FieldEditRules } from './recordForm';
import {
  conflictingFields,
  fetchLatestRecordFields,
  type LatestRecordFields,
} from './latestRecordFields';
import { fieldSaveRequest } from './recordFieldSaves';
import { invalidateRecord } from './invalidateRecord';
import { useLatestCallback } from '../../components/useLatestCallback';

type Options = {
  recordId: string;
  contextId: string | null;
  /** Attributes the user may change in this context. */
  attributes: readonly Attribute[];
  /** The server's saved field values of this context. */
  savedFields: Readonly<Record<string, string>>;
  /** The server's version of the record that `savedFields` belong to. */
  updatedAt?: string;
  fieldRules?: ReadonlyMap<string, FieldEditRules>;
  /** Called when changes start or stop waiting to be saved. */
  onPendingChange?: (pending: boolean) => void;
};

type State = {
  /** The version `saved` belongs to; saves are made against it. */
  version?: string;
  saved: Record<string, string>;
  pending: Record<string, string>;
  saving: boolean;
  /** Fields of the save that is running. */
  sending: readonly string[];
  /** The last save's fields and their values before it, while it is recent. */
  lastSave: { previous: Readonly<Record<string, string>> } | null;
  /** Whether a change has been saved since the fields opened. */
  savedAny: boolean;
  error: Error | null;
  conflict: boolean;
  /** Pending fields that another change set to a different value. */
  conflicted: readonly string[];
};

const isStaleRecord = (error: unknown) =>
  error instanceof ApiRequestError && error.code === STALE_RECORD_ERROR_CODE;

const isNewer = (candidate?: string, baseline?: string) =>
  candidate !== undefined &&
  (baseline === undefined || Date.parse(candidate) > Date.parse(baseline));

const isNotOlder = (candidate?: string, baseline?: string) =>
  candidate !== undefined &&
  (baseline === undefined || Date.parse(candidate) >= Date.parse(baseline));

/**
 * Saves committed field values one request at a time, each against the
 * version the previous save produced. A rejected change stays pending and is
 * resent with the next commit, so values that are only valid together (for
 * example several missing required fields) can be filled one by one.
 */
export const useRecordFieldSaves = ({
  recordId,
  contextId,
  attributes,
  savedFields,
  updatedAt,
  fieldRules,
  onPendingChange,
}: Options) => {
  const client = useQueryClient();
  const { t } = useTranslation();
  const { show } = useToast();
  const [state, setState] = useState<State>(() => ({
    version: updatedAt,
    saved: { ...savedFields },
    pending: {},
    saving: false,
    sending: [],
    lastSave: null,
    savedAny: false,
    error: null,
    conflict: false,
    conflicted: [],
  }));
  // The queue runs outside render: event handlers and the save loop read and
  // write these refs, and React state mirrors them for render.
  const current = useRef(state);
  const inFlight = useRef<Readonly<Record<string, string>> | null>(null);
  // Stale saves resent in a row on the latest values.
  const rebases = useRef(0);
  const active = useRef(true);
  useEffect(() => {
    active.current = true;
    return () => {
      active.current = false;
    };
  }, []);
  // What the latest commit knew about the editable attributes.
  const request = useRef({ attributes, fieldRules });
  // The save loop outlives the render that started it.
  const reportPending = useLatestCallback((pending: boolean) =>
    onPendingChange?.(pending),
  );

  const publish = (next: Partial<State>) => {
    const wasPending = Object.keys(current.current.pending).length > 0;
    current.current = { ...current.current, ...next };
    setState(current.current);
    const isPending = Object.keys(current.current.pending).length > 0;
    if (wasPending !== isPending) reportPending(isPending);
  };

  /** With nothing left to save, a failure other than a conflict is over. */
  const settledFailure = (
    pending: Readonly<Record<string, string>>,
  ): Partial<State> =>
    Object.keys(pending).length === 0 && !current.current.conflict
      ? { error: null }
      : {};

  // While idle, a newer server version (another editor, an attachment, a file
  // upload) is the baseline instead of a conflict. Render shows it; the next
  // commit adopts it. The same version counts too: a save can change other
  // fields in its transaction, as voiding an approval moves the status, and
  // only the refetch that follows it shows them. Until that refetch arrives
  // the server's version is older, so `saved` keeps the values just saved.
  const idle =
    !state.saving && !state.conflict && Object.keys(state.pending).length === 0;
  const serverIsCurrent = idle && isNotOlder(updatedAt, state.version);
  const adoptServerVersion = () => {
    const { pending, conflict } = current.current;
    if (
      inFlight.current ||
      conflict ||
      Object.keys(pending).length > 0 ||
      !isNotOlder(updatedAt, current.current.version)
    )
      return;
    publish({ version: updatedAt, saved: { ...savedFields } });
  };

  const readLatest = async (): Promise<LatestRecordFields | undefined> => {
    try {
      return await fetchLatestRecordFields(client, recordId, contextId);
    } catch {
      // Without the latest values every pending field is shown as clashing.
      return undefined;
    }
  };

  const flush = async (): Promise<void> => {
    const { pending, saved, conflict, version } = current.current;
    if (inFlight.current || conflict || Object.keys(pending).length === 0)
      return;
    const batch = { ...pending };
    inFlight.current = batch;
    const sentVersion = version;
    publish({ saving: true, sending: Object.keys(batch) });
    try {
      const record = await updateRecord(recordId, {
        ...(version ? { expected_updated_at: version } : {}),
        ...fieldSaveRequest(
          request.current.attributes,
          batch,
          saved,
          contextId,
          request.current.fieldRules,
        ),
      });
      // A value changed again while this save ran stays pending.
      const remaining = Object.fromEntries(
        Object.entries(current.current.pending).filter(
          ([code, value]) => batch[code] !== value,
        ),
      );
      inFlight.current = null;
      rebases.current = 0;
      // A file change noted while this save ran may be newer than its result.
      const noted = current.current.version;
      publish({
        version: isNewer(noted, record.updated_at)
          ? noted
          : (record.updated_at ?? noted),
        saved: { ...current.current.saved, ...batch },
        pending: remaining,
        saving: false,
        sending: [],
        lastSave: {
          // A batch chained after a still-recent save extends what undo puts
          // back; the earlier save's values come first.
          previous: {
            ...Object.fromEntries(
              Object.keys(batch).map((code) => [code, saved[code] ?? '']),
            ),
            ...current.current.lastSave?.previous,
          },
        },
        savedAny: true,
        error: null,
      });
      void invalidateRecord(client, recordId);
      return flush();
    } catch (error) {
      // This editor's own file change moved the version while the save ran;
      // resend against it instead of reporting another editor's change.
      if (isStaleRecord(error) && current.current.version !== sentVersion) {
        inFlight.current = null;
        publish({ saving: false, sending: [] });
        return flush();
      }
      const conflict = isStaleRecord(error);
      // The record moved on: someone else, or an extension recalculating
      // fields after this editor's last save. Read it again; while that runs
      // the save still counts as in flight, so further commits wait.
      const latest = conflict ? await readLatest() : undefined;
      inFlight.current = null;
      const clashing = latest
        ? conflictingFields(current.current.pending, saved, latest.savedFields)
        : [];
      if (
        latest &&
        clashing.length === 0 &&
        rebases.current < MAX_AUTOMATIC_REBASES
      ) {
        // None of the pending fields changed there: show the latest values
        // in every other field and resend on top of them.
        rebases.current += 1;
        publish({
          version: latest.updatedAt,
          saved: { ...latest.savedFields },
          // A change that is already saved there has nothing left to send.
          pending: Object.fromEntries(
            Object.entries(current.current.pending).filter(
              ([code, value]) => (latest.savedFields[code] ?? '') !== value,
            ),
          ),
          saving: false,
          sending: [],
        });
        return flush();
      }
      rebases.current = 0;
      // Without the latest values, or for a record that kept changing in
      // other fields, the conflict is about every pending field.
      const conflicted =
        clashing.length > 0 ? clashing : Object.keys(current.current.pending);
      const failure = error instanceof Error ? error : new Error(String(error));
      publish({
        saving: false,
        sending: [],
        error: failure,
        conflict,
        conflicted: conflict ? conflicted : [],
        // Fields without a pending change show the latest values while the
        // user chooses what to do with the ones that clash.
        ...(latest && {
          version: latest.updatedAt,
          saved: { ...latest.savedFields },
        }),
      });
      // Saves finish after leaving the record, with nothing left to show this.
      if (!active.current)
        show({
          message: t('records.saveFailedAfterLeaving', {
            message: errorMessage(failure),
          }),
          severity: 'error',
        });
      // Another editor's values are shown beside this editor's changes.
      if (conflict) void invalidateRecord(client, recordId);
    }
  };

  const commitMany = (values: Readonly<Record<string, string>>) => {
    request.current = { attributes, fieldRules };
    adoptServerVersion();
    const { saved, pending } = current.current;
    const next = { ...pending };
    for (const [code, value] of Object.entries(values)) {
      // Returning to the saved value cancels a change that is not yet sent.
      if (value === saved[code] && inFlight.current?.[code] === undefined)
        delete next[code];
      else next[code] = value;
    }
    // A new change supersedes what the last save could undo.
    publish({ pending: next, lastSave: null, ...settledFailure(next) });
    void flush();
  };

  // A save can be undone only while it is recent, and for as long as the
  // user is on its undo control.
  const undoHolds = useRef(0);
  const lastSaveExpired = useRef(false);
  const expireLastSave = useCallback(() => {
    lastSaveExpired.current = false;
    current.current = { ...current.current, lastSave: null };
    setState(current.current);
  }, []);
  useEffect(() => {
    if (!state.lastSave) return;
    lastSaveExpired.current = false;
    const timer = setTimeout(() => {
      if (undoHolds.current > 0) lastSaveExpired.current = true;
      else expireLastSave();
    }, RECENT_SAVE_DURATION_MS);
    return () => clearTimeout(timer);
  }, [state.lastSave, expireLastSave]);
  const holdLastSave = useCallback(
    (held: boolean) => {
      undoHolds.current += held ? 1 : -1;
      if (undoHolds.current === 0 && lastSaveExpired.current) expireLastSave();
    },
    [expireLastSave],
  );

  return {
    /** Saved values overlaid with changes that are not saved yet. */
    fields: {
      ...(serverIsCurrent ? savedFields : state.saved),
      ...state.pending,
    },
    pending: state.pending,
    saving: state.saving,
    savedAny: state.savedAny,
    /** Whether a field's change is being saved, was just saved, or failed. */
    fieldState: (code: string): FieldSaveState | undefined =>
      state.sending.includes(code)
        ? fieldSaveStates.saving
        : state.error && state.pending[code] !== undefined
          ? fieldSaveStates.unsaved
          : state.lastSave && code in state.lastSave.previous
            ? fieldSaveStates.saved
            : undefined,
    /** The fields the last save changed, while it can be undone. */
    lastSaveFields: Object.keys(state.lastSave?.previous ?? {}),
    /** Keeps the last save undoable while `held`; calls must pair. */
    holdLastSave,
    /** Puts back the values the last save replaced, as a new save. */
    undoLastSave: () => {
      const last = current.current.lastSave;
      if (last) commitMany(last.previous);
    },
    error: state.error,
    conflict: state.conflict,
    /** The pending fields the conflict is about. */
    conflictedFields: state.conflicted,
    commit: (code: string, value: string) => commitMany({ [code]: value }),
    commitMany,
    /** Drops an unsaved change and shows the saved value again. */
    revert: (code: string) => {
      const pending = { ...current.current.pending };
      delete pending[code];
      publish({ pending, ...settledFailure(pending) });
    },
    /** Resends pending changes, for example after a network failure. */
    retry: () => {
      request.current = { attributes, fieldRules };
      publish({ error: null });
      void flush();
    },
    /** Moves the version forward after a change saved elsewhere (files). */
    noteRecordUpdated: (nextUpdatedAt: string) => {
      // Uploads finish in any order; an older result never moves it back.
      if (isNewer(nextUpdatedAt, current.current.version))
        publish({ version: nextUpdatedAt });
    },
    /**
     * Continues after another editor's change: rebases on the latest saved
     * values and either resends or discards this editor's pending changes.
     */
    resolveConflict: (
      resolution: ConflictResolution,
      latest: LatestRecordFields,
    ) => {
      request.current = { attributes, fieldRules };
      const pending =
        resolution === conflictResolutions.useTheirs
          ? {}
          : Object.fromEntries(
              Object.entries(current.current.pending).filter(
                ([code, value]) => latest.savedFields[code] !== value,
              ),
            );
      publish({
        version: latest.updatedAt,
        saved: { ...latest.savedFields },
        pending,
        error: null,
        conflict: false,
        conflicted: [],
      });
      void flush();
    },
  };
};

/**
 * Continues after another editor's change to `recordId`: reads the record's
 * latest saved values in `contextId` and resolves the conflict with them.
 */
export const useConflictChoice = (
  recordId: string,
  contextId: string | null,
  resolveConflict: ReturnType<typeof useRecordFieldSaves>['resolveConflict'],
) => {
  const client = useQueryClient();
  return useMutation({
    meta: { toast: false },
    mutationFn: async (resolution: ConflictResolution) =>
      resolveConflict(
        resolution,
        await fetchLatestRecordFields(client, recordId, contextId),
      ),
  });
};
