import { useTranslation } from 'react-i18next';
import { Box, Divider, List } from '@mui/material';
import { ExtensionOutlet } from '../features/extensions/ExtensionOutlet';
import { ExploreNavigationLinks } from './ExploreNavigationLinks';
import { ManagementNavigationLinks } from './ManagementNavigationLinks';
import { navigationRoutes } from './navigation';
import { useAgentsUnavailableReason } from '../features/agents/useAgentsUnavailableReason';
import { NavigationFlyout } from './NavigationFlyout';
import { NavigationFooter } from './NavigationFooter';
import { SearchNavigationItem } from './SearchNavigationItem';
import { NavigationIcon } from './NavigationIcon';
import { NavigationItem } from './NavigationItem';
import { QueryErrorNotice } from './QueryErrorNotice';
import {
  compactNavigationWidth,
  isWithinRoute,
  navigationHeaderSx,
  navigationSx,
} from './sideNavigationLayout';
import { AppsIcon, ManagementIcon } from './systemIcons';
import { useCompactNavigationPanels } from './useCompactNavigationPanels';
import { InboxNavigationItem } from './InboxNavigationItem';
import { useSideNavigation } from './useSideNavigation';
import { extensionOutlets } from '../features/extensions/constants';

import { NavigationBrand } from './NavigationBrand';

/**
 * The desktop icon rail. Explore, Apps and Manage open their links in a pane
 * beside it; each pane may be controlled by the layout, which reserves its
 * width.
 */
export const CompactSideNavigation = ({
  exploreOpen,
  extensionsOpen,
  manageOpen,
  onExploreOpenChange,
  onExtensionsOpenChange,
  onManageOpenChange,
  onSignOut,
}: {
  exploreOpen?: boolean;
  extensionsOpen?: boolean;
  manageOpen?: boolean;
  onExploreOpenChange?: (open: boolean) => void;
  onExtensionsOpenChange?: (open: boolean) => void;
  onManageOpenChange?: (open: boolean) => void;
  onSignOut?: () => void;
}) => {
  const { t } = useTranslation();
  const agentsUnavailableReason = useAgentsUnavailableReason();
  const {
    canBrowseExtensions,
    exploreLinkProps,
    exploreLocked,
    managementItems,
    pathname,
    pinnedExplore,
    primaryItems,
    workspaceName,
  } = useSideNavigation();
  const panels = useCompactNavigationPanels(pathname, {
    explore: { onOpenChange: onExploreOpenChange, open: exploreOpen },
    extensions: { onOpenChange: onExtensionsOpenChange, open: extensionsOpen },
    manage: { onOpenChange: onManageOpenChange, open: manageOpen },
  });
  return (
    <Box
      aria-label={t('navigation.main')}
      component="nav"
      sx={{
        ...navigationSx,
        backgroundColor: 'background.navigation.rail',
        // The Explore, Apps and Manage panes sit beside the rail, in the
        // extra width AppLayout allocates, so they must not be clipped.
        overflow: 'visible',
        width: compactNavigationWidth,
      }}
    >
      <Box sx={{ ...navigationHeaderSx, justifyContent: 'center' }}>
        <NavigationBrand
          onClick={panels.closeAll}
          variant="mark"
          workspaceName={workspaceName}
        />
      </Box>
      <Divider />
      <List
        component="div"
        sx={{
          display: 'flex',
          flexDirection: 'column',
          minHeight: 0,
          px: 0.5,
          py: 1.5,
          width: '100%',
        }}
      >
        {primaryItems.map((item) => (
          <NavigationItem
            ariaExpanded={
              item.to === navigationRoutes.explore
                ? panels.isOpen('explore')
                : undefined
            }
            compact
            disabledReason={
              item.to === navigationRoutes.agents
                ? agentsUnavailableReason
                : undefined
            }
            icon={<NavigationIcon icon={item.icon} />}
            key={item.to}
            label={t(item.labelKey)}
            onClick={
              item.to === navigationRoutes.explore
                ? () => panels.openOnly('explore')
                : panels.closeAll
            }
            selected={
              item.to === navigationRoutes.explore
                ? exploreLinkProps.allRecordsSelected
                : isWithinRoute(pathname, item.to)
            }
            // Leaving a locked blueprint would take its selection away.
            to={
              item.to === navigationRoutes.explore && exploreLocked
                ? undefined
                : item.to
            }
          />
        ))}
        <Box sx={{ width: '100%' }}>
          <QueryErrorNotice
            error={pinnedExplore.error}
            isRetrying={pinnedExplore.isFetching}
            onRetry={() => void pinnedExplore.refetch()}
          />
        </Box>
        <NavigationItem
          ariaExpanded={panels.isOpen('extensions')}
          compact
          icon={<NavigationIcon icon={AppsIcon} />}
          label={t('navigation.apps')}
          onClick={() => panels.openOnly('extensions')}
          selected={isWithinRoute(
            pathname,
            navigationRoutes.extensionContributions,
          )}
          to={navigationRoutes.extensionContributions}
        />
        <NavigationItem
          ariaExpanded={panels.isOpen('manage')}
          compact
          icon={<NavigationIcon icon={ManagementIcon} />}
          label={t('navigation.manage')}
          onClick={() => panels.openOnly('manage')}
          selected={isWithinRoute(pathname, navigationRoutes.manage)}
          to={navigationRoutes.manage}
        />
      </List>
      {panels.isOpen('manage') && (
        <NavigationFlyout title={t('navigation.manage')}>
          <ManagementNavigationLinks
            items={managementItems}
            pathname={pathname}
          />
        </NavigationFlyout>
      )}
      {panels.isOpen('extensions') && (
        <NavigationFlyout title={t('navigation.apps')}>
          <ExtensionOutlet
            canBrowseExtensions={canBrowseExtensions}
            onBrowseExtensions={() => panels.openOnly('manage')}
            navigationDisplay="all"
            outlet={extensionOutlets.navigation}
          />
        </NavigationFlyout>
      )}
      {panels.isOpen('explore') && (
        <NavigationFlyout
          label={t('navigation.recordExplorer')}
          title={workspaceName ?? t('navigation.recordExplorer')}
        >
          <ExploreNavigationLinks {...exploreLinkProps} />
        </NavigationFlyout>
      )}
      <Box sx={{ flexGrow: 1 }} />
      <NavigationFooter
        compact
        leading={
          <>
            <SearchNavigationItem compact onClick={panels.closeAll} />
            <InboxNavigationItem
              compact
              onClick={panels.closeAll}
              pathname={pathname}
            />
          </>
        }
        onProfileClick={panels.closeAll}
        onSignOut={onSignOut}
        pathname={pathname}
      />
    </Box>
  );
};
