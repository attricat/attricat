import { ArrowLeftIcon, ChevronRightIcon } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { Box, Divider, IconButton, List, Typography } from '@mui/material';
import { ExtensionOutlet } from '../features/extensions/ExtensionOutlet';
import { ExploreNavigationLinks } from './ExploreNavigationLinks';
import { ManagementNavigationLinks } from './ManagementNavigationLinks';
import { navigationRoutes } from './navigation';
import { useAgentsUnavailableReason } from '../features/agents/useAgentsUnavailableReason';
import { NavigationFooter } from './NavigationFooter';
import { SearchNavigationItem } from './SearchNavigationItem';
import { NavigationIcon } from './NavigationIcon';
import { NavigationItem } from './NavigationItem';
import { QueryErrorNotice } from './QueryErrorNotice';
import {
  expandedNavigationWidth,
  isWithinRoute,
  mobileExplorePanelId,
  navigationHeaderSx,
  navigationSx,
} from './sideNavigationLayout';
import { AppsIcon, ExplorerIcon, ManagementIcon } from './systemIcons';
import { compactNavigationPanels } from './useCompactNavigationPanels';
import {
  mobileSectionTitleKeys,
  useMobileNavigationSection,
} from './useMobileNavigationSection';
import { InboxNavigationItem } from './InboxNavigationItem';
import { useSideNavigation } from './useSideNavigation';
import { extensionOutlets } from '../features/extensions/constants';

import { NavigationBrand } from './NavigationBrand';

/**
 * The mobile drawer: the primary links, with Explore, Apps and Manage each
 * replacing them with their own links and a way back.
 */
export const MobileSideNavigation = ({
  onNavigate,
  onSignOut,
}: {
  /** Called when a link is followed, to close the drawer. */
  onNavigate?: () => void;
  onSignOut?: () => void;
}) => {
  const { t } = useTranslation();
  const agentsUnavailableReason = useAgentsUnavailableReason();
  const {
    canBrowseExtensions,
    exploreLinkProps,
    managementItems,
    pathname,
    pinnedExplore,
    primaryItems,
    workspaceName,
  } = useSideNavigation();
  const [section, setSection] = useMobileNavigationSection(pathname);
  const primary = section === 'primary';
  return (
    <Box
      aria-label={t('navigation.main')}
      component="nav"
      sx={{
        ...navigationSx,
        backgroundColor: 'background.navigation.panel',
        overflow: 'hidden',
        width: expandedNavigationWidth,
      }}
    >
      <Box sx={{ ...navigationHeaderSx, px: primary ? 3 : 1 }}>
        {primary ? (
          <NavigationBrand
            onClick={onNavigate}
            variant="wordmark"
            workspaceName={workspaceName}
          />
        ) : (
          <>
            <IconButton
              aria-label={t('navigation.back')}
              onClick={() => setSection('primary')}
            >
              <ArrowLeftIcon />
            </IconButton>
            <Typography sx={{ ml: 1 }} variant="h6">
              {section === compactNavigationPanels.explore && workspaceName
                ? workspaceName
                : t(mobileSectionTitleKeys[section])}
            </Typography>
          </>
        )}
      </Box>
      <Divider />
      <List
        component="div"
        sx={{
          flexGrow: 1,
          minHeight: 0,
          overflowY: 'auto',
          px: 1,
          py: 1.5,
          width: '100%',
        }}
      >
        {primary && (
          <>
            <NavigationItem
              ariaControls={mobileExplorePanelId}
              ariaExpanded={false}
              compact={false}
              icon={<NavigationIcon icon={ExplorerIcon} />}
              label={t('navigation.recordExplorer')}
              onClick={() => setSection(compactNavigationPanels.explore)}
              trailing={<ChevronRightIcon />}
            />
            {primaryItems
              .filter((item) => item.to !== navigationRoutes.explore)
              .map((item) => (
                <NavigationItem
                  compact={false}
                  disabledReason={
                    item.to === navigationRoutes.agents
                      ? agentsUnavailableReason
                      : undefined
                  }
                  icon={<NavigationIcon icon={item.icon} />}
                  key={item.to}
                  label={t(item.labelKey)}
                  onClick={onNavigate}
                  selected={isWithinRoute(pathname, item.to)}
                  to={item.to}
                />
              ))}
            <NavigationItem
              compact={false}
              icon={<NavigationIcon icon={AppsIcon} />}
              label={t('navigation.apps')}
              onClick={() => setSection(compactNavigationPanels.extensions)}
              sx={{ mt: 1 }}
              to={navigationRoutes.extensionContributions}
              trailing={<ChevronRightIcon />}
            />
            <NavigationItem
              compact={false}
              icon={<NavigationIcon icon={ManagementIcon} />}
              label={t('navigation.manage')}
              onClick={() => setSection(compactNavigationPanels.manage)}
              sx={{ mt: 1 }}
              trailing={<ChevronRightIcon />}
            />
          </>
        )}
        {section === compactNavigationPanels.explore && (
          <>
            <Box sx={{ px: 1 }}>
              <QueryErrorNotice
                error={pinnedExplore.error}
                isRetrying={pinnedExplore.isFetching}
                onRetry={() => void pinnedExplore.refetch()}
              />
            </Box>
            <Box
              aria-label={t('navigation.recordExplorer')}
              component="nav"
              id={mobileExplorePanelId}
            >
              <List component="div" disablePadding>
                <ExploreNavigationLinks
                  {...exploreLinkProps}
                  onNavigate={onNavigate}
                />
              </List>
            </Box>
          </>
        )}
        {section === compactNavigationPanels.extensions && (
          <ExtensionOutlet
            canBrowseExtensions={canBrowseExtensions}
            navigationDisplay="all"
            onNavigate={onNavigate}
            outlet={extensionOutlets.navigation}
          />
        )}
        {section === compactNavigationPanels.manage && (
          <ManagementNavigationLinks
            items={managementItems}
            onNavigate={onNavigate}
            pathname={pathname}
          />
        )}
      </List>
      {primary && (
        <NavigationFooter
          compact={false}
          leading={
            <>
              <SearchNavigationItem compact={false} onClick={onNavigate} />
              <InboxNavigationItem
                compact={false}
                onClick={onNavigate}
                pathname={pathname}
              />
            </>
          }
          onProfileClick={() => onNavigate?.()}
          onSignOut={onSignOut}
          pathname={pathname}
        />
      )}
    </Box>
  );
};
