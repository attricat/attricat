// @vitest-environment jsdom
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
  within,
} from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import type { ReactNode } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import '../../../i18n';
import { getBlueprintByCode, listRecordBlueprints } from '../api';
import type { BlueprintWithAttributes } from '../api';
import type { RecordPublicationReadiness } from '../schemas';
import type { ViewDefinition } from '../../views/schemas';
import { RecordPreviewToolbar } from './RecordPreviewToolbar';
import type { RecordPublications } from './useRecordPublications';

vi.mock('@tanstack/react-router', () => ({
  createLink: (component: unknown) => component,
}));

// Router menu items as plain links that show where they lead.
vi.mock('../../../components/RouterLink', async (importOriginal) => ({
  ...(await importOriginal()),
  RouterMenuItem: ({
    children,
    onClick,
    search,
    to,
  }: {
    children: ReactNode;
    onClick?: () => void;
    search?: Record<string, unknown>;
    to: string;
  }) => (
    <a
      data-search={search ? JSON.stringify(search) : undefined}
      href={to}
      onClick={onClick}
      role="menuitem"
    >
      {children}
    </a>
  ),
}));

vi.mock('../api', async (importOriginal) => ({
  ...(await importOriginal()),
  listRecordBlueprints: vi.fn(),
  getBlueprintByCode: vi.fn(),
}));

const storefront = '123e4567-e89b-12d3-a456-426614174000';
const blueprintId = '123e4567-e89b-12d3-a456-426614174002';
const notReady: RecordPublicationReadiness = {
  context_id: storefront,
  context_code: 'storefront',
  ready: false,
  violations: [
    {
      source: 'record_check',
      code: 'has-sku',
      message: 'SKU is required.',
      contexts: [],
      attributes: ['sku'],
    },
  ],
};

const publications = (
  overrides: Partial<RecordPublications>,
): RecordPublications => ({
  error: null,
  isPending: false,
  notReadyChannels: [],
  publication: undefined,
  publish: vi.fn(),
  publishAll: vi.fn(),
  readiness: undefined,
  unpublish: vi.fn(),
  ...overrides,
});

const renderToolbar = (
  readiness: RecordPublicationReadiness,
  onPublish = vi.fn(),
) => {
  const wrap = (node: ReactNode) => (
    <QueryClientProvider client={new QueryClient()}>{node}</QueryClientProvider>
  );
  render(
    wrap(
      <RecordPreviewToolbar
        canAskAgent
        canCreate
        canDelete={false}
        canPublish
        canWrite
        recordId="123e4567-e89b-12d3-a456-426614174001"
        onDelete={vi.fn()}
        onDuplicate={vi.fn()}
        onOpenAgent={vi.fn()}
        publications={publications({
          notReadyChannels: readiness.ready ? [] : [readiness],
          publication: {
            context_id: storefront,
            context_code: 'storefront',
            status: 'not_published',
            published_at: null,
            published_by_user_id: null,
          },
          publish: onPublish,
          readiness,
        })}
        loaded={false}
      />,
    ),
  );
  return { onPublish };
};

const openPublicationMenu = () => {
  fireEvent.click(screen.getByRole('button', { name: 'Actions' }));
  return screen.getByRole('menu');
};

afterEach(cleanup);

