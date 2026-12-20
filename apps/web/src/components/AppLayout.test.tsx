// @vitest-environment jsdom
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it, vi } from 'vitest';
import '../i18n';
import { AppLayout } from './AppLayout';
import { SessionErrorState } from './SessionErrorStates';
import { authQueryKeys } from '../features/auth/queryKeys';
import { clientConfigQueryKey } from '../app/clientConfig';
import { ApiRequestError } from '../api/request';

let pathname = '/attricat';
let search: Record<string, unknown> = {};
let isDesktop = true;
/** The route the router still draws, while `pathname` is already the next. */
let drawnRouteId = '/attricat';

const {
  currentSessionMock,
  hasUnsavedChangesGuardMock,
  logoutMock,
  navigateMock,
} = vi.hoisted(() => ({
  hasUnsavedChangesGuardMock: vi.fn(() => false),
  currentSessionMock: vi.fn(),
  logoutMock: vi.fn(),
  navigateMock: vi.fn(),
}));

vi.mock('@tanstack/react-router', () => ({
  Navigate: ({
    params,
    to,
  }: {
    params?: { identifier: string };
    to: string;
  }) => (
    <div
      data-identifier={params?.identifier}
      data-testid="navigate"
      data-to={to}
    />
  ),
  Outlet: () => <div data-testid="page" />,
  useNavigate: () => navigateMock,
  useRouterState: ({ select }: { select: (state: unknown) => unknown }) =>
    select({
      location: { pathname, search },
      matches: [{ routeId: drawnRouteId }],
    }),
}));

vi.mock('@mui/material', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@mui/material')>()),
  useMediaQuery: () => isDesktop,
}));

vi.mock('../features/drafts/UnsavedChangesGuard', () => ({
  hasUnsavedChangesGuard: hasUnsavedChangesGuardMock,
}));
vi.mock('../features/auth/api', () => ({
  currentSession: currentSessionMock,
  fetchSampleLogins: async () => null,
  logout: logoutMock,
}));

// Shell-level extension surfaces have their own tests.
vi.mock('../features/extensions/ExtensionActionDialogHost', () => ({
  ExtensionActionDialogHost: () => null,
}));
vi.mock('../features/usage/UsageLimitBanner', () => ({
  UsageLimitBanner: () => null,
}));
vi.mock('../features/extensions/ExtensionRecordPickerHost', () => ({
  ExtensionRecordPickerHost: () => null,
}));
vi.mock('../features/extension-runs/ExtensionRunWatcher', () => ({
  ExtensionRunWatcher: () => null,
}));

const { Navigation } = vi.hoisted(() => {
  const Navigation = ({
    onExploreOpenChange,
    onSignOut,
  }: {
    onExploreOpenChange?: (open: boolean) => void;
    onSignOut?: () => void;
  }) => (
    <>
      <button onClick={() => onExploreOpenChange?.(true)}>Open Explore</button>
      <button onClick={onSignOut}>Sign out</button>
    </>
  );
  return { Navigation };
});
vi.mock('./CompactSideNavigation', () => ({
  CompactSideNavigation: Navigation,
}));
vi.mock('./MobileSideNavigation', () => ({
  MobileSideNavigation: Navigation,
}));

const session = {
  email: 'user@example.test',
  login_identifier: 'example.local',
  user_id: '123e4567-e89b-12d3-a456-426614174000',
  display_name: null,
  workspace_id: '223e4567-e89b-12d3-a456-426614174000',
};

const clientConfig = {
  default_language: null,
  sign_in_workspace: null as string | null,
  faro: null,
  web_url: null,
  billing_url: null as string | null,
};

const renderAppLayout = () => {
  const queryClient = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  queryClient.setQueryData(clientConfigQueryKey, clientConfig);
  const view = render(
    <QueryClientProvider client={queryClient}>
      <AppLayout />
    </QueryClientProvider>,
  );
  return { queryClient, unmount: view.unmount };
};

describe('SessionErrorState', () => {
  it('renders an accessible session error with a retry control', () => {
    const markup = renderToStaticMarkup(
      <SessionErrorState onRetry={vi.fn()} onSignOut={vi.fn()} />,
    );

    expect(markup).toContain('role="alert"');
    expect(markup).toContain('We couldn&#x27;t restore your session');
    expect(markup).toContain('Retry');
    // The retry button leads with an icon before its label.
    expect(markup).toMatch(
      /<button[^>]*>(<span[^>]*>.*?<\/span>)?Retry<\/button>/,
    );
    expect(markup).toMatch(/<button[^>]*>Sign out<\/button>/);
  });
});

