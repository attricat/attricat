// @vitest-environment jsdom
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { act, render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import type { ReactNode } from 'react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import '../../../i18n';
import { getBlueprintByCode, listRecordBlueprints } from '../api';
import type { BlueprintWithAttributes } from '../api';
import { LinkedCreateActions } from './LinkedCreateActions';

vi.mock('../api', async (importOriginal) => ({
  ...(await importOriginal()),
  listRecordBlueprints: vi.fn(),
  getBlueprintByCode: vi.fn(),
}));

/** A source blueprint whose relationship `buyer` links to the record. */
const source = (
  code: string,
  extra: Partial<BlueprintWithAttributes> = {},
  readonly = false,
): BlueprintWithAttributes => ({
  blueprint: {
    id: '123e4567-e89b-12d3-a456-426614174000',
    code,
    name: code,
    status: 'published',
    version: 1,
    views: {},
  },
  attributes: [
    { code: 'title', name: 'Title', value_type: 'string' },
    { code: 'buyer', name: 'Buyer', value_type: 'relationship', readonly },
  ],
  table_path_attributes: [],
  ...extra,
});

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
    vi.clearAllMocks();
    vi.mocked(listRecordBlueprints).mockResolvedValue([
      { code: 'order', name: 'Order' },
      { code: 'invoice', name: 'Invoice' },
      { code: 'order_line', name: 'Order line' },
      { code: 'payment', name: 'Payment' },
    ] as Awaited<ReturnType<typeof listRecordBlueprints>>);
    const sources = [
      source('order'),
      source('invoice'),
      source('order_line', {
        owner: { blueprint: 'order', attribute: 'lines', back_link: 'order' },
      }),
      source('payment', {}, true),
    ];
    vi.mocked(getBlueprintByCode).mockImplementation(async (code) => {
      const found = sources.find((item) => item.blueprint.code === code);
      if (!found) throw new Error(`no blueprint ${code}`);
      return found;
    });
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

  it('leaves out owned sources and relationships the form does not take', async () => {
    renderActions([
      { source_blueprint: 'order', field: 'buyer' },
      { source_blueprint: 'order_line', field: 'buyer' },
      { source_blueprint: 'payment', field: 'buyer' },
    ]);
    // One action left is a button, not a menu.
    await screen.findByRole('button', { name: 'New Order' });
    await act(() =>
      Promise.all(
        vi
          .mocked(getBlueprintByCode)
          .mock.results.map((result) => result.value),
      ),
    );
    expect(screen.getAllByRole('button')).toHaveLength(1);
    expect(getBlueprintByCode).toHaveBeenCalledTimes(3);
  });

  it('offers nothing to people who may not create records', () => {
    renderActions([{ source_blueprint: 'order', field: 'buyer' }], false);
    expect(screen.queryByRole('button')).toBeNull();
    expect(listRecordBlueprints).not.toHaveBeenCalled();
  });
});
