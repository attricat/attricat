// @vitest-environment jsdom
import { ThemeProvider } from '@mui/material';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from '@testing-library/react';
import type {
  ComponentProps,
  ComponentPropsWithoutRef,
  ElementType,
  ReactNode,
} from 'react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { clientConfigQueryKey, type ClientConfig } from '../app/clientConfig';
import { makeTheme } from '../app/theme';
import '../i18n';
import { currentSession } from '../features/auth/api';
import { getUnreadCount } from '../features/notifications/api';
import { recordQueryKeys } from '../features/records/queryKeys';
import { listSidebarExploreNavigation } from '../features/workspace/api';
import { CompactSideNavigation } from './CompactSideNavigation';
import { MobileSideNavigation } from './MobileSideNavigation';

let currentPathname = '/explore';
let currentLocked = true;
let currentRecordId: string | undefined;

vi.mock('@tanstack/react-router', async () => {
  const { createElement, forwardRef } = await import('react');

  const Link = forwardRef<
    HTMLAnchorElement,
    ComponentPropsWithoutRef<'a'> & {
      children: ReactNode;
      search?: Record<string, string | boolean>;
      to: string;
    }
  >(({ children, onClick, search, to, ...props }, ref) => {
    const query = new URLSearchParams(
      Object.entries(search ?? {}).map(([key, value]) => [key, String(value)]),
    );
    const href = query.size ? `${to}?${query}` : to;

    return (
      <a
        {...props}
        href={href}
        onClick={(event) => {
          event.preventDefault();
          onClick?.(event);
        }}
        ref={ref}
      >
        {children}
      </a>
    );
  });

  return {
    createLink: <T,>(Component: T) =>
      forwardRef((props, ref) =>
        createElement(Component as ElementType, {
          ...props,
          component: Link,
          ref,
        }),
      ),
    Link,
    useParams: ({
      select,
    }: {
      select: (params: { recordId?: string }) => unknown;
    }) => select({ recordId: currentRecordId }),
    useRouterState: ({
      select,
    }: {
      select: (state: {
        location: {
          pathname: string;
          search: { blueprint: string; locked: boolean };
        };
      }) => unknown;
    }) =>
      select({
        location: {
          pathname: currentPathname,
          search: { blueprint: 'products', locked: currentLocked },
        },
      }),
  };
});

vi.mock('../features/auth/api', () => ({
  currentSession: vi.fn(),
  fetchAccountWorkspaces: vi.fn(async () => ({ workspaces: [] })),
}));

vi.mock('../features/notifications/api', () => ({
  getUnreadCount: vi.fn(),
}));

vi.mock('../features/workspace/api', () => ({
  listSidebarExploreNavigation: vi.fn(),
}));

vi.mock('../features/extensions/ExtensionOutlet', () => ({
  ExtensionOutlet: ({
    navigationDisplay,
    onBrowseExtensions,
    onNavigate,
  }: {
    navigationDisplay?: string;
    onBrowseExtensions?: () => void;
    onNavigate?: () => void;
  }) =>
    navigationDisplay === 'all' ? (
      <>
        <span>Extension routes</span>
        <a
          href="/manage/extensions"
          onClick={(event) => {
            event.preventDefault();
            onBrowseExtensions?.();
            onNavigate?.();
          }}
        >
          Browse extensions
        </a>
      </>
    ) : null,
}));

const Providers = ({
  children,
  client,
}: {
  children: ReactNode;
  client: QueryClient;
}) => (
  <ThemeProvider theme={makeTheme('light')}>
    <QueryClientProvider client={client}>{children}</QueryClientProvider>
  </ThemeProvider>
);

const renderNavigation = (
  onNavigate = vi.fn(),
  {
    compact = false,
    clientConfig,
    ...props
  }: { compact?: boolean; clientConfig?: ClientConfig } & Partial<
    ComponentProps<typeof CompactSideNavigation>
  > = {},
) => {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  if (clientConfig) {
    client.setQueryData(clientConfigQueryKey, clientConfig);
  }

  render(
    <Providers client={client}>
      {compact ? (
        <CompactSideNavigation {...props} />
      ) : (
        <MobileSideNavigation onNavigate={onNavigate} />
      )}
    </Providers>,
  );

  return onNavigate;
};