describe('AppLayout session failures', () => {
  it('keeps the app open when refetching a signed-in session fails', async () => {
    currentSessionMock.mockResolvedValueOnce(session);
    const { queryClient } = renderAppLayout();
    await screen.findByRole('button', { name: 'Sign out' });

    currentSessionMock.mockRejectedValueOnce(new Error('Service unavailable'));
    await queryClient.refetchQueries({ queryKey: authQueryKeys.session() });

    await waitFor(() =>
      expect(queryClient.getQueryState(authQueryKeys.session())?.status).toBe(
        'error',
      ),
    );
    expect(screen.getByRole('button', { name: 'Sign out' })).toBeTruthy();
    expect(screen.queryByRole('alert')).toBeNull();
  });

  it('reports a session that could not be restored at all', async () => {
    currentSessionMock.mockRejectedValueOnce(new Error('Service unavailable'));
    renderAppLayout();

    expect((await screen.findByRole('alert')).textContent).toContain(
      "We couldn't restore your session",
    );
  });

  it('shows that the workspace is suspended instead of the app', async () => {
    currentSessionMock.mockRejectedValueOnce(
      new ApiRequestError(403, 'suspended', 'workspace_suspended'),
    );
    renderAppLayout();

    const alert = await screen.findByRole('alert');
    expect(alert.textContent).toContain('This workspace is suspended');
    expect(alert.textContent).not.toContain("We couldn't restore your session");
    expect(screen.getByRole('button', { name: 'Sign out' })).toBeTruthy();
  });
});

describe('AppLayout navigation', () => {
  it('uses the expanded navigation width on mobile', async () => {
    isDesktop = false;
    currentSessionMock.mockResolvedValue(session);
    renderAppLayout();
    const user = userEvent.setup();

    await user.click(
      await screen.findByRole('button', { name: 'Open navigation' }),
    );

    const navigation = await screen.findByRole('button', { name: 'Sign out' });
    const drawerPaper = navigation.closest('.MuiDrawer-paper');
    expect(drawerPaper).not.toBeNull();
    expect(window.getComputedStyle(drawerPaper as Element).width).toBe('264px');
    isDesktop = true;
  });

  it('leaves out the navigation in a tab a relationship picker opened', async () => {
    currentSessionMock.mockResolvedValue(session);
    search = { relationshipPicker: '323e4567-e89b-12d3-a456-426614174000' };
    try {
      renderAppLayout();
      expect(await screen.findByRole('main')).toBeTruthy();
      expect(screen.queryByRole('button', { name: 'Sign out' })).toBeNull();
    } finally {
      search = {};
    }
  });

  it('expands the desktop drawer when the Explore panel opens', async () => {
    currentSessionMock.mockResolvedValue(session);
    renderAppLayout();
    const user = userEvent.setup();
    const navigation = await screen.findByRole('button', { name: 'Sign out' });
    const drawerPaper = navigation.closest('.MuiDrawer-paper');

    await user.click(screen.getByRole('button', { name: 'Open Explore' }));

    await waitFor(() =>
      expect(window.getComputedStyle(drawerPaper as Element).width).toBe(
        '336px',
      ),
    );
  });

  it('toggles the desktop panel from the edge chevron and remembers a collapse', async () => {
    const stored = new Map<string, string>();
    vi.stubGlobal('localStorage', {
      getItem: (key: string) => stored.get(key) ?? null,
      removeItem: (key: string) => stored.delete(key),
      setItem: (key: string, value: string) => stored.set(key, value),
    });
    pathname = '/explore';
    currentSessionMock.mockResolvedValue(session);
    const { unmount } = renderAppLayout();
    const user = userEvent.setup();
    const paperWidth = async () =>
      window.getComputedStyle(
        (await screen.findByRole('button', { name: 'Sign out' })).closest(
          '.MuiDrawer-paper',
        ) as Element,
      ).width;
    expect(await paperWidth()).toBe('336px');

    await user.click(
      screen.getByRole('button', { name: 'Collapse navigation panel' }),
    );
    expect(await paperWidth()).toBe('88px');

    unmount();
    renderAppLayout();
    expect(await paperWidth()).toBe('88px');

    await user.click(
      screen.getByRole('button', { name: 'Expand navigation panel' }),
    );
    expect(await paperWidth()).toBe('336px');
    expect(stored.has('attricat.navigation-panel-collapsed')).toBe(false);

    await user.click(
      screen.getByRole('button', { name: 'Collapse navigation panel' }),
    );
    await user.click(screen.getByRole('button', { name: 'Open Explore' }));
    expect(await paperWidth()).toBe('336px');
    expect(stored.has('attricat.navigation-panel-collapsed')).toBe(false);
    pathname = '/attricat';
    vi.unstubAllGlobals();
  });

  it('hides the edge chevron on routes without a panel', async () => {
    currentSessionMock.mockResolvedValue(session);
    renderAppLayout();
    await screen.findByRole('button', { name: 'Sign out' });

    expect(
      screen.queryByRole('button', { name: /navigation panel/ }),
    ).toBeNull();
  });
});

