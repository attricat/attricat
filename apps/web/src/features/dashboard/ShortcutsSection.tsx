import { Box, Typography } from '@mui/material';
import { useQuery } from '@tanstack/react-query';
import { useId, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { EmptyState } from '../../components/EmptyState';
import { LoadingState } from '../../components/LoadingState';
import { QueryErrorNotice } from '../../components/QueryErrorNotice';
import { navigationRoutes } from '../../components/navigation';
import { RouterButton } from '../../components/RouterLink';
import { SearchField } from '../../components/SearchField';
import {
  BlueprintIcon,
  ExplorerIcon,
  SolutionPackIcon,
} from '../../components/systemIcons';
import { capabilities } from '../auth/capabilities';
import { useCan } from '../auth/useCan';
import { lexiconText } from '../lexicon/lexicon';
import { groupExploreNavigation } from '../workspace/exploreNavigationSections';
import { sidebarExploreNavigationOptions } from '../workspace/queryOptions';
import { shortcutFilterWidth } from './constants';
import { filterShortcuts } from './filterShortcuts';
import { ShortcutGroup } from './ShortcutGroup';

/** How a workspace without blueprints gets its first ones. */
const starts = { solution: 'solution', blueprint: 'blueprint' } as const;
type Start = (typeof starts)[keyof typeof starts];

const StartButton = ({ start }: { start: Start }) => {
  const { t } = useTranslation();
  return start === starts.solution ? (
    <RouterButton
      startIcon={<SolutionPackIcon />}
      to={navigationRoutes.solutions}
      variant="contained"
    >
      {t('dashboard.startFromSolution')}
    </RouterButton>
  ) : (
    <RouterButton
      startIcon={<BlueprintIcon />}
      to="/manage/blueprints/new"
      variant="contained"
    >
      {t('dashboard.createBlueprint')}
    </RouterButton>
  );
};

/**
 * The workspace's Explore shortcuts as cards: a grid for each navigation
 * section, then one for the shortcuts outside any, in the sidebar's order.
 */
export const ShortcutsSection = () => {
  const { t } = useTranslation();
  const titleId = useId();
  const shortcuts = useQuery(sidebarExploreNavigationOptions());
  const canInstallSolutions = useCan(capabilities.solutionPacksManage);
  const canWriteBlueprints = useCan(capabilities.blueprintsWrite);
  // The first step this person can take in a workspace without blueprints.
  const start = canInstallSolutions
    ? starts.solution
    : canWriteBlueprints
      ? starts.blueprint
      : undefined;
  const [filter, setFilter] = useState('');
  const hasShortcuts = Boolean(shortcuts.data?.length);
  const matching = filterShortcuts(shortcuts.data ?? [], filter);
  const { sections, ungrouped } = groupExploreNavigation(matching);

  return (
    <Box aria-labelledby={titleId} component="section" sx={{ mt: 6 }}>
      <Box
        sx={{
          alignItems: { sm: 'flex-end' },
          display: 'flex',
          flexDirection: { xs: 'column', sm: 'row' },
          gap: 4,
          justifyContent: 'space-between',
        }}
      >
        <Box>
          <Typography component="h2" id={titleId} variant="h5">
            {t('navigation.shortcuts')}
          </Typography>
          <Typography color="textSecondary">
            {t('dashboard.shortcutsDescription')}
          </Typography>
        </Box>
        {hasShortcuts && (
          <SearchField
            label={t('dashboard.filter')}
            onChange={(event) => setFilter(event.target.value)}
            sx={{
              flexShrink: 0,
              width: { xs: '100%', sm: shortcutFilterWidth },
            }}
            type="search"
            value={filter}
          />
        )}
      </Box>
      <QueryErrorNotice
        error={shortcuts.error}
        isRetrying={shortcuts.isFetching}
        onRetry={() => void shortcuts.refetch()}
      />
      {shortcuts.isPending && (
        <LoadingState>{t('dashboard.loading')}</LoadingState>
      )}
      {shortcuts.data && !hasShortcuts && (
        <EmptyState
          action={start && <StartButton start={start} />}
          description={t(`dashboard.empty.${start ?? 'member'}`)}
          icon={ExplorerIcon}
          title={t('dashboard.emptyTitle')}
        />
      )}
      {/* Rendered before it has text, so screen readers announce it. */}
      {hasShortcuts && (
        <Typography color="textSecondary" role="status">
          {matching.length ? null : t('dashboard.noMatches')}
        </Typography>
      )}
      {sections.map(({ items, name }) => (
        <ShortcutGroup key={name} shortcuts={items} title={lexiconText(name)} />
      ))}
      {ungrouped.length > 0 && (
        <ShortcutGroup
          shortcuts={ungrouped}
          title={sections.length ? t('dashboard.ungrouped') : undefined}
        />
      )}
    </Box>
  );
};
