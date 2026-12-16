// @vitest-environment jsdom
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';
import '../../i18n';
import {
  getSafeBlueprintMigrationImpact,
  listBlueprintMigrationBatches,
  listBlueprintRevisions,
  publishBlueprintRevision,
  startSafeBlueprintMigrationBatch,
  type BlueprintWithAttributes,
} from './api';
import { blueprintQueryKeys } from './queryKeys';
import type { BlueprintMigrationImpact } from './schemas';
import { BlueprintDetailPage } from './BlueprintDetailPage';

vi.mock('../auth/useCan', () => ({
  useAccess: () => ({ can: () => true, isPending: false }),
  useCan: () => true,
  useCanOn: () => true,
}));

vi.mock('@tanstack/react-router', () => ({
  Link: ({ children }: { children: React.ReactNode }) => (
    <span>{children}</span>
  ),
  createLink: <T,>(component: T) => component,
}));
vi.mock('./api', async (importOriginal) => ({
  ...(await importOriginal<typeof import('./api')>()),
  getBlueprintRevision: vi.fn(() => new Promise(() => {})),
  listBlueprintMigrationBatches: vi.fn(() => Promise.resolve([])),
  listBlueprintRevisions: vi.fn(() => Promise.resolve([])),
  publishBlueprintRevision: vi.fn(),
  getSafeBlueprintMigrationImpact: vi.fn(() => new Promise(() => {})),
  startSafeBlueprintMigrationBatch: vi.fn(),
}));
const { outletMount } = vi.hoisted(() => ({ outletMount: vi.fn() }));
vi.mock('../extensions/ExtensionOutlet', () => ({
  ExtensionOutlet: (props: unknown) => {
    outletMount(props);
    return null;
  },
}));
vi.mock('../exports/api', async (importOriginal) => ({
  ...(await importOriginal<typeof import('../exports/api')>()),
  listPublicationChannels: vi.fn(() => Promise.resolve([])),
}));

it('shows the publish-check panel only inside the publish confirmation', async () => {
  outletMount.mockClear();
  const client = new QueryClient({
    defaultOptions: { queries: { staleTime: Infinity } },
  });
  const id = '123e4567-e89b-12d3-a456-426614174000';
  client.setQueryData(blueprintQueryKeys.revisions(id), [
    {
      id,
      code: 'product',
      kind: 'record',
      name: 'Product',
      version: 1,
      status: 'draft',
      updated_at: null,
    },
  ]);
  render(
    <QueryClientProvider client={client}>
      <BlueprintDetailPage blueprintId={id} />
    </QueryClientProvider>,
  );
  expect(outletMount).not.toHaveBeenCalledWith(
    expect.objectContaining({ outlet: 'blueprint_publish_check' }),
  );
  await userEvent
    .setup()
    .click(screen.getByRole('button', { name: 'Publish' }));
  await waitFor(() =>
    expect(outletMount).toHaveBeenCalledWith({
      outlet: 'blueprint_publish_check',
      context: { context_version: 1, blueprint_id: id, blueprint_version: 1 },
      runtimeScope: { blueprintId: id, blueprintVersion: 1 },
    }),
  );
});

it('gives each blueprint detail instance independent tab IDs', () => {
  const client = new QueryClient();
  const id = '123e4567-e89b-12d3-a456-426614174000';
  client.setQueryData(blueprintQueryKeys.revisions(id), [
    {
      id,
      code: 'product',
      kind: 'record',
      name: 'Product',
      version: 1,
      status: 'draft',
      updated_at: null,
    },
  ]);
  render(
    <QueryClientProvider client={client}>
      <BlueprintDetailPage blueprintId={id} />
      <BlueprintDetailPage blueprintId={id} />
    </QueryClientProvider>,
  );
  const tabs = screen.getAllByRole('tab');
  expect(tabs).toHaveLength(8);
  expect(new Set(tabs.map((tab) => tab.id)).size).toBe(tabs.length);
});

