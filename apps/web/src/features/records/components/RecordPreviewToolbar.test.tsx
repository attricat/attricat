// @vitest-environment jsdom
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import {
  cleanup,
  fireEvent,
  render,
  screen,
  within,
} from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import type { ReactNode } from 'react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import '../../../i18n';
import type { RecordPublicationReadiness } from '../schemas';
import { RecordPreviewToolbar } from './RecordPreviewToolbar';
import type { RecordPublications } from './useRecordPublications';

vi.mock('@tanstack/react-router', () => ({
  createLink: (component: unknown) => component,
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
      'Show field details',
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
    ).toEqual([
      'Changes',
      'Open blueprint: Product',
      'Copy record ID',
      'Show field details',
    ]);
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
