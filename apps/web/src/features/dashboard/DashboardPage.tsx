import { Box, Paper } from '@mui/material';
import { useQuery } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { EmptyState } from '../../components/EmptyState';
import { LoadingState } from '../../components/LoadingState';
import { PageContainer } from '../../components/PageContainer';
import { PageHeader } from '../../components/PageHeader';
import { QueryErrorNotice } from '../../components/QueryErrorNotice';
import { RouterButton } from '../../components/RouterLink';
import {
  DashboardIcon,
  SidebarNavigationIcon,
} from '../../components/systemIcons';
import { capabilities } from '../auth/capabilities';
import { useCan } from '../auth/useCan';
import { lexiconText } from '../lexicon/lexicon';
import { groupExploreNavigation } from '../workspace/exploreNavigationSections';
import { sidebarExploreNavigationOptions } from '../workspace/queryOptions';
import { DashboardSectionCard } from './DashboardSectionCard';
import { dashboardCardMinWidth } from './constants';

/**
 * The workspace's Explore shortcuts as a grid of cards: one for each section,
 * then one for the shortcuts outside any section, in the sidebar's order.
 */
export const DashboardPage = () => {
  const { t } = useTranslation();
  const shortcuts = useQuery(sidebarExploreNavigationOptions());
  const canManageNavigation = useCan(capabilities.workspaceNavigationManage);
  const { sections, ungrouped } = groupExploreNavigation(shortcuts.data ?? []);

  return (
    <PageContainer>
      <PageHeader
        description={t('dashboard.description')}
        icon={DashboardIcon}
        title={t('dashboard.title')}
      />
      <Box sx={{ mt: 6 }}>
        <QueryErrorNotice
          error={shortcuts.error}
          isRetrying={shortcuts.isFetching}
          onRetry={() => void shortcuts.refetch()}
        />
        {shortcuts.isPending && (
          <LoadingState>{t('dashboard.loading')}</LoadingState>
        )}
        {shortcuts.data?.length === 0 && (
          <Paper>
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
              titleComponent="h2"
            />
          </Paper>
        )}
        <Box
          sx={{
            display: 'grid',
            gap: 4,
            // As many equal columns as fit; one that never overflows a phone.
            gridTemplateColumns: `repeat(auto-fill, minmax(min(100%, ${dashboardCardMinWidth}px), 1fr))`,
          }}
        >
          {sections.map(({ items, name }) => (
            <DashboardSectionCard
              key={name}
              shortcuts={items}
              title={lexiconText(name)}
            />
          ))}
          {ungrouped.length > 0 && (
            <DashboardSectionCard
              shortcuts={ungrouped}
              title={t('navigation.shortcuts')}
            />
          )}
        </Box>
      </Box>
    </PageContainer>
  );
};
