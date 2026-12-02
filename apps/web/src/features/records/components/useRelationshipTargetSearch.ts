import { useQueries } from '@tanstack/react-query';
import { searchRecords } from '../api';
import { recordQueryKeys } from '../queryKeys';
import { displayLabel, dropdownOptionLabel } from '../recordDisplay';
import type { RecordSearchFilter } from '../schemas';
import type { RelationshipTargetFilter } from './relationshipScope';

/** A record a relationship combobox offers. */
export type RelationshipTargetMatch = {
  blueprint: string;
  id: string;
  /** Sample data, which the option marks. */
  isSample: boolean;
  label: string;
};

/**
 * Searches the first page of each of `blueprints` for `query`, in order,
 * labelling each record by its blueprint's dropdown view. `filters` and
 * `valueFilters` narrow the targets, as in useRelationshipTargets.
 */
export const useRelationshipTargetSearch = (
  blueprints: readonly string[],
  query: string,
  enabled: boolean,
  filters?: readonly RelationshipTargetFilter[],
  valueFilters?: readonly RecordSearchFilter[],
) => {
  const results = useQueries({
    queries: blueprints.map((blueprint) => ({
      queryKey: recordQueryKeys.relationshipTargetMatches(
        blueprint,
        query,
        filters,
        valueFilters,
      ),
      queryFn: ({ signal }: { signal: AbortSignal }) =>
        searchRecords({
          blueprint,
          query,
          relationshipFilters: filters ? [...filters] : undefined,
          filters: valueFilters ? [...valueFilters] : undefined,
          signal,
        }),
      enabled,
    })),
  });
  const matches: RelationshipTargetMatch[] = results.flatMap(
    (result, index) => {
      const page = result.data;
      if (!page) return [];
      const views = page.blueprint.blueprint.views ?? {};
      return page.items.map((item) => ({
        blueprint: blueprints[index],
        id: item.id,
        isSample: item.is_sample,
        label:
          dropdownOptionLabel(item.preview, views) ??
          displayLabel(item.display, item.id),
      }));
    },
  );
  return {
    isFetching: results.some((result) => result.isFetching),
    matches,
  };
};
