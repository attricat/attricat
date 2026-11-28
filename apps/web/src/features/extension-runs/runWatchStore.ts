import { z } from 'zod';
import { create } from 'zustand';
import {
  readStoredJson,
  storageAreas,
  writeStoredJson,
} from '../../components/browserStorage';
import { maximumWatchedExtensionRuns } from './constants';

/** Where the tab keeps its watched runs, so a reload still announces them. */
const watchedRunsStorageKey = 'attricat.extension-runs.watched';

type WatchedRuns = {
  runIds: string[];
  /** Records whose host views reload when the run ends, by run ID. */
  records: Record<string, readonly string[]>;
};

const watchedRunsSchema = z.object({
  runIds: z.array(z.string()).max(maximumWatchedExtensionRuns),
  records: z.record(z.string(), z.array(z.string())),
});

type RunWatchStore = WatchedRuns & {
  watch: (runId: string, recordIds?: readonly string[]) => void;
  unwatch: (runId: string) => void;
};

const stored = (): WatchedRuns =>
  readStoredJson(
    storageAreas.session,
    watchedRunsStorageKey,
    watchedRunsSchema,
  ) ?? {
    runIds: [],
    records: {},
  };

const keep = ({ runIds, records }: WatchedRuns) => {
  writeStoredJson(storageAreas.session, watchedRunsStorageKey, {
    runIds,
    records,
  });
  return { runIds, records };
};

/**
 * Runs started in this tab. The host polls them until they finish and then
 * notifies the user, even after the starting extension frame has unmounted
 * or the page reloaded.
 */
export const useRunWatchStore = create<RunWatchStore>((set) => ({
  ...stored(),
  watch: (runId, recordIds = []) =>
    set((state) => {
      if (state.runIds.includes(runId)) return state;
      const runIds = [...state.runIds, runId].slice(
        -maximumWatchedExtensionRuns,
      );
      return keep({
        runIds,
        records: Object.fromEntries(
          Object.entries({ ...state.records, [runId]: recordIds }).filter(
            ([id]) => runIds.includes(id),
          ),
        ),
      });
    }),
  unwatch: (runId) =>
    set((state) =>
      keep({
        runIds: state.runIds.filter((id) => id !== runId),
        records: Object.fromEntries(
          Object.entries(state.records).filter(([id]) => id !== runId),
        ),
      }),
    ),
}));
