// @vitest-environment jsdom
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import {
  createMemoryHistory,
  createRootRoute,
  createRouter,
  RouterProvider,
} from '@tanstack/react-router';
import { render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import '../../i18n';
import { listSavedViews } from './api';
import { SavedSearchTabs } from './SavedSearchTabs';
import type { SavedView } from './schemas';

vi.mock('./api', async (importOriginal) => ({
  ...(await importOriginal<typeof import('./api')>()),
  listSavedViews: vi.fn(),
}));

const view = (id: string, name: string, blueprint: string): SavedView => ({
  id,
  owner_user_id: '11111111-1111-4111-8111-111111111111',
  kind: 'explorer_search',
  name,
  description: null,
  visibility: 'workspace',
  state: { blueprint },
  created_at: '2026-12-01T00:00:00Z',
  updated_at: '2026-12-01T00:00:00Z',
});
const reserved = '22222222-2222-4222-8222-222222222222';

const renderTabs = (activeId?: string) => {
  const router = createRouter({
    history: createMemoryHistory(),
    routeTree: createRootRoute({
      component: () => (
        <SavedSearchTabs activeId={activeId} blueprint="vehicle" locked />
      ),
    }),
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

describe('SavedSearchTabs', () => {
  it("links to the blueprint's saved searches beside All, marking the open one", async () => {
    vi.mocked(listSavedViews).mockResolvedValue([
      view(reserved, 'Reserved vehicles', 'vehicle'),
      view('33333333-3333-4333-8333-333333333333', 'Open orders', 'order'),
    ]);
    renderTabs(reserved);

    const open = await screen.findByRole('link', { name: 'Reserved vehicles' });
    expect(open.getAttribute('aria-current')).toBe('page');
    expect(open.getAttribute('href')).toBe(`/explore?savedView=${reserved}`);
    expect(
      screen.getByRole('link', { name: 'All' }).getAttribute('aria-current'),
    ).toBeNull();
    expect(screen.queryByRole('link', { name: 'Open orders' })).toBeNull();
  });

  it('shows nothing while the blueprint has no saved search', async () => {
    vi.mocked(listSavedViews).mockResolvedValue([
      view(reserved, 'Open orders', 'order'),
    ]);
    renderTabs();

    await vi.waitFor(() => expect(listSavedViews).toHaveBeenCalled());
    expect(screen.queryByRole('navigation')).toBeNull();
  });
});
