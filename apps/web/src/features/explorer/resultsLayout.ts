import { useState } from 'react';
import { z } from 'zod';
import {
  readStoredJson,
  storageAreas,
  writeStoredJson,
} from '../../components/browserStorage';
import { resultsLayoutStorageKeyPrefix } from './constants';

/** How a blueprint's results are laid out. */
export const resultsLayouts = { table: 'table', board: 'board' } as const;
export type ResultsLayout =
  (typeof resultsLayouts)[keyof typeof resultsLayouts];

const preferenceSchema = z.object({
  layout: z.enum(resultsLayouts),
  /** The field the board groups by; its first choice when unset or gone. */
  groupBy: z.string().optional(),
});
type ResultsLayoutPreference = z.infer<typeof preferenceSchema>;

const defaultPreference: ResultsLayoutPreference = {
  layout: resultsLayouts.table,
};

const storageKey = (blueprintId: string) =>
  `${resultsLayoutStorageKeyPrefix}${blueprintId}`;

const stored = (blueprintId: string | undefined) => ({
  blueprintId,
  preference:
    (blueprintId &&
      readStoredJson(
        storageAreas.local,
        storageKey(blueprintId),
        preferenceSchema,
      )) ||
    defaultPreference,
});

/**
 * The layout a person chose for a blueprint's results, kept in this browser
 * like their column choices. It is not part of the search, so a saved or
 * shared search opens in each person's own layout. Without a blueprint, as
 * while one loads, it is the table.
 */
export const useResultsLayout = (blueprintId: string | undefined) => {
  const [state, setState] = useState(() => stored(blueprintId));
  if (state.blueprintId !== blueprintId) setState(stored(blueprintId));
  const change = (preference: ResultsLayoutPreference) => {
    if (!blueprintId) return;
    writeStoredJson(storageAreas.local, storageKey(blueprintId), preference);
    setState({ blueprintId, preference });
  };
  return [state.preference, change] as const;
};