describe('AppLayout signing in', () => {
  it('shows loading, not the page being left, until the sign-in page is drawn', async () => {
    pathname = '/login';
    currentSessionMock.mockResolvedValue(null);
    try {
      const { queryClient, unmount } = renderAppLayout();
      await waitFor(() =>
        expect(queryClient.getQueryData(authQueryKeys.session())).toBeNull(),
      );
      expect(screen.getByRole('status')).toBeTruthy();
      expect(screen.queryByTestId('page')).toBeNull();
      unmount();

      drawnRouteId = '/login';
      renderAppLayout();
      expect(await screen.findByTestId('page')).toBeTruthy();
    } finally {
      pathname = '/attricat';
      drawnRouteId = '/attricat';
    }
  });

  it('leads straight to the only workspace', async () => {
    currentSessionMock.mockResolvedValue(null);
    clientConfig.sign_in_workspace = 'acme.example';
    try {
      renderAppLayout();
      const { dataset } = await screen.findByTestId('navigate');
      expect(dataset.to).toBe('/login/$identifier');
      expect(dataset.identifier).toBe('acme.example');
      expect(screen.getByRole('status')).toBeTruthy();
    } finally {
      clientConfig.sign_in_workspace = null;
    }
  });
});

describe('AppLayout sign out', () => {
  it('redirects signed-in users away from login', async () => {
    pathname = '/login';
    currentSessionMock.mockResolvedValue(session);
    renderAppLayout();

    expect((await screen.findByTestId('navigate')).dataset.to).toBe('/');
    pathname = '/attricat';
  });

  it('redirects to login from a session error even when sign out fails', async () => {
    currentSessionMock.mockRejectedValueOnce(new Error('Service unavailable'));
    logoutMock.mockRejectedValueOnce(new Error('Service unavailable'));
    renderAppLayout();
    const user = userEvent.setup();

    await user.click(await screen.findByRole('button', { name: 'Sign out' }));

    await waitFor(() =>
      expect(navigateMock).toHaveBeenCalledWith({
        to: '/login',
        ignoreBlocker: true,
      }),
    );
  });

  it('asks before signing out over unsaved changes, and stays signed in on keep', async () => {
    currentSessionMock.mockResolvedValue(session);
    logoutMock.mockResolvedValue(undefined);
    hasUnsavedChangesGuardMock.mockReturnValue(true);
    renderAppLayout();
    const user = userEvent.setup();

    await user.click(await screen.findByRole('button', { name: 'Sign out' }));
    await screen.findByRole('dialog');
    expect(logoutMock).not.toHaveBeenCalled();

    await user.click(screen.getByRole('button', { name: 'Keep editing' }));
    expect(logoutMock).not.toHaveBeenCalled();

    await user.click(await screen.findByRole('button', { name: 'Sign out' }));
    await user.click(
      await screen.findByRole('button', { name: 'Discard and sign out' }),
    );
    await waitFor(() => expect(logoutMock).toHaveBeenCalledOnce());
    hasUnsavedChangesGuardMock.mockReturnValue(false);
  });

  it('keeps the session and provides a retry when sign out fails, then clears it after a successful retry', async () => {
    currentSessionMock.mockResolvedValue(session);
    logoutMock.mockRejectedValueOnce(new Error('Service unavailable'));
    logoutMock.mockResolvedValueOnce(undefined);
    const { queryClient } = renderAppLayout();
    const user = userEvent.setup();

    await user.click(await screen.findByRole('button', { name: 'Sign out' }));

    expect((await screen.findByRole('alert')).textContent).toContain(
      "We couldn't sign you out. Check your connection and try again.",
    );
    expect(screen.getByRole('button', { name: 'Retry sign out' })).toBeTruthy();
    expect(queryClient.getQueryData(authQueryKeys.session())).toEqual(session);
    queryClient.setQueryData(['protected'], 'account data');
    expect(navigateMock).not.toHaveBeenCalled();

    await user.click(screen.getByRole('button', { name: 'Retry sign out' }));

    await waitFor(() =>
      expect(queryClient.getQueryData(['protected'])).toBeUndefined(),
    );
    expect(navigateMock).toHaveBeenCalledWith({
      to: '/login',
      ignoreBlocker: true,
    });
  });
});