it('shows a refused publish inside its dialog and clears it on reopen', async () => {
  vi.mocked(publishBlueprintRevision).mockRejectedValueOnce(
    new Error('you are not authorized to perform this action'),
  );
  const client = new QueryClient({
    defaultOptions: { queries: { staleTime: Infinity } },
  });
  const id = '123e4567-e89b-12d3-a456-426614174000';
  client.setQueryData(blueprintQueryKeys.revisions(id), [
    {
      id,
      code: 'product',
      kind: 'record',
      name: 'Product',
      version: 1,
      status: 'draft',
      updated_at: null,
    },
  ]);
  render(
    <QueryClientProvider client={client}>
      <BlueprintDetailPage blueprintId={id} />
    </QueryClientProvider>,
  );
  const user = userEvent.setup();
  await user.click(screen.getByRole('button', { name: 'Publish' }));
  const dialog = screen.getByRole('dialog', { name: 'Publish blueprint?' });
  await user.click(within(dialog).getByRole('button', { name: 'Publish' }));
  expect((await within(dialog).findByRole('alert')).textContent).toBe(
    'you are not authorized to perform this action',
  );

  await user.click(within(dialog).getByRole('button', { name: 'Cancel' }));
  await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
  await user.click(screen.getByRole('button', { name: 'Publish' }));
  expect(
    within(
      screen.getByRole('dialog', { name: 'Publish blueprint?' }),
    ).queryByRole('alert'),
  ).toBeNull();
});

const revision = (version: number, status: 'draft' | 'published') => ({
  id: '123e4567-e89b-12d3-a456-426614174000',
  code: 'product',
  kind: 'record',
  name: 'Product',
  version,
  status,
  updated_at: null,
});

const renderWithRevisions = (
  revisions: ReturnType<typeof revision>[],
  metadataVersion: number,
  initialTab?: 'migrations',
) => {
  const client = new QueryClient({
    defaultOptions: { queries: { staleTime: Infinity } },
  });
  const id = revisions[0].id;
  client.setQueryData(blueprintQueryKeys.revisions(id), revisions);
  client.setQueryData(blueprintQueryKeys.revision(id, metadataVersion), {
    blueprint: {
      ...revisions.find((item) => item.version === metadataVersion),
      definition: '',
      views: {},
    },
    attributes: [],
    table_path_attributes: [],
  } as unknown as BlueprintWithAttributes);
  const page = (blueprintId: string) => (
    <QueryClientProvider client={client}>
      <BlueprintDetailPage blueprintId={blueprintId} initialTab={initialTab} />
    </QueryClientProvider>
  );
  const { rerender } = render(page(id));
  return { client, open: (blueprintId: string) => rerender(page(blueprintId)) };
};

it('shows the latest published version metadata by default', () => {
  renderWithRevisions(
    [revision(3, 'draft'), revision(2, 'draft'), revision(1, 'published')],
    1,
  );
  expect(screen.getByRole('tab', { name: 'Version 1 metadata' })).toBeTruthy();
  expect(
    screen.getByRole('heading', { name: 'Version 1 metadata' }),
  ).toBeTruthy();
});

it('shows the latest draft metadata before any version is published', () => {
  renderWithRevisions([revision(2, 'draft'), revision(1, 'draft')], 2);
  expect(screen.getByRole('tab', { name: 'Version 2 metadata' })).toBeTruthy();
  expect(
    screen.getByRole('heading', { name: 'Version 2 metadata' }),
  ).toBeTruthy();
});

