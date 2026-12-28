import { rememberReturnLocation } from '../features/auth/returnLocation';
import {
  Navigate,
  Outlet,
  useNavigate,
  useRouterState,
} from '@tanstack/react-router';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import { Box, Toolbar, useMediaQuery, useTheme } from '@mui/material';
import { Fragment, Suspense, useLayoutEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { pageTitle } from '../app/pageTitle';
import { logout } from '../features/auth/api';
import { DiscardChangesDialog } from '../features/drafts/DiscardChangesDialog';
import { relationshipPickerSearchParameter } from '../features/records/components/useRecentlyPreviewedRecords';
import { hasUnsavedChangesGuard } from '../features/drafts/UnsavedChangesGuard';
import { useClientConfig } from '../app/clientConfig';
import { clearIdentityCache } from '../features/auth/identityCache';
import { authQueryKeys } from '../features/auth/queryKeys';
import { ExtensionRunWatcher } from '../features/extension-runs/ExtensionRunWatcher';
import { ExtensionActionDialogHost } from '../features/extensions/ExtensionActionDialogHost';
import { ExtensionActionConfirmHost } from '../features/extensions/ExtensionActionConfirmHost';
import { ExtensionRecordPickerHost } from '../features/extensions/ExtensionRecordPickerHost';
import { NativeWarmup } from '../features/extensions/native/NativeWarmup';
import { useWorkspaceLexicon } from '../features/lexicon/lexicon';
import { SignInGate } from '../features/auth/SignInGate';
import { useSessionCacheBoundary } from '../features/auth/useSessionCacheBoundary';
import { DesktopNavigation } from './DesktopNavigation';
import { lazyComponent } from './lazyComponent';
import { AppLoading } from './LoadingState';
import { MobileNavigation } from './MobileNavigation';
import { publicRoutes, startRoute } from './navigation';
import { SessionErrorState, SignOutErrorState } from './SessionErrorStates';
import { isWithinRoute } from './sideNavigationLayout';
import { sessionOptions } from '../features/auth/queryOptions';
import { isWorkspaceSuspended } from '../features/auth/sessionExpiry';
import { CommandPalette } from '../features/command-palette/CommandPalette';
import { UsageLimitBanner } from '../features/usage/UsageLimitBanner';
import { mainContentId, SkipToContentLink } from './SkipToContentLink';

// Few sessions are asked for two-step login here, so the forms it shares with
// signing in stay out of the app's initial JavaScript.
const TwoStepRequiredPage = lazyComponent(
  () => import('../features/auth/TwoStepRequiredPage'),
  'TwoStepRequiredPage',
);

const signOutErrorMaxWidth = 480;

// Rendered before the login redirect. `Navigate` redirects in a layout
// effect, so this records the original location in one too: sibling layout
// effects run in order, before navigation replaces the location.
const RememberReturnLocation = () => {
  useLayoutEffect(rememberReturnLocation, []);
  return null;
};

export const AppLayout = () => {
  const { t } = useTranslation();
  const pathname = useRouterState({
    select: (state) => state.location.pathname,
  });
  // A tab a relationship picker opened only chooses records for it, so it
  // leaves out the app's navigation.
  const pickerTab = useRouterState({
    select: (state) =>
      Boolean(
        (state.location.search as Record<string, unknown>)[
          relationshipPickerSearchParameter
        ],
      ),
  });
  // While the route being opened loads, the router keeps rendering the page
  // being left, so signing in would show the sign-in form inside the app.
  const leavingLogin = useRouterState({
    select: (state) =>
      state.status === 'pending' &&
      isWithinRoute(state.resolvedLocation?.pathname ?? '', publicRoutes.login),
  });
  // Likewise, being sent to sign in would show the page being left, without
  // its navigation and unable to load anything.
  const loginShown = useRouterState({
    select: (state) =>
      state.matches.some(({ routeId }) => routeId === publicRoutes.login),
  });
  const signInWorkspace = useClientConfig().config?.sign_in_workspace;
  useLayoutEffect(() => {
    document.title = pageTitle(pathname, t);
  }, [pathname, t]);
  const navigate = useNavigate();
  const queryClient = useQueryClient();
  const session = useQuery({
    ...sessionOptions(),
    retry: false,
  });
  useWorkspaceLexicon(session.data?.workspace_id);
  const sessionBoundary = useSessionCacheBoundary(
    session.data,
    session.isSuccess,
  );
  const theme = useTheme();
  const isDesktop = useMediaQuery(theme.breakpoints.up('md'));
  const [signOutError, setSignOutError] = useState(false);
  const completeSignOut = async () => {
    clearIdentityCache(queryClient);
    queryClient.setQueryData(authQueryKeys.session(), null);
    await navigate({ to: publicRoutes.login, ignoreBlocker: true });
  };
  // Asks first: a session ended behind the unsaved-changes dialog would leave
  // nothing able to save what the dialog offers to keep.
  const [confirmingSignOut, setConfirmingSignOut] = useState(false);
  const signOut = async () => {
    if (hasUnsavedChangesGuard()) {
      setConfirmingSignOut(true);
      return;
    }
    await endSession();
  };
  const endSession = async () => {
    try {
      await logout();
    } catch {
      setSignOutError(true);
      return;
    }
    await completeSignOut();
  };
  const signOutAfterSessionFailure = async () => {
    try {
      await logout();
    } catch {
      // The login route remains available even if the invalid session cannot be cleared.
    }
    await completeSignOut();
  };
  const isLoginRoute = isWithinRoute(pathname, publicRoutes.login);
  if (
    isWithinRoute(pathname, publicRoutes.passwordReset) ||
    pathname === publicRoutes.onboarding ||
    pathname === publicRoutes.singleSignOnComplete
  )
    return <Outlet />;
  if (
    session.isPending ||
    (session.isSuccess && !sessionBoundary.ready) ||
    (session.data && leavingLogin)
  )
    return <AppLoading />;
  if (isLoginRoute) {
    if (session.data) return <Navigate replace to={startRoute} />;
    return loginShown ? (
      <SignInGate>
        <Outlet />
      </SignInGate>
    ) : (
      <AppLoading />
    );
  }
  // A failed refetch keeps the cached session, and with it any unsaved input;
  // being signed out is a successful `null`, not an error.
  if (session.isError && !session.data)
    return (
      <SessionErrorState
        onRetry={() => void session.refetch()}
        onSignOut={() => void signOutAfterSessionFailure()}
        suspended={isWorkspaceSuspended(session.error)}
      />
    );
  // An invitee may have no account to sign in with yet.
  if (!session.data && pathname === publicRoutes.invitationAccept)
    return <Outlet />;
  if (!session.data)
    return (
      <>
        <AppLoading />
        <RememberReturnLocation />
        {signInWorkspace ? (
          // Straight to the only workspace, rather than by way of choosing one.
          <Navigate
            params={{ identifier: signInWorkspace }}
            replace
            to="/login/$identifier"
          />
        ) : (
          <Navigate replace to={publicRoutes.login} />
        )}
      </>
    );

  if (session.data.two_step_pending)
    return (
      <Suspense fallback={<AppLoading />}>
        <TwoStepRequiredPage
          onSignOut={() => void signOut()}
          session={session.data}
        />
      </Suspense>
    );

  return (
    <Fragment key={sessionBoundary.identity}>
      <Box sx={{ display: 'flex', minHeight: '100dvh' }}>
        <SkipToContentLink />
        {signOutError && (
          <Box
            sx={{
              left: (theme) => theme.spacing(6),
              maxWidth: signOutErrorMaxWidth,
              position: 'fixed',
              top: (theme) => theme.spacing(6),
              zIndex: (theme) => theme.zIndex.snackbar,
            }}
          >
            <SignOutErrorState onRetry={() => void signOut()} />
          </Box>
        )}
        {pickerTab ? null : isDesktop ? (
          <DesktopNavigation onSignOut={signOut} pathname={pathname} />
        ) : (
          <MobileNavigation onSignOut={signOut} pathname={pathname} />
        )}
        <Box
          component="main"
          id={mainContentId}
          // Focusable for the skip link; the landmark itself shows no ring.
          sx={{ flexGrow: 1, minWidth: 0, '&:focus': { outline: 'none' } }}
          tabIndex={-1}
        >
          {/* Offsets content below the fixed mobile app bar at every toolbar height. */}
          {!isDesktop && !pickerTab && <Toolbar aria-hidden />}
          {!pickerTab && <UsageLimitBanner />}
          <Outlet />
        </Box>
      </Box>
      <DiscardChangesDialog
        description={t('auth.signOutUnsavedDescription')}
        discardLabel={t('auth.signOutDiscard')}
        onDiscard={() => {
          setConfirmingSignOut(false);
          void endSession();
        }}
        onKeep={() => setConfirmingSignOut(false)}
        open={confirmingSignOut}
        title={t('auth.signOutUnsavedTitle')}
      />
      <ExtensionActionDialogHost />
      <ExtensionActionConfirmHost />
      <ExtensionRecordPickerHost />
      <CommandPalette />
      <ExtensionRunWatcher />
      <NativeWarmup />
    </Fragment>
  );
};
