// @vitest-environment jsdom
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import {
  createMemoryHistory,
  createRootRoute,
  createRouter,
  RouterProvider,
} from '@tanstack/react-router';
import { render, screen, within } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import '../../i18n';
import { currentSession } from '../auth/api';
import { listSidebarExploreNavigation } from '../workspace/api';
import { DashboardPage } from './DashboardPage';

vi.mock('../auth/api', async (importOriginal) => ({
  ...(await importOriginal<typeof import('../auth/api')>()),
  currentSession: vi.fn(),
}));
vi.mock('../workspace/api', async (importOriginal) => ({
  ...(await importOriginal<typeof import('../workspace/api')>()),
  listSidebarExploreNavigation: vi.fn(),
}));

const renderPage = () => {
  const router = createRouter({
    history: createMemoryHistory(),
    routeTree: createRootRoute({ component: DashboardPage }),
  });
  render(
    <QueryClientProvider
      client={
        new QueryClient({ defaultOptions: { queries: { retry: false } } })
      }
    >
      <RouterProvider router={router as never} />
    </QueryClientProvider>,
  );
};

const signInWith = (capabilities: Record<string, boolean>) =>
  vi.mocked(currentSession).mockResolvedValue({ capabilities } as never);

describe('DashboardPage', () => {
  beforeEach(() => signInWith({}));

  it('shows a card for each section, then the ungrouped shortcuts', async () => {
    vi.mocked(listSidebarExploreNavigation).mockResolvedValue([
      { blueprint_code: 'notes', blueprint_name: 'Notes' },
      { blueprint_code: 'orders', blueprint_name: 'Orders', section: 'Sales' },
      { blueprint_code: 'items', blueprint_name: 'Items', section: 'Stock' },
    ]);
    renderPage();

    const sales = await screen.findByRole('region', { name: 'Sales' });
    expect(
      screen
        .getAllByRole('heading', { level: 2 })
        .map((heading) => heading.textContent),
    ).toEqual(['Sales', 'Stock', 'Shortcuts']);
    expect(
      within(sales).getByRole('link', { name: 'Orders' }).getAttribute('href'),
    ).toBe('/?blueprint=orders&locked=true');
  });

  it('offers setting up shortcuts only to those who may', async () => {
    vi.mocked(listSidebarExploreNavigation).mockResolvedValue([]);
    signInWith({ workspace_navigation_manage: true });
    renderPage();

    const setUp = await screen.findByRole('link', { name: 'Set up shortcuts' });
    expect(setUp.getAttribute('href')).toBe('/manage/workspace/navigation');
  });

  it('explains an empty dashboard to everyone else', async () => {
    vi.mocked(listSidebarExploreNavigation).mockResolvedValue([]);
    renderPage();

    expect(await screen.findByText('No shortcuts yet')).toBeTruthy();
    expect(screen.queryByRole('link')).toBeNull();
  });

  it('reports shortcuts that fail to load', async () => {
    vi.mocked(listSidebarExploreNavigation).mockRejectedValue(
      new Error('offline'),
    );
    renderPage();

    expect(await screen.findByRole('alert')).toBeTruthy();
    expect(screen.queryByText('No shortcuts yet')).toBeNull();
  });
});
