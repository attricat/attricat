import { useQuery } from '@tanstack/react-query';
import { accessTargetKinds, capabilities } from '../auth/capabilities';
import { useAccess } from '../auth/useCan';
import { offeredBlueprints } from '../blueprints/archivedBlueprints';
import { recordBlueprintsOptions } from '../records/queryOptions';

/**
 * The blueprints a host-drawn picker offers: those the person may read
 * records of, by name, leaving archived ones out. Pending until both the
 * list and the access check answer.
 */
export const useReadableBlueprints = (enabled: boolean) => {
  const blueprints = useQuery({ ...recordBlueprintsOptions(), enabled });
  const offered = offeredBlueprints(blueprints.data ?? []);
  const access = useAccess(
    capabilities.recordsRead,
    accessTargetKinds.blueprint,
    offered.map((blueprint) => blueprint.id),
  );
  return {
    blueprints: offered
      .filter((blueprint) => access.can(blueprint.id))
      .sort((a, b) => a.name.localeCompare(b.name)),
    isPending: blueprints.isPending || access.isPending,
  };
};