beforeEach(() => {
  currentPathname = '/explore';
  currentLocked = true;
  currentRecordId = undefined;
  vi.mocked(currentSession).mockResolvedValue(null);
  vi.mocked(listSidebarExploreNavigation).mockResolvedValue([
    { blueprint_code: 'products', blueprint_name: 'Products' },
  ]);
});

describe('SideNavigation', () => {
  it('disables Agents with the reason when no provider is configured', async () => {
    vi.mocked(currentSession).mockResolvedValue({
      agents_configured: false,
      agents_enabled: true,
      capabilities: { agents_run: true },
    } as never);
    renderNavigation();
    fireEvent.click(
      screen.getByRole('button', { name: 'Back to main navigation' }),
    );

    const agents = await screen.findByRole('button', { name: 'Agents' });
    await waitFor(() =>
      expect(agents.getAttribute('aria-disabled')).toBe('true'),
    );
    expect(screen.queryByRole('link', { name: 'Agents' })).toBeNull();
    fireEvent.mouseOver(agents.parentElement!);
    expect((await screen.findByRole('tooltip')).textContent).toBe(
      'Agents are unavailable until an administrator configures an AI provider.',
    );
  });

  it('replaces the mobile primary navigation with sub-navigation and supports going back', async () => {
    vi.mocked(currentSession).mockResolvedValue({
      capabilities: { agents_run: true },
    } as never);
    const onNavigate = renderNavigation();

    expect(screen.getByRole('heading', { name: /^browse$/i })).toBeTruthy();
    expect(screen.getByRole('link', { name: 'All records' })).toBeTruthy();
    expect(await screen.findByRole('link', { name: 'Products' })).toBeTruthy();
    expect(screen.queryByRole('link', { name: 'Agents' })).toBeNull();

    fireEvent.click(
      screen.getByRole('button', { name: 'Back to main navigation' }),
    );
    fireEvent.click(screen.getByRole('button', { name: 'Manage' }));

    expect(screen.getByRole('heading', { name: 'Manage' })).toBeTruthy();
    expect(
      screen.getByRole('button', { name: 'Back to main navigation' }),
    ).toBeTruthy();
    expect(screen.queryByRole('link', { name: 'Agents' })).toBeNull();
    expect(
      await screen.findByRole('link', { name: 'Blueprints' }),
    ).toBeTruthy();

    fireEvent.click(
      screen.getByRole('button', { name: 'Back to main navigation' }),
    );
    fireEvent.click(screen.getByRole('link', { name: 'Apps' }));

    expect(screen.getByRole('heading', { name: 'Apps' })).toBeTruthy();
    expect(screen.getByText('Extension routes')).toBeTruthy();
    expect(screen.queryByRole('link', { name: 'Agents' })).toBeNull();
    fireEvent.click(screen.getByRole('link', { name: 'Browse extensions' }));
    expect(onNavigate).toHaveBeenCalledOnce();

    fireEvent.click(
      screen.getByRole('button', { name: 'Back to main navigation' }),
    );

    expect(await screen.findByRole('link', { name: 'Agents' })).toBeTruthy();
    expect(screen.queryByRole('link', { name: 'Blueprints' })).toBeNull();
  });

  it('names the workspace over the logo and as the Explorer heading', async () => {
    vi.mocked(currentSession).mockResolvedValue({
      capabilities: {},
      workspace_name: 'Acme catalog',
    } as never);
    renderNavigation(vi.fn(), { compact: true, exploreOpen: true });

    expect(
      await screen.findByRole('heading', { name: 'Acme catalog' }),
    ).toBeTruthy();
    // The pane and its entry point keep the Explorer's name.
    expect(screen.getByRole('navigation', { name: /^browse$/i })).toBeTruthy();
    expect(screen.getByRole('button', { name: /^browse$/i })).toBeTruthy();
    const logo = screen.getByRole('link', { name: 'Attricat dashboard' });
    fireEvent.mouseOver(logo);
    expect(await screen.findByRole('tooltip')).toHaveProperty(
      'textContent',
      'Acme catalog',
    );
  });

  it('opens the dashboard from the logo and closes the open pane', () => {
    const onExploreOpenChange = vi.fn();
    renderNavigation(vi.fn(), {
      compact: true,
      exploreOpen: true,
      onExploreOpenChange,
    });

    const logo = screen.getByRole('link', { name: 'Attricat dashboard' });
    expect(logo.getAttribute('href')).toBe('/');
    fireEvent.click(logo);
    expect(onExploreOpenChange).toHaveBeenCalledWith(false);
  });

  it('closes the mobile drawer when the logo opens the dashboard', () => {
    currentPathname = '/';
    const onNavigate = renderNavigation();

    fireEvent.click(screen.getByRole('link', { name: 'Attricat dashboard' }));
    expect(onNavigate).toHaveBeenCalledOnce();
  });

  it('names the mobile Explorer section after the workspace', async () => {
    vi.mocked(currentSession).mockResolvedValue({
      capabilities: {},
      workspace_name: 'Acme catalog',
    } as never);
    renderNavigation();

    expect(
      await screen.findByRole('heading', { name: 'Acme catalog' }),
    ).toBeTruthy();
  });

  it('links to the documentation from the Manage pane in a new tab', () => {
    renderNavigation(vi.fn(), { compact: true, manageOpen: true });

    const link = within(
      screen.getByRole('navigation', { name: 'Manage' }),
    ).getByRole('link', { name: /Documentation/ });
    expect(link.getAttribute('href')).toBe('https://docs.attricat.com/');
    expect(link.getAttribute('target')).toBe('_blank');
    expect(link.getAttribute('rel')).toBe('noopener noreferrer');
  });

  it('shows the documentation link in the mobile Manage section', () => {
    const onNavigate = renderNavigation();

    fireEvent.click(
      screen.getByRole('button', { name: 'Back to main navigation' }),
    );
    expect(screen.queryByRole('link', { name: /Documentation/ })).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Manage' }));
    fireEvent.click(screen.getByRole('link', { name: /Documentation/ }));

    expect(onNavigate).toHaveBeenCalledOnce();
  });

  it('links workspace managers to billing where the deployment has it', async () => {
    const workspaceId = '223e4567-e89b-12d3-a456-426614174000';
    const clientConfig: ClientConfig = {
      default_language: null,
      sign_in_workspace: null,
      faro: null,
      web_url: null,
      billing_url: 'https://billing.example.test/workspaces/{workspace_id}',
    };
    for (const workspaceManage of [true, false]) {
      vi.mocked(currentSession).mockResolvedValue({
        capabilities: { workspace_manage: workspaceManage },
        email: 'ada@example.test',
        workspace_id: workspaceId,
      } as never);
      renderNavigation(vi.fn(), { compact: true, clientConfig });
      fireEvent.click(screen.getByRole('button', { name: 'Account' }));
      await screen.findByText('ada@example.test');

      const billing = screen.queryByRole('menuitem', { name: /Billing/ });
      if (workspaceManage) {
        expect(billing?.getAttribute('href')).toBe(
          `https://billing.example.test/workspaces/${workspaceId}`,
        );
        expect(billing?.getAttribute('target')).toBe('_blank');
      } else {
        expect(billing).toBeNull();
      }
      cleanup();
    }
  });

  it('offers no billing without a billing address', async () => {
    vi.mocked(currentSession).mockResolvedValue({
      capabilities: { workspace_manage: true },
      email: 'ada@example.test',
      workspace_id: '223e4567-e89b-12d3-a456-426614174000',
    } as never);
    renderNavigation(vi.fn(), { compact: true });
    fireEvent.click(screen.getByRole('button', { name: 'Account' }));
    await screen.findByText('ada@example.test');

    expect(screen.queryByRole('menuitem', { name: /Billing/ })).toBeNull();
  });

  it('opens the profile and signs out from the account menu', async () => {
    vi.mocked(currentSession).mockResolvedValue({
      capabilities: {},
      display_name: 'Ada Owner',
      email: 'ada@example.test',
    } as never);
    const onSignOut = vi.fn();
    renderNavigation(vi.fn(), { compact: true, onSignOut });

    expect(screen.queryByRole('menuitem', { name: 'Sign out' })).toBeNull();
    const account = screen.getByRole('button', { name: 'Account' });
    fireEvent.click(account);

    expect(account.getAttribute('aria-expanded')).toBe('true');
    expect(await screen.findByText('Ada Owner')).toBeTruthy();
    expect(screen.getByText('ada@example.test')).toBeTruthy();
    expect(
      screen.getByRole('menuitem', { name: 'Profile' }).getAttribute('href'),
    ).toBe('/profile');
    expect(screen.getByRole('menuitem', { name: 'Dark mode' })).toBeTruthy();
    const documentation = screen.getByRole('menuitem', {
      name: /Documentation/,
    });
    expect(documentation.getAttribute('href')).toBe(
      'https://docs.attricat.com/',
    );
    expect(documentation.getAttribute('target')).toBe('_blank');
    fireEvent.click(screen.getByRole('menuitem', { name: 'Sign out' }));

    expect(onSignOut).toHaveBeenCalledOnce();
    await waitFor(() =>
      expect(screen.queryByRole('menuitem', { name: 'Sign out' })).toBeNull(),
    );
  });

  it('keeps compact Explore and Manage panels mutually exclusive', async () => {
    const onManageOpenChange = vi.fn();
    renderNavigation(vi.fn(), {
      compact: true,
      onManageOpenChange,
    });

    fireEvent.click(screen.getByRole('link', { name: 'Manage' }));
    onManageOpenChange.mockClear();
    fireEvent.click(screen.getByRole('button', { name: /^browse$/i }));

    expect(onManageOpenChange).toHaveBeenCalledOnce();
    expect(onManageOpenChange).toHaveBeenCalledWith(false);
    expect(screen.queryByRole('navigation', { name: 'Manage' })).toBeNull();
    expect(screen.getByRole('navigation', { name: /^browse$/i })).toBeTruthy();
  });

  it('keeps a locked blueprint when the compact Explore item opens its pane', () => {
    const onExploreOpenChange = vi.fn();
    // Collapsed by the user while the locked blueprint stays open.
    renderNavigation(vi.fn(), {
      compact: true,
      exploreOpen: false,
      onExploreOpenChange,
    });

    const explore = screen.getByRole('button', { name: /^browse$/i });
    expect(explore.getAttribute('href')).toBeNull();
    expect(explore.getAttribute('aria-expanded')).toBe('false');
    fireEvent.click(explore);

    expect(onExploreOpenChange).toHaveBeenCalledWith(true);
  });

  it('keeps the compact Explore pane open when its item is clicked again', () => {
    const onExploreOpenChange = vi.fn();
    renderNavigation(vi.fn(), {
      compact: true,
      exploreOpen: true,
      onExploreOpenChange,
    });

    const explore = screen.getByRole('button', { name: /^browse$/i });
    expect(explore.getAttribute('aria-expanded')).toBe('true');
    fireEvent.click(explore);

    expect(onExploreOpenChange).not.toHaveBeenCalledWith(false);
    expect(explore.getAttribute('aria-expanded')).toBe('true');
  });

  it('opens all records from the compact Explore item without a locked blueprint', () => {
    currentLocked = false;
    renderNavigation(vi.fn(), { compact: true });

    expect(
      screen.getByRole('link', { name: /^browse$/i }).getAttribute('href'),
    ).toBe('/explore');
  });

  it('follows route changes in the mobile drawer', () => {
    const client = new QueryClient({
      defaultOptions: { queries: { retry: false } },
    });
    const view = render(
      <Providers client={client}>
        <MobileSideNavigation />
      </Providers>,
    );
    expect(screen.getByRole('heading', { name: /^browse$/i })).toBeTruthy();

    currentPathname = '/manage/extensions';
    view.rerender(
      <Providers client={client}>
        <MobileSideNavigation />
      </Providers>,
    );
    expect(screen.getByRole('heading', { name: 'Manage' })).toBeTruthy();

    currentPathname = '/extensions';
    view.rerender(
      <Providers client={client}>
        <MobileSideNavigation />
      </Providers>,
    );
    expect(screen.getByRole('heading', { name: 'Apps' })).toBeTruthy();
  });

  it('switches from the compact Apps pane to Manage when browsing extensions', () => {
    renderNavigation(vi.fn(), { compact: true });
    fireEvent.click(screen.getByRole('link', { name: 'Apps' }));
    fireEvent.click(screen.getByRole('link', { name: 'Browse extensions' }));

    expect(screen.queryByRole('navigation', { name: 'Apps' })).toBeNull();
    expect(screen.getByRole('navigation', { name: 'Manage' })).toBeTruthy();
  });

  it('closes the compact Apps panel when navigating to Profile', () => {
    renderNavigation(vi.fn(), { compact: true });
    fireEvent.click(screen.getByRole('link', { name: 'Apps' }));
    expect(screen.getByRole('navigation', { name: 'Apps' })).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: 'Account' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Profile' }));
    expect(screen.queryByRole('navigation', { name: 'Apps' })).toBeNull();
  });

  it('renders a pinned Explore item as a selected link without a nested button', async () => {
    const onNavigate = renderNavigation();
    const productsLink = await screen.findByRole('link', { name: 'Products' });

    expect(productsLink.getAttribute('href')).toBe(
      '/explore?blueprint=products&locked=true',
    );
    expect(productsLink.className).toContain('Mui-selected');
    expect(productsLink.querySelector('a')).toBeNull();
    expect(within(productsLink).queryByRole('button')).toBeNull();

    fireEvent.click(productsLink);

    expect(onNavigate).toHaveBeenCalledOnce();
  });

  it("selects the shortcut to an open record's blueprint", async () => {
    currentPathname = '/records/r1';
    currentRecordId = 'r1';
    const client = new QueryClient({
      defaultOptions: { queries: { retry: false } },
    });
    // The record page has loaded the record's form.
    client.setQueryData(recordQueryKeys.form('r1'), {
      blueprint: { blueprint: { code: 'products' } },
    } as never);
    render(
      <Providers client={client}>
        <MobileSideNavigation onNavigate={vi.fn()} />
      </Providers>,
    );
    fireEvent.click(screen.getByRole('button', { name: 'Browse' }));

    const productsLink = await screen.findByRole('link', { name: 'Products' });
    expect(productsLink.className).toContain('Mui-selected');
    expect(
      screen.getByRole('link', { name: 'All records' }).className,
    ).not.toContain('Mui-selected');
  });

  it('starts sections collapsed and opens one at a time', async () => {
    const workspaceId = '00000000-0000-4000-8000-000000000001';
    const key = `attricat.explore-navigation.expanded.${workspaceId}`;
    vi.mocked(currentSession).mockResolvedValue({
      capabilities: {},
      workspace_id: workspaceId,
    } as never);
    vi.mocked(listSidebarExploreNavigation).mockResolvedValue([
      { blueprint_code: 'orders', blueprint_name: 'Orders', section: 'Sales' },
      { blueprint_code: 'customers', blueprint_name: 'Customers' },
      {
        blueprint_code: 'products',
        blueprint_name: 'Products',
        section: 'Sales',
      },
      { blueprint_code: 'items', blueprint_name: 'Items', section: 'Stock' },
    ]);
    localStorage.clear();
    try {
      renderNavigation();
      const sales = await screen.findByRole('button', { name: 'Sales' });
      const stock = screen.getByRole('button', { name: 'Stock' });
      expect(sales.getAttribute('aria-expanded')).toBe('false');
      expect(stock.getAttribute('aria-expanded')).toBe('false');
      expect(screen.queryByRole('link', { name: 'Orders' })).toBeNull();
      expect(screen.queryByRole('link', { name: 'Items' })).toBeNull();
      // The open Products blueprint is inside the collapsed section.
      expect(sales.className).toContain('Mui-selected');
      // Sections come first, then the shortcuts outside any section.
      const shortcutsHeading = screen.getByText('Shortcuts');
      expect(
        stock.compareDocumentPosition(shortcutsHeading) &
          Node.DOCUMENT_POSITION_FOLLOWING,
      ).toBeTruthy();
      expect(screen.getByRole('link', { name: 'Customers' })).toBeTruthy();

      fireEvent.click(sales);
      expect(sales.getAttribute('aria-expanded')).toBe('true');
      expect(
        within(screen.getByRole('group', { name: 'Sales' }))
          .getAllByRole('link')
          .map((link) => link.getAttribute('aria-label')),
      ).toEqual(['Orders', 'Products']);
      expect(localStorage.getItem(key)).toBe('Sales');

      // Opening another section closes the open one.
      fireEvent.click(stock);
      expect(stock.getAttribute('aria-expanded')).toBe('true');
      expect(sales.getAttribute('aria-expanded')).toBe('false');
      expect(await screen.findByRole('link', { name: 'Items' })).toBeTruthy();
      await waitFor(() =>
        expect(screen.queryByRole('link', { name: 'Orders' })).toBeNull(),
      );
      expect(localStorage.getItem(key)).toBe('Stock');

      fireEvent.click(stock);
      expect(stock.getAttribute('aria-expanded')).toBe('false');
      expect(localStorage.getItem(key)).toBeNull();
    } finally {
      localStorage.clear();
    }
  });

  it('reopens the last opened section after reloading', async () => {
    const workspaceId = '00000000-0000-4000-8000-000000000001';
    vi.mocked(currentSession).mockResolvedValue({
      capabilities: {},
      workspace_id: workspaceId,
    } as never);
    vi.mocked(listSidebarExploreNavigation).mockResolvedValue([
      { blueprint_code: 'orders', blueprint_name: 'Orders', section: 'Sales' },
      { blueprint_code: 'items', blueprint_name: 'Items', section: 'Stock' },
    ]);
    localStorage.setItem(
      `attricat.explore-navigation.expanded.${workspaceId}`,
      'Sales',
    );
    try {
      renderNavigation();
      await waitFor(() =>
        expect(
          screen
            .getByRole('button', { name: 'Sales' })
            .getAttribute('aria-expanded'),
        ).toBe('true'),
      );
      expect(screen.getByRole('link', { name: 'Orders' })).toBeTruthy();
      expect(
        screen
          .getByRole('button', { name: 'Stock' })
          .getAttribute('aria-expanded'),
      ).toBe('false');
      expect(screen.queryByRole('link', { name: 'Items' })).toBeNull();
    } finally {
      localStorage.clear();
    }
  });
  it('names the unread count on the inbox link and selects it on the inbox', async () => {
    vi.mocked(currentSession).mockResolvedValue({
      user_id: '00000000-0000-4000-8000-000000000020',
      workspace_id: '00000000-0000-4000-8000-000000000021',
    } as never);
    vi.mocked(getUnreadCount).mockResolvedValue({ count: 3 });
    currentPathname = '/inbox';
    renderNavigation(vi.fn(), { compact: true });

    const inbox = await screen.findByRole('link', {
      name: 'Inbox, 3 unread notifications',
    });
    expect(inbox.getAttribute('href')).toBe('/inbox');
    expect(inbox.className).toContain('Mui-selected');
  });

  it('names the inbox plainly without unread notifications', async () => {
    vi.mocked(currentSession).mockResolvedValue({
      user_id: '00000000-0000-4000-8000-000000000020',
      workspace_id: '00000000-0000-4000-8000-000000000021',
    } as never);
    vi.mocked(getUnreadCount).mockResolvedValue({ count: 0 });
    currentPathname = '/inboxes';
    renderNavigation(vi.fn(), { compact: true });

    await waitFor(() => expect(getUnreadCount).toHaveBeenCalled());
    const inbox = screen.getByRole('link', { name: 'Inbox' });
    expect(inbox.className).not.toContain('Mui-selected');
  });
});
