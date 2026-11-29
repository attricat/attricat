import { viewBlockTypes } from '../views/schemas';
import type { Blueprint } from './api';

/**
 * Whether people pick the blueprint from the Explorer and the create form.
 * `views.explorer.listed: false` leaves out blueprints such as order lines,
 * which people reach through another record; links and searches across all
 * blueprints still find their records.
 */
export const isExplorerListed = (blueprint: Pick<Blueprint, 'views'>) => {
  const explorer = blueprint.views.explorer;
  return !(
    explorer?.type === viewBlockTypes.explorer && explorer.listed === false
  );
};