describe('RecordPreviewToolbar readiness', () => {
  it('disables publishing and lists the failing checks', () => {
    const { onPublish } = renderToolbar(notReady);
    const menu = openPublicationMenu();
    const publish = within(menu).getByRole('menuitem', {
      name: /^Publish SKU/,
    });
    expect(publish.getAttribute('aria-disabled')).toBe('true');
    expect(within(publish).getByText('SKU is required.')).toBeTruthy();
    fireEvent.click(publish);
    expect(onPublish).not.toHaveBeenCalled();
  });

  it('makes the not-ready reasons reachable from the keyboard', async () => {
    renderToolbar(notReady);
    const chip = screen.getByText('Not ready').closest('[tabindex]');
    const user = userEvent.setup();
    while (document.activeElement !== chip && document.activeElement) {
      await user.tab();
      if (document.activeElement === document.body) break;
    }
    expect(document.activeElement).toBe(chip);
    // Keyboard focus opens the tooltip, which then describes the chip.
    const tooltip = await screen.findByRole('tooltip');
    expect(tooltip.textContent).toBe('SKU is required.');
    expect(chip?.getAttribute('aria-describedby')).toBe(tooltip.id);
  });

  it('shows the publication status as an icon', () => {
    renderToolbar({ ...notReady, ready: true, violations: [] });
    expect(screen.getByRole('button', { name: 'Not published' })).toBeTruthy();
    expect(screen.queryByText('Not published')).toBeNull();
  });

  it('offers to unpublish a record whose approval an edit withdrew', async () => {
    const unpublish = vi.fn();
    render(
      <QueryClientProvider client={new QueryClient()}>
        <RecordPreviewToolbar
          canAskAgent
          canCreate
          canDelete={false}
          canPublish
          canWrite
          loaded={false}
          onDelete={vi.fn()}
          onOpenAgent={vi.fn()}
          publications={publications({
            publication: {
              context_id: storefront,
              context_code: 'storefront',
              status: 'not_published',
              published_at: null,
              published_by_user_id: null,
              withdrawn_reason: 'record_changed',
            },
            unpublish,
          })}
          recordId="123e4567-e89b-12d3-a456-426614174001"
        />
      </QueryClientProvider>,
    );
    expect(
      screen.getByRole('button', { name: 'Changed since approval' }),
    ).toBeTruthy();
    const menu = openPublicationMenu();
    expect(
      within(menu).getByRole('menuitem', { name: 'Publish' }),
    ).toBeTruthy();
    fireEvent.click(within(menu).getByRole('menuitem', { name: 'Unpublish' }));
    expect(unpublish).toHaveBeenCalledOnce();
  });

  it('allows publishing a ready record', () => {
    const { onPublish } = renderToolbar({
      ...notReady,
      ready: true,
      violations: [],
    });
    expect(screen.queryByText('Not ready')).toBeNull();
    const menu = openPublicationMenu();
    fireEvent.click(within(menu).getByRole('menuitem', { name: 'Publish' }));
    expect(onPublish).toHaveBeenCalledOnce();
  });
});

