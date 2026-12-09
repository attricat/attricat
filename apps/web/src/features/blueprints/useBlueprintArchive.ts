import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { archiveBlueprint, restoreBlueprint } from './api';
import { isArchivedBlueprint } from './archivedBlueprints';
import { invalidateBlueprintLists } from './invalidateBlueprints';
import { blueprintCatalogueOptions } from './queryOptions';

/**
 * Whether the blueprint is archived, from the catalogue, and the mutation
 * that archives or restores it.
 */
export const useBlueprintArchive = (
  blueprintId: string,
  { onChanged }: { onChanged: () => void },
) => {
  const queryClient = useQueryClient();
  const catalogue = useQuery(blueprintCatalogueOptions());
  const entry = catalogue.data?.find(({ id }) => id === blueprintId);
  const archived = entry !== undefined && isArchivedBlueprint(entry);
  const change = useMutation({
    mutationFn: (archive: boolean) =>
      archive ? archiveBlueprint(blueprintId) : restoreBlueprint(blueprintId),
    onSuccess: async () => {
      onChanged();
      await invalidateBlueprintLists(queryClient, blueprintId);
    },
  });
  return { archived, known: entry !== undefined, change };
};
