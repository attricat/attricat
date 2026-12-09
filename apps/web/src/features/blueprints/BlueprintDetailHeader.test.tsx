// @vitest-environment jsdom
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { expect, it, vi } from 'vitest';
import '../../i18n';
import { BlueprintDetailHeader } from './BlueprintDetailHeader';
import type { Blueprint } from './schemas';

vi.mock('../auth/useCan', () => ({
  useCanOn: () => true,
}));
vi.mock('@tanstack/react-router', () => ({
  createLink:
    (Component: React.ElementType) =>
    ({ to, ...props }: { to: string } & Record<string, unknown>) => (
      <Component href={to} {...props} />
    ),
}));

const renderHeader = (status: 'draft' | 'published', archived = false) =>
  render(
    <QueryClientProvider client={new QueryClient()}>
      <BlueprintDetailHeader
        archived={archived}
        onArchive={() => {}}
        blueprint={
          {
            id: '123e4567-e89b-12d3-a456-426614174000',
            code: 'product',
            kind: 'record',
            name: 'Product',
            version: 3,
            status,
            updated_at: null,
          } as unknown as Blueprint
        }
        canStartSafeMigration
        hasPublishedRevision
        holdsRecords
        migrationActive={false}
        migrationStatusKnown
        onMigrate={() => {}}
        onPublish={() => {}}
        onPublishRecords={() => {}}
      />
    </QueryClientProvider>,
  );

const openActions = () =>
  userEvent.setup().click(screen.getByRole('button', { name: 'Actions' }));

const migrateButton = () =>
  screen.queryByRole('button', { name: 'Migrate compatible records' });

it('offers to migrate records when the latest revision is published', () => {
  renderHeader('published');
  expect(migrateButton()).toBeTruthy();
});

it('does not offer to migrate records while a newer draft is open', () => {
  renderHeader('draft');
  expect(migrateButton()).toBeNull();
  expect(screen.getByRole('button', { name: 'Publish' })).toBeTruthy();
});

it('keeps editing, publishing records and archiving in the Actions menu', async () => {
  renderHeader('published');
  expect(screen.queryByRole('button', { name: 'Archive' })).toBeNull();
  await openActions();
  expect(
    screen.getAllByRole('menuitem').map((item) => item.textContent),
  ).toEqual(['Edit blueprint', 'Publish records', 'Archive']);
  expect(screen.queryByText('Archived')).toBeNull();
});

it('marks an archived blueprint and offers to restore it', async () => {
  renderHeader('published', true);
  await openActions();
  expect(screen.getByRole('menuitem', { name: 'Restore' })).toBeTruthy();
  expect(screen.getByText('Archived')).toBeTruthy();
});
