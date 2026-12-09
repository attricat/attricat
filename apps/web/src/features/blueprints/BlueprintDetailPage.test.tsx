// @vitest-environment jsdom
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { expect, it, vi } from 'vitest';
import '../../i18n';
import {
  listBlueprintMigrationBatches,
  publishBlueprintRevision,
  type BlueprintWithAttributes,
} from './api';
import { blueprintQueryKeys } from './queryKeys';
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
  render(
    <QueryClientProvider client={client}>
      <BlueprintDetailPage blueprintId={id} initialTab={initialTab} />
    </QueryClientProvider>,
  );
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
