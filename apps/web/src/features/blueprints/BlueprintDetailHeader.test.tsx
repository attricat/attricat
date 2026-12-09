// @vitest-environment jsdom
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { render, screen } from '@testing-library/react';
import { expect, it, vi } from 'vitest';
import '../../i18n';
import { BlueprintDetailHeader } from './BlueprintDetailHeader';
import type { Blueprint } from './schemas';

vi.mock('../auth/useCan', () => ({
  useCanOn: () => true,
}));
vi.mock('@tanstack/react-router', () => ({
  Link: ({ children }: { children: React.ReactNode }) => (
    <span>{children}</span>
  ),
}));

const renderHeader = (status: 'draft' | 'published', archived = false) =>
  render(
    <QueryClientProvider client={new QueryClient()}>
      <BlueprintDetailHeader
        archived={archived}
        archiveStatusKnown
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

it('offers to archive a blueprint that is in use', () => {
  renderHeader('published');
  expect(screen.getByRole('button', { name: 'Archive' })).toBeTruthy();
  expect(screen.queryByText('Archived')).toBeNull();
});

it('marks an archived blueprint and offers to restore it', () => {
  renderHeader('published', true);
  expect(screen.getByRole('button', { name: 'Restore' })).toBeTruthy();
  expect(screen.getByText('Archived')).toBeTruthy();
});
