// @vitest-environment jsdom
import { screen, within } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import '../../i18n';
import { renderInRouter } from '../../test/renderInRouter';
import { useAccess } from '../auth/useCan';
import { searchRecordCards, type Attribute } from '../records/api';
import { ExplorerBoard } from './ExplorerBoard';

vi.mock('../records/api', async (importOriginal) => ({
  ...(await importOriginal<typeof import('../records/api')>()),
  searchRecordCards: vi.fn(),
}));

const access = (granted: boolean) => ({
  can: () => granted,
  isPending: false,
});
vi.mock('../auth/useCan', () => ({ useAccess: vi.fn(() => access(false)) }));

const record = (id: string, label: string) => ({
  id,
  display: { default: label },
  is_sample: false,
});
const page = (items: unknown[], total = items.length) =>
  ({ items, total_count: total }) as never;

const renderBoard = () =>
  renderInRouter(() => (
    <ExplorerBoard
      contextCodes={['default']}
      contextId="33333333-3333-4333-8333-333333333333"
      field={{
        attribute: { code: 'state', value_type: 'string' } as Attribute,
        canMove: () => true,
        code: 'state',
        label: 'State',
        options: [
          { code: 'draft', label: 'Draft', color: 'info' },
          { code: 'released', label: 'Released' },
        ],
      }}
      scope={{
        blueprint: 'revision',
        filters: [{ field: 'title', operator: 'contains', value: 'shoe' }],
      }}
    />
  ));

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
    const heading = within(draft).getByRole('heading', { name: 'Draft' });
    expect(heading.querySelector('.MuiChip-colorInfo')).toBeTruthy();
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

  it('offers a drag handle on each card only when the record may be changed', async () => {
    vi.mocked(searchRecordCards).mockImplementation(({ filters }) =>
      Promise.resolve(
        page(
          filters?.at(-1)?.value === 'draft'
            ? [record('11111111-1111-4111-8111-111111111111', 'Revision A')]
            : [],
        ),
      ),
    );
    const handle = { name: 'Move Revision A to another column' };
    const reader = renderBoard();
    await screen.findByRole('link', { name: 'Revision A' });
    expect(screen.queryByRole('button', handle)).toBeNull();
    reader.unmount();

    vi.mocked(useAccess).mockReturnValue(access(true));
    renderBoard();
    expect(await screen.findByRole('button', handle)).toBeTruthy();
  });
});
