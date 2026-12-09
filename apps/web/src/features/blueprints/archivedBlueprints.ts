/** A blueprint as blueprint lists return it, with its archive time. */
type Listed = { archived_at?: string | null };

/**
 * Whether a blueprint is archived: it takes no new records and is not
 * offered as a choice, while its existing records keep working.
 */
export const isArchivedBlueprint = (blueprint: Listed) =>
  Boolean(blueprint.archived_at);

/** The blueprints to offer as choices, leaving archived ones out. */
export const offeredBlueprints = <T extends Listed>(blueprints: readonly T[]) =>
  blueprints.filter((blueprint) => !isArchivedBlueprint(blueprint));
