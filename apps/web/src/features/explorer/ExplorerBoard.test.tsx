// @vitest-environment jsdom
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import {
  createMemoryHistory,
  createRootRoute,
  createRouter,
  RouterProvider,
} from '@tanstack/react-router';
import { render, screen, within } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import '../../i18n';
import { searchRecordCards } from '../records/api';
import { ExplorerBoard } from './ExplorerBoard';

vi.mock('../records/api', async (importOriginal) => ({
  ...(await importOriginal<typeof import('../records/api')>()),
  searchRecordCards: vi.fn(),
}));

const record = (id: string, label: string) => ({
  id,
  display: { default: label },
  is_sample: false,
});
const page = (items: unknown[], total = items.length) =>
  ({ items, total_count: total }) as never;

const renderBoard = () => {
  const router = createRouter({
    history: createMemoryHistory(),
    routeTree: createRootRoute({
      component: () => (
        <ExplorerBoard
          contextCodes={['default']}
          field={{
            code: 'state',
            label: 'State',
            options: [
              { code: 'draft', label: 'Draft' },
              { code: 'released', label: 'Released' },
            ],
          }}
          scope={{
            blueprint: 'revision',
            filters: [{ field: 'title', operator: 'contains', value: 'shoe' }],
          }}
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

describe('ExplorerBoard', () => {
  it('lists the search results under each value and hides an empty Not set column', async () => {
    vi.mocked(searchRecordCards).mockImplementation(({ filters }) => {
      const group = filters?.at(-1);
      if (group?.value === 'draft')
        return Promise.resolve(
          page(
            [
              record('11111111-1111-4111-8111-111111111111', 'Revision A'),
              record('22222222-2222-4222-8222-222222222222', 'Revision B'),
            ],
            40,
          ),
        );
      return Promise.resolve(page([]));
    });
    renderBoard();

    const draft = await screen.findByRole('region', {
      name: 'Draft, 40 records',
    });
    expect(
      within(draft).getByRole('link', { name: 'Revision A' }),
    ).toBeTruthy();
    expect(within(draft).getByText(/Showing 2 of 40/)).toBeTruthy();
    expect(
      within(
        await screen.findByRole('region', { name: 'Released, 0 records' }),
      ).getByText('No records.'),
    ).toBeTruthy();
    expect(screen.queryByText('Not set')).toBeNull();
    // Each column narrows the search the table would show by its value.
    expect(searchRecordCards).toHaveBeenCalledWith(
      expect.objectContaining({
        blueprint: 'revision',
        filters: [
          { field: 'title', operator: 'contains', value: 'shoe' },
          { field: 'state', operator: 'eq', value: 'draft' },
        ],
      }),
    );
    expect(searchRecordCards).toHaveBeenCalledWith(
      expect.objectContaining({
        filters: [
          { field: 'title', operator: 'contains', value: 'shoe' },
          { field: 'state', operator: 'is_set', value: false },
        ],
      }),
    );
  });
});
