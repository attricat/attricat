// @vitest-environment jsdom
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import type { ReactNode } from 'react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import '../../../i18n';
import { listRecordBlueprints } from '../api';
import { LinkedCreateActions } from './LinkedCreateActions';

vi.mock('../api', async (importOriginal) => ({
  ...(await importOriginal()),
  listRecordBlueprints: vi.fn(),
}));

const link = vi.hoisted(
  () =>
    (role: string) =>
    ({
      children,
      search,
      to,
    }: {
      children: ReactNode;
      search: Record<string, unknown>;
      to: string;
    }) => (
      <a data-search={JSON.stringify(search)} href={to} role={role}>
        {children}
      </a>
    ),
);
vi.mock('../../../components/RouterLink', () => ({
  RouterButton: link('button'),
  RouterMenuItem: link('menuitem'),
}));

const recordId = '0190a6f2-7c1e-7b3a-9c4d-2e5f6a7b8c9d';

const renderActions = (
  actions: { source_blueprint: string; field: string }[],
  canCreate = true,
) =>
  render(
    <QueryClientProvider
      client={
        new QueryClient({ defaultOptions: { queries: { retry: false } } })
      }
    >
      <LinkedCreateActions
        canCreate={canCreate}
        recordId={recordId}
        views={{ linked_create: { type: 'linked_create', actions } }}
      />
    </QueryClientProvider>,
  );

describe('LinkedCreateActions', () => {
  beforeEach(() => {
    vi.mocked(listRecordBlueprints).mockResolvedValue([
      { code: 'order', name: 'Order' },
      { code: 'invoice', name: 'Invoice' },
    ] as Awaited<ReturnType<typeof listRecordBlueprints>>);
  });

  it('opens the create form with the relationship pointing here', async () => {
    renderActions([{ source_blueprint: 'order', field: 'buyer' }]);
    const button = await screen.findByRole('button', { name: 'New Order' });
    expect(button.getAttribute('href')).toBe('/records/new');
    expect(JSON.parse(button.getAttribute('data-search')!)).toEqual({
      blueprint: 'order',
      locked: true,
      values: { buyer: [recordId] },
    });
  });

  it('gathers several actions in a New menu, leaving out unknown blueprints', async () => {
    renderActions([
      { source_blueprint: 'order', field: 'buyer' },
      { source_blueprint: 'invoice', field: 'buyer' },
      { source_blueprint: 'missing', field: 'buyer' },
    ]);
    await userEvent.click(await screen.findByRole('button', { name: 'New' }));
    expect(
      screen.getAllByRole('menuitem').map((item) => item.textContent),
    ).toEqual(['New Order', 'New Invoice']);
  });

  it('offers nothing to people who may not create records', () => {
    renderActions([{ source_blueprint: 'order', field: 'buyer' }], false);
    expect(screen.queryByRole('button')).toBeNull();
    expect(listRecordBlueprints).not.toHaveBeenCalled();
  });
});
