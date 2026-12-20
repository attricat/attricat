import {
  createBlueprintRevision,
  getSafeBlueprintMigrationImpact,
  listBlueprintMigrationBatches,
  publishBlueprintRevision,
  startSafeBlueprintMigrationBatch,
} from './api';
import { hasActiveMigrationForVersion } from './migrationBatches';

/** How often, and for how long, adding a field waits for records to move. */
const MIGRATION_WAIT_INTERVAL_MS = 1_000;
const MIGRATION_WAIT_ATTEMPTS = 15;

/** What happened to the records of earlier revisions. */
export const quickAddMigrations = {
  /** Every record is on the new revision. */
  done: 'done',
  /** The records are still moving; the Explorer shows them as they arrive. */
  running: 'running',
  /** Something needs a decision first; the blueprint page says what. */
  blocked: 'blocked',
} as const;
export type QuickAddMigration =
  (typeof quickAddMigrations)[keyof typeof quickAddMigrations];

const pause = (milliseconds: number) =>
  new Promise((resolve) => setTimeout(resolve, milliseconds));

/**
 * Saves `definition` as the blueprint's next revision, publishes it and moves
 * the records of earlier revisions to it, which a new optional field never
 * blocks. Waits a short while for the move so the caller can show the result.
 */
export const publishAndMigrate = async (
  blueprintId: string,
  definition: string,
): Promise<{ migration: QuickAddMigration; version: number }> => {
  const draft = await createBlueprintRevision(blueprintId, definition);
  const { version } = draft.blueprint;
  await publishBlueprintRevision(blueprintId, version);
  const impact = await getSafeBlueprintMigrationImpact(blueprintId, version);
  if (impact.blockers.length > 0 || impact.requires_removal_disposition)
    return { migration: quickAddMigrations.blocked, version };
  if (impact.eligible_records === 0)
    return { migration: quickAddMigrations.done, version };
  await startSafeBlueprintMigrationBatch(blueprintId, version);
  for (let attempt = 0; attempt < MIGRATION_WAIT_ATTEMPTS; attempt += 1) {
    await pause(MIGRATION_WAIT_INTERVAL_MS);
    const batches = await listBlueprintMigrationBatches(blueprintId);
    if (!hasActiveMigrationForVersion(batches, version))
      return { migration: quickAddMigrations.done, version };
  }
  return { migration: quickAddMigrations.running, version };
};
