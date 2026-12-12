import { blueprintMigrationBatchesOptions } from './queryOptions';
import { skipToken, useQuery } from '@tanstack/react-query';
import { getSafeBlueprintMigrationImpact } from './api';
import { revisionStatuses } from '../../api/revisionStatus';
import { hasActiveMigrationForVersion } from './migrationBatches';
import { blueprintQueryKeys } from './queryKeys';
import type { Blueprint } from './schemas';

/**
 * Loads migration batches and the server's verdict on whether records can be
 * migrated automatically from earlier published revisions to the latest one.
 */
export const useSafeBlueprintMigration = (
  blueprintId: string,
  revisions: readonly Blueprint[],
  /** False while the blueprint is unknown or cannot have records. */
  enabled = true,
) => {
  const latestPublished = revisions.find(
    (revision) => revision.status === revisionStatuses.published,
  );
  const targetVersion = latestPublished?.version;
  const sourceVersion =
    targetVersion === undefined
      ? undefined
      : revisions.find(
          (revision) =>
            revision.version < targetVersion &&
            revision.status === revisionStatuses.published,
        )?.version;
  const migrationBatches = useQuery({
    ...blueprintMigrationBatchesOptions(blueprintId),
    enabled,
  });
  const impact = useQuery({
    queryKey: blueprintQueryKeys.safeMigrationImpact(
      blueprintId,
      targetVersion ?? 0,
    ),
    queryFn:
      enabled && targetVersion !== undefined && sourceVersion !== undefined
        ? () => getSafeBlueprintMigrationImpact(blueprintId, targetVersion)
        : skipToken,
  });

  return {
    blockers: impact.data?.blockers ?? [],
    canStart: impact.data !== undefined && impact.data.blockers.length === 0,
    currentVersionMigrationActive: hasActiveMigrationForVersion(
      migrationBatches.data,
      targetVersion,
    ),
    impact: impact.data,
    migrationBatches,
    sourceVersion,
    targetVersion,
    // A failed impact request still explains why the action is unavailable.
    wasEvaluated: impact.isSuccess || impact.isError,
  };
};
