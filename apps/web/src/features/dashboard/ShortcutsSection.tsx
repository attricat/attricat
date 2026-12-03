import { Box, Typography } from '@mui/material';
import { useQuery } from '@tanstack/react-query';
import { useId, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { EmptyState } from '../../components/EmptyState';
import { LoadingState } from '../../components/LoadingState';
import { QueryErrorNotice } from '../../components/QueryErrorNotice';
import { RouterButton } from '../../components/RouterLink';
import { SearchField } from '../../components/SearchField';
import { SectionPaper } from '../../components/SectionPaper';
import { SidebarNavigationIcon } from '../../components/systemIcons';
import { capabilities } from '../auth/capabilities';
import { useCan } from '../auth/useCan';
import { lexiconText } from '../lexicon/lexicon';
import { groupExploreNavigation } from '../workspace/exploreNavigationSections';
import { sidebarExploreNavigationOptions } from '../workspace/queryOptions';
import { shortcutCardMinWidth, shortcutFilterWidth } from './constants';
import { filterShortcuts } from './filterShortcuts';
import { ShortcutCard } from './ShortcutCard';

/**
 * The workspace's Explore shortcuts as a grid of cards: one for each
 * navigation section, then one for the shortcuts outside any, in the
 * sidebar's order.
 */
export const ShortcutsSection = () => {
  const { t } = useTranslation();
  const titleId = useId();
  const shortcuts = useQuery(sidebarExploreNavigationOptions());
  const canManageNavigation = useCan(capabilities.workspaceNavigationManage);
  const [filter, setFilter] = useState('');
  const hasShortcuts = Boolean(shortcuts.data?.length);
  const matching = filterShortcuts(shortcuts.data ?? [], filter);
  const { sections, ungrouped } = groupExploreNavigation(matching);

  return (
    <SectionPaper aria-labelledby={titleId}>
      <Box
        sx={{
          alignItems: { sm: 'center' },
          display: 'flex',
          flexDirection: { xs: 'column', sm: 'row' },
          gap: 4,
          justifyContent: 'space-between',
          mb: 4,
        }}
      >
        <Box>
          <Typography component="h2" id={titleId} variant="h6">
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
          action={
            canManageNavigation && (
              <RouterButton
                startIcon={<SidebarNavigationIcon />}
                to="/manage/workspace/navigation"
                variant="contained"
              >
                {t('dashboard.configure')}
              </RouterButton>
            )
          }
          description={t(
            canManageNavigation
              ? 'dashboard.emptyManagerDescription'
              : 'dashboard.emptyDescription',
          )}
          icon={SidebarNavigationIcon}
          title={t('dashboard.emptyTitle')}
        />
      )}
      {/* Rendered before it has text, so screen readers announce it. */}
      {hasShortcuts && (
        <Typography color="textSecondary" role="status">
          {matching.length ? null : t('dashboard.noMatches')}
        </Typography>
      )}
      <Box
        sx={{
          display: 'grid',
          gap: 4,
          // As many equal columns as fit; one that never overflows a phone.
          gridTemplateColumns: `repeat(auto-fill, minmax(min(100%, ${shortcutCardMinWidth}px), 1fr))`,
        }}
      >
        {sections.map(({ items, name }) => (
          <ShortcutCard
            key={name}
            shortcuts={items}
            title={lexiconText(name)}
          />
        ))}
        {ungrouped.length > 0 && (
          <ShortcutCard
            shortcuts={ungrouped}
            title={t('dashboard.ungrouped')}
          />
        )}
      </Box>
    </SectionPaper>
  );
};
