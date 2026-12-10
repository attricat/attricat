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
import '../../../i18n';
import { listSidebarExploreNavigation } from '../../workspace/api';
import { RecordPageEyebrow } from './RecordPageEyebrow';

vi.mock('../../workspace/api', async (importOriginal) => ({
  ...(await importOriginal<typeof import('../../workspace/api')>()),
  listSidebarExploreNavigation: vi.fn(),
}));

const renderEyebrow = () => {
  const router = createRouter({
    history: createMemoryHistory(),
    routeTree: createRootRoute({
      component: () => (
        <RecordPageEyebrow
          blueprint={{ code: 'orders', name: 'Orders', version: 3 }}
          label="Record"
        />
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

describe('RecordPageEyebrow', () => {
  it('opens the locked list a shortcut to the blueprint opens', async () => {
    vi.mocked(listSidebarExploreNavigation).mockResolvedValue([
      { blueprint_code: 'orders', blueprint_name: 'Orders', section: 'Sales' },
    ]);
    renderEyebrow();

    const link = await screen.findByRole('link', { name: 'See all: Orders' });
    await vi.waitFor(() =>
      expect(link.getAttribute('href')).toBe(
        '/explore?blueprint=orders&locked=true',
      ),
    );
  });

  it("opens the blueprint version's records without a shortcut", async () => {
    vi.mocked(listSidebarExploreNavigation).mockResolvedValue([
      { blueprint_code: 'items', blueprint_name: 'Items' },
    ]);
    renderEyebrow();

    const link = await screen.findByRole('link', { name: 'See all: Orders' });
    await vi.waitFor(() =>
      expect(listSidebarExploreNavigation).toHaveBeenCalled(),
    );
    expect(link.getAttribute('href')).toBe(
      '/explore?blueprint=orders&version=3',
    );
  });
});
