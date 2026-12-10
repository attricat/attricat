import { useQuery } from '@tanstack/react-query';
import { useParams, useRouterState } from '@tanstack/react-router';
import { useCan } from '../features/auth/useCan';
import { sessionOptions } from '../features/auth/queryOptions';
import { capabilities } from '../features/auth/capabilities';
import { recordFormOptions } from '../features/records/queryOptions';
import { sidebarExploreNavigationOptions } from '../features/workspace/queryOptions';
import {
  getVisibleManagementNavigationItems,
  getVisiblePrimaryNavigationItems,
  navigationRoutes,
} from './navigation';

/** What the compact rail and the mobile drawer both show. */
export const useSideNavigation = () => {
  // Only what the links show, so other search changes do not re-render it.
  const { pathname, search } = useRouterState({
    select: ({ location }) => ({
      pathname: location.pathname,
      search: {
        blueprint: location.search.blueprint,
        locked: location.search.locked,
      },
    }),
    structuralSharing: true,
  });
  const recordId = useParams({
    select: (params) => params.recordId,
    strict: false,
  });
  // The record page loads its form; the sidebar only reads that cache.
  const recordBlueprintCode = useQuery({
    ...recordFormOptions(recordId ?? ''),
    enabled: false,
    select: (form) => form.blueprint.blueprint.code,
  }).data;
  const session = useQuery(sessionOptions());
  const pinnedExplore = useQuery(sidebarExploreNavigationOptions());
  const canBrowseExtensions = useCan(capabilities.extensionsRead);
  const exploreActive = pathname === navigationRoutes.explore;
  return {
    canBrowseExtensions,
    /**
     * The Explorer is open on a shortcut's locked blueprint; the Explore
     * item then only shows the pane, so that selection stays.
     */
    exploreLocked: exploreActive && Boolean(search.locked),
    exploreLinkProps: {
      allRecordsSelected: exploreActive && !search.locked,
      // A record's page marks the shortcut to its blueprint, if any.
      selectedBlueprintCode: exploreActive
        ? search.blueprint
        : recordBlueprintCode,
      shortcuts: pinnedExplore.data,
    },
    managementItems: getVisibleManagementNavigationItems(
      session.data?.capabilities,
    ),
    pathname,
    pinnedExplore,
    primaryItems: getVisiblePrimaryNavigationItems(session.data?.capabilities),
    /** Shown over the logo and as the Explorer pane heading. */
    workspaceName: session.data?.workspace_name || undefined,
  };
};
