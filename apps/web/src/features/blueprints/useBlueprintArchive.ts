import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { recordQueryKeys } from '../records/queryKeys';
import { setBlueprintArchived } from './api';
import { isArchivedBlueprint } from './archivedBlueprints';
import { blueprintQueryKeys } from './queryKeys';
import { blueprintCatalogueOptions } from './queryOptions';
import type { Blueprint } from './schemas';

/**
 * Whether the blueprint is archived, from the catalogue (undefined until it
 * is known), and the mutation that toggles it.
 */
export const useBlueprintArchive = (
  blueprintId: string,
  { onChanged }: { onChanged: () => void },
) => {
  const queryClient = useQueryClient();
  const catalogue = useQuery(blueprintCatalogueOptions());
  const entry = catalogue.data?.find(({ id }) => id === blueprintId);
  const archived = entry && isArchivedBlueprint(entry);
  const toggle = useMutation({
    mutationFn: () => setBlueprintArchived(blueprintId, !archived),
    onSuccess: async (listing) => {
      onChanged();
      // The response is the catalogue entry; record pickers refetch theirs.
      queryClient.setQueryData<Blueprint[]>(
        blueprintQueryKeys.catalogue(),
        (blueprints) =>
          blueprints?.map((blueprint) =>
            blueprint.id === blueprintId ? listing : blueprint,
          ),
      );
      await queryClient.invalidateQueries({
        queryKey: recordQueryKeys.blueprints(),
      });
    },
  });
  return { archived, toggle };
};