describe('record actions menu', () => {
  const renderActions = (
    props: Partial<Parameters<typeof RecordPreviewToolbar>[0]>,
  ) =>
    render(
      <QueryClientProvider client={new QueryClient()}>
        <RecordPreviewToolbar
          canAskAgent
          canCreate
          canDelete={false}
          canPublish={false}
          canWrite
          recordId="123e4567-e89b-12d3-a456-426614174001"
          onDelete={vi.fn()}
          onDuplicate={vi.fn()}
          onOpenAgent={vi.fn()}
          publications={publications({})}
          loaded={false}
          {...props}
        />
      </QueryClientProvider>,
    );
  const openActions = async () => {
    await userEvent.click(screen.getByRole('button', { name: 'Actions' }));
    return within(screen.getByRole('menu'));
  };

  it('lists record actions with icons and closes after one is chosen', async () => {
    const onDuplicate = vi.fn();
    const onDelete = vi.fn();
    renderActions({ canDelete: true, onDelete, onDuplicate });
    let menu = await openActions();
    expect(
      menu.getAllByRole('menuitem').map((item) => item.textContent),
    ).toEqual([
      'Changes',
      'Copy record ID',
      'Duplicate record',
      'Delete record',
    ]);
    for (const item of menu.getAllByRole('menuitem'))
      expect(item.querySelector('svg')).toBeTruthy();

    await userEvent.click(
      menu.getByRole('menuitem', { name: 'Duplicate record' }),
    );
    expect(onDuplicate).toHaveBeenCalledOnce();
    menu = await openActions();
    await userEvent.click(
      menu.getByRole('menuitem', { name: 'Delete record' }),
    );
    expect(onDelete).toHaveBeenCalledOnce();
  });

  it('copies the record ID', async () => {
    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.defineProperty(navigator, 'clipboard', {
      configurable: true,
      value: { writeText },
    });
    renderActions({});
    const menu = await openActions();
    await userEvent.click(
      menu.getByRole('menuitem', { name: 'Copy record ID' }),
    );
    expect(writeText).toHaveBeenCalledWith(
      '123e4567-e89b-12d3-a456-426614174001',
    );
    expect(screen.queryByRole('menu')).toBeNull();
  });

  it("offers to create another record of the record's blueprint", async () => {
    renderActions({
      blueprint: { id: blueprintId, code: 'product', name: 'Product' },
    });
    const menu = await openActions();
    expect(
      menu.getByRole('menuitem', { name: 'Create another Product' }),
    ).toBeTruthy();
  });

  it("opens the record's blueprint from the menu", async () => {
    renderActions({
      blueprint: { id: blueprintId, code: 'product', name: 'Product' },
    });
    const menu = await openActions();
    expect(
      menu.getByRole('menuitem', { name: 'Open blueprint: Product' }),
    ).toBeTruthy();
  });

  it('offers the schema upgrade only for outdated records', async () => {
    renderActions({ schemaOutdated: true });
    const menu = await openActions();
    expect(
      menu.getByRole('menuitem', { name: 'Upgrade blueprint' }),
    ).toBeTruthy();
  });

  it('disables asking an agent when none can run', async () => {
    const onOpenAgent = vi.fn();
    renderActions({
      agentsUnavailableReason: 'No provider',
      loaded: true,
      onOpenAgent,
    });
    const menu = await openActions();
    const ask = menu.getByRole('menuitem', { name: /Ask about this record/ });
    expect(ask.getAttribute('aria-disabled')).toBe('true');
    expect(ask.textContent).toContain('No provider');
  });

  it('hides actions the caller may not take', async () => {
    renderActions({
      blueprint: { id: blueprintId, code: 'product', name: 'Product' },
      canAskAgent: false,
      canCreate: false,
      canWrite: false,
      schemaOutdated: true,
      loaded: true,
    });
    const menu = await openActions();
    expect(
      menu.getAllByRole('menuitem').map((item) => item.textContent),
    ).toEqual(['Changes', 'Open blueprint: Product', 'Copy record ID']);
  });

  it('asks an agent from the menu once the record has loaded', async () => {
    const onOpenAgent = vi.fn();
    renderActions({ loaded: true, onOpenAgent });
    expect(
      screen.queryByRole('button', { name: 'Ask about this record' }),
    ).toBeNull();
    const menu = await openActions();
    expect(menu.getAllByRole('menuitem')[1]?.textContent).toBe(
      'Ask about this record',
    );
    await userEvent.click(
      menu.getByRole('menuitem', { name: 'Ask about this record' }),
    );
    expect(onOpenAgent).toHaveBeenCalledOnce();
    expect(screen.queryByRole('menu')).toBeNull();
  });
});

