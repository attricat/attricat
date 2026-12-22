// @vitest-environment jsdom
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { beforeEach, expect, it, vi } from 'vitest';
import '../../i18n';
import { getRecordChanges, getRecordForm } from './api';
import { RecordChangesPage } from './RecordChangesPage';

vi.mock('@tanstack/react-router', () => ({
  createLink: <T,>(component: T) => component,
  Link: ({ children }: { children: React.ReactNode }) => (
    <span>{children}</span>
  ),
}));
vi.mock('./api', () => ({
  getRecordChanges: vi.fn(),
  getRecordForm: vi.fn(),
}));
vi.mock('./components/RecordSchemaSubheader', () => ({
  RecordSchemaSubheader: () => null,
}));

const change = (code: string) => ({
  audit_event_id: code,
  occurred_at: '2026-09-09T12:00:00Z',
  actor_user_id: null,
  actor_display_name: null,
  actor_email: null,
  actor_avatar_file_id: null,
  executor_type: 'human',
  agent_run_id: null,
  approval_decision: null,
  approved_by_user_id: null,
  approved_by_display_name: null,
  approved_by_avatar_file_id: null,
  attribute_id: code,
  attribute_code: code,
  context_id: null,
  context_code: null,
  change_kind: 'replace' as const,
  before_value: null,
  after_value: code,
  deleted_file_ids: [] as string[],
});

beforeEach(() => {
  vi.resetAllMocks();
  vi.mocked(getRecordForm).mockResolvedValue({
    blueprint: { blueprint: { name: 'Product' } },
  } as Awaited<ReturnType<typeof getRecordForm>>);
});

it('loads successive pages of record changes without discarding prior changes', async () => {
  const recordId = '00000000-0000-4000-8000-000000000001';
  vi.mocked(getRecordChanges)
    .mockResolvedValueOnce({ items: [change('title')], next_cursor: 'page-2' })
    .mockResolvedValueOnce({ items: [change('subtitle')], next_cursor: null });
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  render(
    <QueryClientProvider client={client}>
      <RecordChangesPage recordId={recordId} />
    </QueryClientProvider>,
  );
  expect(await screen.findByText('title', { selector: 'strong' })).toBeTruthy();
  expect(screen.getByText('Back to record')).toBeTruthy();
  await userEvent.click(screen.getByRole('button', { name: 'Load more' }));
  await waitFor(() =>
    expect(getRecordChanges).toHaveBeenCalledWith(recordId, 'page-2'),
  );
  expect(
    await screen.findByText('subtitle', { selector: 'strong' }),
  ).toBeTruthy();
  expect(screen.getByText('title', { selector: 'strong' })).toBeTruthy();
  expect(screen.queryByRole('button', { name: 'Load more' })).toBeNull();
});

it('shows changed values as the record does, and removed attributes as JSON', async () => {
  vi.mocked(getRecordForm).mockResolvedValue({
    blueprint: {
      blueprint: { name: 'Product' },
      attributes: [
        {
          code: 'size',
          name: 'Size',
          value_schema: {
            enum: ['s', 'l'],
            type: 'string',
            'x-attricat-enum-labels': { s: 'Small', l: 'Large' },
          },
          value_type: 'string',
        },
      ],
    },
  } as unknown as Awaited<ReturnType<typeof getRecordForm>>);
  vi.mocked(getRecordChanges).mockResolvedValue({
    items: [
      { ...change('size'), before_value: 's', after_value: 'l' },
      { ...change('legacy'), audit_event_id: 'size', after_value: 'old' },
    ],
    next_cursor: null,
  });
  render(
    <QueryClientProvider client={new QueryClient()}>
      <RecordChangesPage recordId="00000000-0000-4000-8000-000000000001" />
    </QueryClientProvider>,
  );
  const size = await screen.findByText('Size', { selector: 'strong' });
  expect(size.closest('div')?.textContent).toContain('Small→Large');
  expect(screen.getByText('"old"')).toBeTruthy();
});

it('says when a file a change names is no longer stored', async () => {
  vi.mocked(getRecordChanges).mockResolvedValue({
    items: [
      {
        ...change('manual'),
        deleted_file_ids: ['00000000-0000-4000-8000-000000000002'],
      },
    ],
    next_cursor: null,
  });
  render(
    <QueryClientProvider client={new QueryClient()}>
      <RecordChangesPage recordId="00000000-0000-4000-8000-000000000001" />
    </QueryClientProvider>,
  );
  expect(
    await screen.findByText('This file is no longer stored.'),
  ).toBeTruthy();
});
