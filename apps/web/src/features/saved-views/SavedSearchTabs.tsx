import { Box } from '@mui/material';
import { useQuery } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { navigationRoutes } from '../../components/navigation';
import { RouterChip } from '../../components/RouterLink';
import { lexiconText } from '../lexicon/lexicon';
import {
  MAX_SAVED_SEARCH_TABS,
  SAVED_SEARCH_TABS_STALE_TIME_MS,
} from './constants';
import { savedViewListOptions } from './queryOptions';

/**
 * The blueprint's saved searches as a row of links above the results, so a
 * saved search is one click away like a view of the table, beside **All**
 * for the plain list. Nothing shows until the blueprint has a saved search
 * the person can open; the saved searches dialog still lists every one.
 */
export const SavedSearchTabs = ({
  activeId,
  blueprint,
  locked,
}: {
  /** The saved search the Explorer shows, or started from. */
  activeId: string | undefined;
  blueprint: string;
  /** Whether the list stays on its blueprint, as a shortcut opens it. */
  locked: boolean | undefined;
}) => {
  const { t } = useTranslation();
  const list = useQuery({
    ...savedViewListOptions(''),
    // Saving, renaming or deleting a search refreshes the list; opening the
    // Explorer again within this time does not.
    staleTime: SAVED_SEARCH_TABS_STALE_TIME_MS,
  });
  const views = (list.data ?? [])
    .filter((view) => view.state.blueprint === blueprint && view.name)
    .slice(0, MAX_SAVED_SEARCH_TABS);
  if (!views.length) return null;
  return (
    <Box
      aria-label={t('explorer.savedSearches')}
      component="nav"
      sx={{ display: 'flex', flexWrap: 'wrap', gap: 1, mt: 2 }}
    >
      <RouterChip
        aria-current={activeId ? undefined : 'page'}
        color={activeId ? 'default' : 'primary'}
        label={t('explorer.savedSearchAll')}
        search={{ blueprint, locked }}
        to={navigationRoutes.explore}
        variant={activeId ? 'outlined' : 'filled'}
      />
      {views.map((view) => {
        const active = view.id === activeId;
        return (
          <RouterChip
            aria-current={active ? 'page' : undefined}
            color={active ? 'primary' : 'default'}
            key={view.id}
            label={lexiconText(view.name ?? '')}
            search={{ savedView: view.id }}
            title={view.description ? lexiconText(view.description) : undefined}
            to={navigationRoutes.explore}
            variant={active ? 'filled' : 'outlined'}
          />
        );
      })}
    </Box>
  );
};
