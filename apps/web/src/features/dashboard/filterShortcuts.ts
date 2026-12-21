import { containsNeedle, searchNeedle } from '../../components/textSearch';
import { lexiconText } from '../lexicon/lexicon';
import type { ExploreNavigationItem } from '../workspace/schemas';

/**
 * The shortcuts whose blueprint name or section, as shown, contains `filter`.
 * A matching section keeps all its shortcuts.
 */
export const filterShortcuts = (
  shortcuts: readonly ExploreNavigationItem[],
  filter: string,
) => {
  const needle = searchNeedle(filter);
  if (!needle) return shortcuts;
  return shortcuts.filter(({ blueprint_name, section }) =>
    [blueprint_name, section ?? ''].some((name) =>
      containsNeedle(lexiconText(name), needle),
    ),
  );
};