describe('linked create actions', () => {
  const recordId = '123e4567-e89b-12d3-a456-426614174001';

  /** A source blueprint whose relationship `buyer` links to the record. */
  const source = (
    code: string,
    extra: Partial<BlueprintWithAttributes> = {},
    readonly = false,
  ): BlueprintWithAttributes => ({
    blueprint: {
      id: blueprintId,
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

  beforeEach(() => {
    vi.clearAllMocks();
    vi.mocked(listRecordBlueprints).mockResolvedValue([
      { code: 'order', name: 'Order' },
      { code: 'invoice', name: 'Invoice' },
      { code: 'order_line', name: 'Order line' },
      { code: 'payment', name: 'Payment' },
    ] as Awaited<ReturnType<typeof listRecordBlueprints>>);
    const sources = [
      // The record's own blueprint, for Create another.
      source('contact'),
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

  const renderWith = (
    actions: { source_blueprint: string; field: string }[],
    {
      canCreate = true,
      detail,
    }: { canCreate?: boolean; detail?: ViewDefinition } = {},
  ) =>
    render(
      <QueryClientProvider
        client={
          new QueryClient({ defaultOptions: { queries: { retry: false } } })
        }
      >
        <RecordPreviewToolbar
          blueprint={{
            id: blueprintId,
            code: 'contact',
            name: 'Contact',
            views: {
              linked_create: { type: 'linked_create', actions },
              ...(detail ? { detail } : {}),
            },
          }}
          canAskAgent={false}
          canCreate={canCreate}
          canDelete={false}
          canPublish={false}
          canWrite={false}
          recordId={recordId}
          onDelete={vi.fn()}
          onOpenAgent={vi.fn()}
          publications={publications({})}
          loaded
        />
      </QueryClientProvider>,
    );
  const openActions = async () => {
    await userEvent.click(screen.getByRole('button', { name: 'Actions' }));
    return within(screen.getByRole('menu'));
  };

  it('offers them in the Actions menu, not as header buttons', async () => {
    renderWith([
      { source_blueprint: 'order', field: 'buyer' },
      { source_blueprint: 'invoice', field: 'buyer' },
      { source_blueprint: 'missing', field: 'buyer' },
    ]);
    const menu = await openActions();
    const order = await menu.findByRole('menuitem', { name: 'New Order' });
    expect(order.getAttribute('href')).toBe('/records/new');
    expect(menu.getByRole('menuitem', { name: 'New Invoice' })).toBeTruthy();
    // The open menu hides the header from the accessibility tree.
    expect(
      screen
        .getAllByRole('button', { hidden: true })
        .map((button) => button.textContent),
    ).not.toContain('New Order');
  });

  it('opens the create form with the relationship pointing here', async () => {
    renderWith([{ source_blueprint: 'order', field: 'buyer' }]);
    const menu = await openActions();
    const order = await menu.findByRole('menuitem', { name: 'New Order' });
    expect(JSON.parse(order.getAttribute('data-search')!)).toEqual({
      blueprint: 'order',
      locked: true,
      values: { buyer: [recordId] },
    });
  });

  it('leaves out owned sources and relationships the form does not take', async () => {
    renderWith([
      { source_blueprint: 'order', field: 'buyer' },
      { source_blueprint: 'order_line', field: 'buyer' },
      { source_blueprint: 'payment', field: 'buyer' },
    ]);
    const menu = await openActions();
    await menu.findByRole('menuitem', { name: 'New Order' });
    await act(() =>
      Promise.all(
        vi
          .mocked(getBlueprintByCode)
          .mock.results.map((result) => result.value),
      ),
    );
    expect(menu.queryByRole('menuitem', { name: 'New Order line' })).toBeNull();
    expect(menu.queryByRole('menuitem', { name: 'New Payment' })).toBeNull();
  });

  it('leaves out an action a list on the page already offers', async () => {
    const list = (create?: boolean): ViewDefinition => ({
      type: 'stack',
      children: [
        {
          type: 'incoming_relationship_list',
          label: 'Orders',
          relationships: [
            { source_blueprint: 'order', field: 'buyer', create },
          ],
          page_size: 5,
        },
      ],
    });
    renderWith(
      [
        { source_blueprint: 'order', field: 'buyer' },
        { source_blueprint: 'invoice', field: 'buyer' },
      ],
      { detail: list() },
    );
    let menu = await openActions();
    await menu.findByRole('menuitem', { name: 'New Invoice' });
    expect(menu.queryByRole('menuitem', { name: 'New Order' })).toBeNull();
    cleanup();

    // A list without a New button leaves the action in the menu.
    renderWith([{ source_blueprint: 'order', field: 'buyer' }], {
      detail: list(false),
    });
    menu = await openActions();
    expect(
      await menu.findByRole('menuitem', { name: 'New Order' }),
    ).toBeTruthy();
  });

  it('offers nothing to people who may not create records', async () => {
    renderWith([{ source_blueprint: 'order', field: 'buyer' }], {
      canCreate: false,
    });
    const menu = await openActions();
    expect(menu.queryByRole('menuitem', { name: 'New Order' })).toBeNull();
    expect(listRecordBlueprints).not.toHaveBeenCalled();
  });
});
