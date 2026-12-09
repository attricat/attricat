import type { QueryClient } from '@tanstack/react-query';
import { recordFormOptions } from './queryOptions';
import { valuesForForm } from './recordForm';

/** A record's saved field values in one context and the version they belong to. */
export type LatestRecordFields = {
  savedFields: Record<string, string>;
  updatedAt?: string;
};

/**
 * Reads `recordId` from the server again, bypassing the cache, and returns
 * its saved field values in `contextId`. The cache keeps the new read, so the
 * page shows it too.
 */
export const fetchLatestRecordFields = async (
  client: QueryClient,
  recordId: string,
  contextId: string | null,
): Promise<LatestRecordFields> => {
  const latest = await client.fetchQuery({
    ...recordFormOptions(recordId),
    staleTime: 0,
  });
  return {
    savedFields: valuesForForm(
      [...latest.blueprint.attributes, ...latest.reusable_attributes],
      [...latest.values, ...latest.reusable_values],
      contextId,
    ),
    updatedAt: latest.record.updated_at,
  };
};

/**
 * The pending fields another change clashes with: those whose saved value
 * moved from `baseline` to something other than the value pending here.
 */
export const conflictingFields = (
  pending: Readonly<Record<string, string>>,
  baseline: Readonly<Record<string, string>>,
  latest: Readonly<Record<string, string>>,
) =>
  Object.entries(pending)
    .filter(
      ([code, value]) =>
        (latest[code] ?? '') !== (baseline[code] ?? '') &&
        (latest[code] ?? '') !== value,
    )
    .map(([code]) => code);
