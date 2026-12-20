// @vitest-environment jsdom
import { ThemeProvider } from '@mui/material';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import {
  createMemoryHistory,
  createRootRoute,
  createRouter,
  RouterProvider,
} from '@tanstack/react-router';
import { fireEvent, render, screen, within } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { makeTheme } from '../../app/theme';
import '../../i18n';
import { millisecondsPerDay } from '../../time/durations';
import { blueprintViewsStorageKeyPrefix } from '../explorer/constants';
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
      <ThemeProvider theme={makeTheme('light')}>
        <RouterProvider router={router as never} />
      </ThemeProvider>
    </QueryClientProvider>,
  );
};

const signInWith = (capabilities: Record<string, boolean>) =>
  vi.mocked(currentSession).mockResolvedValue({ capabilities } as never);

describe('DashboardPage', () => {
  beforeEach(() => {
    localStorage.clear();
    signInWith({});
  });

  it('greets the member by a link to their profile under the workspace name', async () => {
    vi.useFakeTimers({
      now: new Date('2026-12-03T09:00:00Z'),
      toFake: ['Date'],
    });
    vi.mocked(currentSession).mockResolvedValue({
      capabilities: {},
      display_name: 'Ada',
      time_zone: 'UTC',
      workspace_name: 'Acme',
    } as never);
    vi.mocked(listSidebarExploreNavigation).mockResolvedValue([]);
    renderPage();

    expect(
      await screen.findByRole('heading', { level: 1, name: 'Dashboard' }),
    ).toBeTruthy();
    const profile = await screen.findByRole('link', { name: 'Ada' });
    expect(screen.getByText('Acme')).toBeTruthy();
    expect(profile.getAttribute('href')).toBe('/profile');
    expect(profile.parentElement?.textContent).toBe(
      'Good morning, Ada. Good to see you.',
    );
    vi.useRealTimers();
  });

  it('greets a member without a display name by email', async () => {
    vi.useFakeTimers({
      now: new Date('2026-12-03T20:00:00Z'),
      toFake: ['Date'],
    });
    vi.mocked(currentSession).mockResolvedValue({
      capabilities: {},
      display_name: null,
      email: 'ada@example.test',
      time_zone: 'UTC',
      workspace_name: 'Acme',
    } as never);
    vi.mocked(listSidebarExploreNavigation).mockResolvedValue([]);
    renderPage();

    const profile = await screen.findByRole('link', {
      name: 'ada@example.test',
    });
    expect(profile.parentElement?.textContent).toBe(
      'Good evening, ada@example.test. Good to see you.',
    );
    vi.useRealTimers();
  });

  it('groups cards by section, then the ungrouped shortcuts', async () => {
    vi.mocked(listSidebarExploreNavigation).mockResolvedValue([
      { blueprint_code: 'notes', blueprint_name: 'Notes' },
      { blueprint_code: 'orders', blueprint_name: 'Orders', section: 'Sales' },
      { blueprint_code: 'items', blueprint_name: 'Items', section: 'Stock' },
    ]);
    renderPage();

    expect(
      await screen.findByRole('region', { name: 'Shortcuts' }),
    ).toBeTruthy();
    const sales = await screen.findByRole('region', { name: 'Sales' });
    expect(
      screen
        .getAllByRole('heading', { level: 3 })
        .map((heading) => heading.textContent),
    ).toEqual(['Sales', 'Stock', 'Not in a section']);
    expect(
      within(sales).getByRole('link', { name: 'Orders' }).getAttribute('href'),
    ).toBe('/explore?blueprint=orders&locked=true');
  });

  it('says when a blueprint was last viewed in this browser', async () => {
    const viewer = { user_id: 'ada', workspace_id: 'acme' };
    vi.mocked(currentSession).mockResolvedValue({
      ...viewer,
      capabilities: {},
    } as never);
    localStorage.setItem(
      `${blueprintViewsStorageKeyPrefix}acme.ada`,
      JSON.stringify({
        orders: new Date(Date.now() - 3 * millisecondsPerDay).toISOString(),
      }),
    );
    vi.mocked(listSidebarExploreNavigation).mockResolvedValue([
      { blueprint_code: 'orders', blueprint_name: 'Orders' },
      { blueprint_code: 'items', blueprint_name: 'Items' },
    ]);
    renderPage();

    expect(
      await screen.findByRole('link', {
        name: 'Orders Last viewed 3 days ago',
      }),
    ).toBeTruthy();
    expect(screen.getByRole('link', { name: 'Items' })).toBeTruthy();
  });

  it('filters by blueprint or section name', async () => {
    vi.mocked(listSidebarExploreNavigation).mockResolvedValue([
      { blueprint_code: 'notes', blueprint_name: 'Notes' },
      { blueprint_code: 'orders', blueprint_name: 'Orders', section: 'Sales' },
      { blueprint_code: 'leads', blueprint_name: 'Leads', section: 'Sales' },
    ]);
    renderPage();
    const filter = await screen.findByRole('searchbox', {
      name: 'Filter shortcuts',
    });
    const shown = () =>
      within(screen.getByRole('region', { name: 'Shortcuts' }))
        .queryAllByRole('link')
        .map(
          (link) =>
            within(link).getByText(/^(Orders|Leads|Notes)$/).textContent,
        );

    fireEvent.change(filter, { target: { value: ' ORD ' } });
    expect(shown()).toEqual(['Orders']);
    expect(
      screen.queryByRole('region', { name: 'Not in a section' }),
    ).toBeNull();
    fireEvent.change(filter, { target: { value: 'sales' } });
    expect(shown()).toEqual(['Orders', 'Leads']);
    fireEvent.change(filter, { target: { value: 'nothing' } });
    expect(shown()).toEqual([]);
    expect(screen.getByRole('status').textContent).toBe(
      'No shortcuts match this filter.',
    );
    fireEvent.change(filter, { target: { value: '' } });
    expect(shown()).toEqual(['Orders', 'Leads', 'Notes']);
  });

  it('offers a solution to those who may install one', async () => {
    vi.mocked(listSidebarExploreNavigation).mockResolvedValue([]);
    signInWith({ solution_packs_manage: true, blueprints_write: true });
    renderPage();

    const start = await screen.findByRole('link', {
      name: 'Start from a solution',
    });
    expect(start.getAttribute('href')).toBe('/manage/solutions');
  });

  it('offers a first blueprint to those who may only write blueprints', async () => {
    vi.mocked(listSidebarExploreNavigation).mockResolvedValue([]);
    signInWith({ blueprints_write: true });
    renderPage();

    const start = await screen.findByRole('link', {
      name: 'Create a blueprint',
    });
    expect(start.getAttribute('href')).toBe('/manage/blueprints/new');
  });

  it('explains an empty dashboard to everyone else', async () => {
    vi.mocked(listSidebarExploreNavigation).mockResolvedValue([]);
    renderPage();

    expect(await screen.findByText('Nothing to browse yet')).toBeTruthy();
    expect(screen.queryByRole('link', { name: /Start|Create/ })).toBeNull();
  });

  it('links to the documentation in a new tab', async () => {
    vi.mocked(listSidebarExploreNavigation).mockResolvedValue([]);
    renderPage();

    const link = await screen.findByRole('link', { name: /Documentation/ });
    expect(link.getAttribute('href')).toBe('https://docs.attricat.com/');
    expect(link.getAttribute('target')).toBe('_blank');
  });

  it('reports shortcuts that fail to load', async () => {
    vi.mocked(listSidebarExploreNavigation).mockRejectedValue(
      new Error('offline'),
    );
    renderPage();

    expect(await screen.findByRole('alert')).toBeTruthy();
    expect(screen.queryByText('Nothing to browse yet')).toBeNull();
  });
});
