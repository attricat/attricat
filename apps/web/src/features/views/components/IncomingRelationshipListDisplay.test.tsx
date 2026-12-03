// @vitest-environment jsdom
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import {
  createMemoryHistory,
  createRootRoute,
  createRoute,
  createRouter,
  defaultParseSearch,
  RouterProvider,
} from '@tanstack/react-router';
import { act, render, screen, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import '../../../i18n';
import { listBlueprints } from '../../blueprints/api';
import { getBlueprintByCode } from '../../records/api';
import type { Attribute, BlueprintWithAttributes } from '../../records/api';
import { parseExplorerRouteSearch } from '../../explorer/search';
import { IncomingRelationshipListDisplay } from './IncomingRelationshipListDisplay';

vi.mock('../../blueprints/api', async (importOriginal) => ({
  ...(await importOriginal()),
  listBlueprints: vi.fn(),
}));

vi.mock('../../records/api', async (importOriginal) => ({
  ...(await importOriginal()),
  getBlueprintByCode: vi.fn(),
}));

const access = vi.hoisted(() => ({ write: false }));
vi.mock('../../auth/useCan', () => ({ useCan: () => access.write }));

const recordId = '0190a6f2-7c1e-7b3a-9c4d-2e5f6a7b8c9d';

/** A published source blueprint with a title and a relationship `link`. */
const sourceBlueprint = (
  code: string,
  link: Partial<Attribute> = {},
  extra: Partial<BlueprintWithAttributes> = {},
  movements: BlueprintWithAttributes['blueprint']['movements'] = [],
): BlueprintWithAttributes => ({
  blueprint: {
    id: '123e4567-e89b-12d3-a456-426614174000',
    code,
    name: code,
    status: 'published',
    version: 1,
    views: {},
    movements,
  },
  attributes: [
    { code: 'title', name: 'Title', value_type: 'string' },
    {
      code: link.code ?? 'brand',
      name: 'Link',
      value_type: 'relationship',
      ...link,
    },
  ],
  table_path_attributes: [],
  ...extra,
});

const serveBlueprints = (blueprints: BlueprintWithAttributes[]) =>
  vi.mocked(getBlueprintByCode).mockImplementation(async (code) => {
    const blueprint = blueprints.find(
      (candidate) => candidate.blueprint.code === code,
    );
    if (!blueprint) throw new Error(`no blueprint ${code}`);
    return blueprint;
  });

/** Every source blueprint requested has been read and rendered. */
const settled = async () => {
  await waitFor(() =>
    expect(vi.mocked(getBlueprintByCode).mock.calls.length).toBeGreaterThan(0),
  );
  await act(() =>
    Promise.all(
      vi.mocked(getBlueprintByCode).mock.results.map((result) => result.value),
    ).catch(() => undefined),
  );
};

const renderDisplay = (
  relationships: {
    source_blueprint: string;
    field: string;
    create?: boolean;
  }[],
  options: { create?: boolean } = {},
) => {
  const rootRoute = createRootRoute();
  const recordRoute = createRoute({
    getParentRoute: () => rootRoute,
    path: '/records/$recordId',
    component: () => (
      <IncomingRelationshipListDisplay
        node={{
          type: 'incoming_relationship_list',
          label: 'Linked records',
          page_size: 10,
          relationships,
          ...options,
        }}
        recordId={recordId}
      />
    ),
  });
  const router = createRouter({
    history: createMemoryHistory({ initialEntries: [`/records/${recordId}`] }),
    routeTree: rootRoute.addChildren([recordRoute]),
  });
  render(
    <QueryClientProvider
      client={
        new QueryClient({ defaultOptions: { queries: { retry: false } } })
      }
    >
      <RouterProvider router={router} />
    </QueryClientProvider>,
  );
};

const explorerSearch = (link: HTMLElement) => {
  const url = new URL(link.getAttribute('href') ?? '', 'http://localhost');
  expect(url.pathname).toBe('/explore');
  return parseExplorerRouteSearch(defaultParseSearch(url.search));
};

describe('IncomingRelationshipListDisplay', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    access.write = false;
  });

  it('creates a record already linking here, for people who may write', async () => {
    access.write = true;
    vi.mocked(listBlueprints).mockResolvedValue([
      { code: 'model', name: 'Model' },
    ] as Awaited<ReturnType<typeof listBlueprints>>);
    serveBlueprints([sourceBlueprint('model')]);
    renderDisplay([
      { source_blueprint: 'model', field: 'brand' },
      { source_blueprint: 'unpublished', field: 'brand' },
    ]);

    const create = await screen.findByRole('link', { name: 'New Model' });
    const url = new URL(create.getAttribute('href') ?? '', 'http://localhost');
    expect(url.pathname).toBe('/records/new');
    expect(defaultParseSearch(url.search)).toEqual({
      blueprint: 'model',
      locked: true,
      values: { brand: [recordId] },
    });
    // A source blueprint that is not listed offers no form.
    expect(screen.getAllByRole('link', { name: /^New / })).toHaveLength(1);
  });

  it('offers no New for records created with their owner, such as document lines', async () => {
    access.write = true;
    vi.mocked(listBlueprints).mockResolvedValue([
      { code: 'model', name: 'Model' },
      { code: 'receipt_line', name: 'Receipt line' },
    ] as Awaited<ReturnType<typeof listBlueprints>>);
    serveBlueprints([
      sourceBlueprint('model'),
      sourceBlueprint(
        'receipt_line',
        { code: 'stock_level' },
        {
          owner: {
            blueprint: 'receipt',
            attribute: 'lines',
            back_link: 'document',
          },
        },
      ),
    ]);
    renderDisplay([
      { source_blueprint: 'model', field: 'brand' },
      { source_blueprint: 'receipt_line', field: 'stock_level' },
    ]);

    await screen.findByRole('link', { name: 'New Model' });
    await settled();
    expect(screen.getAllByRole('link', { name: /^New / })).toHaveLength(1);
    // The records are still listed.
    expect(
      screen.getByRole('link', { name: /Linked records · Receipt line/ }),
    ).toBeTruthy();
  });

  it('offers no New when a movement sets the relationship', async () => {
    access.write = true;
    vi.mocked(listBlueprints).mockResolvedValue([
      { code: 'model', name: 'Model' },
      { code: 'issue', name: 'Issue' },
    ] as Awaited<ReturnType<typeof listBlueprints>>);
    serveBlueprints([
      sourceBlueprint('model'),
      sourceBlueprint('issue', { code: 'stock_item', readonly: true }, {}, [
        {
          code: 'stock',
          direction: 'out',
          quantity: 'title',
          target: {
            relationship: 'stock_item',
            blueprint: 'stock_level',
            balance: 'quantity',
            key: 'product',
            values: { product: 'product' },
            create_missing: false,
            editable: false,
          },
        },
      ]),
    ]);
    renderDisplay([
      { source_blueprint: 'model', field: 'brand' },
      { source_blueprint: 'issue', field: 'stock_item' },
    ]);

    await screen.findByRole('link', { name: 'New Model' });
    await settled();
    expect(screen.getAllByRole('link', { name: /^New / })).toHaveLength(1);
  });

  it('leaves out New buttons the view turns off', async () => {
    access.write = true;
    vi.mocked(listBlueprints).mockResolvedValue([
      { code: 'model', name: 'Model' },
      { code: 'dealer', name: 'Dealer' },
    ] as Awaited<ReturnType<typeof listBlueprints>>);
    serveBlueprints([
      sourceBlueprint('model'),
      sourceBlueprint('dealer', { code: 'brands' }),
    ]);
    renderDisplay([
      { source_blueprint: 'model', field: 'brand', create: false },
      { source_blueprint: 'dealer', field: 'brands' },
    ]);
    await screen.findByRole('link', { name: 'New Dealer' });
    await settled();
    expect(screen.getAllByRole('link', { name: /^New / })).toHaveLength(1);
  });

  it('offers no New at all with create: false', async () => {
    access.write = true;
    renderDisplay([{ source_blueprint: 'model', field: 'brand' }], {
      create: false,
    });
    await screen.findByRole('link', { name: /Linked records/ });
    expect(screen.queryByRole('link', { name: /^New / })).toBeNull();
    expect(listBlueprints).not.toHaveBeenCalled();
    expect(getBlueprintByCode).not.toHaveBeenCalled();
  });

  it('links to the Explorer filtered to records linking here, in a new tab', async () => {
    renderDisplay([{ source_blueprint: 'model', field: 'brand' }]);

    const link = await screen.findByRole('link', { name: /Linked records/ });
    expect(link.getAttribute('target')).toBe('_blank');
    expect(
      screen.getByRole('img', { name: 'Opens in a new tab' }),
    ).toBeTruthy();
    expect(explorerSearch(link)).toEqual({
      blueprint: 'model',
      allVersions: true,
      relationshipFacets: [{ field: 'brand', selectedIds: [recordId] }],
    });
    expect(listBlueprints).not.toHaveBeenCalled();
  });

  it('links to each relationship separately, named by its blueprint', async () => {
    vi.mocked(listBlueprints).mockResolvedValue([
      { code: 'model', name: 'Model' },
      { code: 'dealer', name: 'Dealer' },
    ] as Awaited<ReturnType<typeof listBlueprints>>);
    renderDisplay([
      { source_blueprint: 'model', field: 'brand' },
      { source_blueprint: 'dealer', field: 'brands' },
    ]);

    const dealers = await screen.findByRole('link', {
      name: /Linked records · Dealer/,
    });
    expect(explorerSearch(dealers).relationshipFacets).toEqual([
      { field: 'brands', selectedIds: [recordId] },
    ]);
    expect(
      screen.getByRole('link', { name: /Linked records · Model/ }),
    ).toBeTruthy();
  });
});