it('leaves record migration and publishing off a mixin', async () => {
  vi.mocked(listBlueprintMigrationBatches).mockClear();
  const mixin = (version: number) => ({
    ...revision(version, 'published'),
    code: 'seo',
    kind: 'mixin',
  });
  // Even when linked straight to the Migrations tab.
  renderWithRevisions([mixin(2), mixin(1)], 2, 'migrations');
  expect(screen.queryByRole('tab', { name: 'Migrations' })).toBeNull();
  expect(
    screen.getByRole('heading', { name: 'Version 2 metadata' }),
  ).toBeTruthy();
  await userEvent.click(screen.getByRole('button', { name: 'Actions' }));
  expect(
    screen.queryByRole('menuitem', { name: 'Publish records' }),
  ).toBeNull();
  expect(listBlueprintMigrationBatches).not.toHaveBeenCalled();
});

it('offers record migration on a record blueprint', async () => {
  renderWithRevisions([revision(2, 'published'), revision(1, 'published')], 2);
  expect(screen.getByRole('tab', { name: 'Migrations' })).toBeTruthy();
  await userEvent.click(screen.getByRole('button', { name: 'Actions' }));
  expect(
    screen.getByRole('menuitem', { name: 'Publish records' }),
  ).toBeTruthy();
});

describe('after publishing', () => {
  const offerTitle = 'Migrate existing records?';
  const compatible: BlueprintMigrationImpact = {
    eligible_records: 3,
    removed_attribute_codes: [],
    records_with_removed_values: 0,
    removed_values: 0,
    requires_removal_disposition: false,
    blockers: [],
  };

  /** Publishes the newest of `revisions`, a draft, through its dialog. */
  const publishLatest = async (
    impact: BlueprintMigrationImpact,
    revisions = [revision(2, 'draft'), revision(1, 'published')],
  ) => {
    vi.mocked(startSafeBlueprintMigrationBatch).mockReset();
    vi.mocked(getSafeBlueprintMigrationImpact)
      .mockReset()
      .mockResolvedValue(impact);
    vi.mocked(publishBlueprintRevision).mockResolvedValueOnce({
      blueprint: revisions[0],
      rule_warnings: [],
      reference_warnings: [],
    } as unknown as Awaited<ReturnType<typeof publishBlueprintRevision>>);
    const [latest, ...earlier] = revisions;
    vi.mocked(listBlueprintRevisions).mockResolvedValueOnce([
      { ...latest, status: 'published' },
      ...earlier,
    ] as unknown as Awaited<ReturnType<typeof listBlueprintRevisions>>);
    const view = renderWithRevisions(revisions, latest.version);
    const user = userEvent.setup();
    await user.click(screen.getByRole('button', { name: 'Publish' }));
    await user.click(
      within(
        screen.getByRole('dialog', { name: 'Publish blueprint?' }),
      ).getByRole('button', { name: 'Publish' }),
    );
    return { user, ...view };
  };
  const expectNoOffer = async () => {
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    expect(screen.queryByText(offerTitle)).toBeNull();
  };

  it('asks whether to migrate records and starts the batch', async () => {
    const { user } = await publishLatest(compatible);
    const offer = await screen.findByRole('dialog', { name: offerTitle });
    expect(offer.textContent).toContain('3 records still use older versions');
    expect(offer.textContent).not.toContain('Removed attributes');
    await user.click(
      within(offer).getByRole('button', { name: 'Start migration' }),
    );
    await expectNoOffer();
    expect(startSafeBlueprintMigrationBatch).toHaveBeenCalledExactlyOnceWith(
      revision(2, 'published').id,
      2,
      undefined,
    );
    expect(
      screen
        .getByRole('tab', { name: 'Migrations' })
        .getAttribute('aria-selected'),
    ).toBe('true');
  });

  it('says which values are archived and approves that on confirming', async () => {
    const { user } = await publishLatest({
      ...compatible,
      removed_attribute_codes: ['colour'],
      records_with_removed_values: 2,
      removed_values: 4,
      requires_removal_disposition: true,
    });
    const offer = await screen.findByRole('dialog', { name: offerTitle });
    expect(offer.textContent).toContain('Removed attributes: colour.');
    expect(within(offer).getByRole('alert').textContent).toContain(
      'approves archival',
    );
    await user.click(
      within(offer).getByRole('button', { name: 'Start migration' }),
    );
    expect(startSafeBlueprintMigrationBatch).toHaveBeenCalledExactlyOnceWith(
      revision(2, 'published').id,
      2,
      'archive',
    );
  });

  it('starts nothing when declined and leaves the action available', async () => {
    const { user } = await publishLatest(compatible);
    const offer = await screen.findByRole('dialog', { name: offerTitle });
    await user.click(within(offer).getByRole('button', { name: 'Not now' }));
    await expectNoOffer();
    expect(startSafeBlueprintMigrationBatch).not.toHaveBeenCalled();
    expect(
      screen.getByRole('button', { name: 'Migrate compatible records' }),
    ).toBeTruthy();
  });

  it('shows a refused migration inside the question', async () => {
    const { user } = await publishLatest(compatible);
    vi.mocked(startSafeBlueprintMigrationBatch).mockRejectedValueOnce(
      new Error('the migration could not start'),
    );
    const offer = await screen.findByRole('dialog', { name: offerTitle });
    await user.click(
      within(offer).getByRole('button', { name: 'Start migration' }),
    );
    expect((await within(offer).findByRole('alert')).textContent).toBe(
      'the migration could not start',
    );
  });

  it('lists the reasons instead when the revision is not compatible', async () => {
    await publishLatest({
      ...compatible,
      blockers: [{ kind: 'record_schema_narrowed', attribute_code: null }],
    });
    await screen.findByText(/Automatic migration is unavailable/);
    await expectNoOffer();
  });

  it('does not ask when no records use an older version', async () => {
    await publishLatest({ ...compatible, eligible_records: 0 });
    await screen.findByRole('button', { name: 'Migrate compatible records' });
    await expectNoOffer();
  });

  it('does not ask while a batch already migrates the records', async () => {
    vi.mocked(listBlueprintMigrationBatches).mockResolvedValue([
      { target_version: 2, status: 'queued' },
    ] as unknown as Awaited<ReturnType<typeof listBlueprintMigrationBatches>>);
    try {
      await publishLatest(compatible);
      await screen.findByRole('button', { name: 'Migration in progress' });
      await expectNoOffer();
    } finally {
      vi.mocked(listBlueprintMigrationBatches).mockResolvedValue([]);
    }
  });

  it('does not ask on another blueprint opened afterwards', async () => {
    const { client, open } = await publishLatest({
      ...compatible,
      eligible_records: 0,
    });
    await screen.findByRole('button', { name: 'Migrate compatible records' });
    vi.mocked(getSafeBlueprintMigrationImpact)
      .mockClear()
      .mockResolvedValue(compatible);
    const otherId = '123e4567-e89b-12d3-a456-426614174001';
    client.setQueryData(
      blueprintQueryKeys.revisions(otherId),
      [revision(2, 'published'), revision(1, 'published')].map((item) => ({
        ...item,
        id: otherId,
      })),
    );
    open(otherId);
    await waitFor(() =>
      expect(getSafeBlueprintMigrationImpact).toHaveBeenCalledWith(otherId, 2),
    );
    await screen.findByRole('button', { name: 'Migrate compatible records' });
    await expectNoOffer();
  });

  it('does not ask after the first publish', async () => {
    await publishLatest(compatible, [revision(1, 'draft')]);
    await expectNoOffer();
    expect(getSafeBlueprintMigrationImpact).not.toHaveBeenCalled();
  });

  it('does not ask on opening a page published earlier', async () => {
    vi.mocked(getSafeBlueprintMigrationImpact)
      .mockReset()
      .mockResolvedValue(compatible);
    renderWithRevisions(
      [revision(2, 'published'), revision(1, 'published')],
      2,
    );
    await screen.findByRole('button', { name: 'Migrate compatible records' });
    await expectNoOffer();
  });
});
