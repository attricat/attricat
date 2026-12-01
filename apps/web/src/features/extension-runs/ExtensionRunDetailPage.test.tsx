// @vitest-environment jsdom
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { beforeEach, expect, it, vi } from 'vitest';
import '../../i18n';
import { ApiRequestError } from '../../api/request';
import { cancelExtensionRun, getExtensionRun } from './api';
import { ExtensionRunDetailPage } from './ExtensionRunDetailPage';
import { getRecordLabels } from '../records/api';
import type { ExtensionRunDetail } from './schemas';

vi.mock('../../components/RouterLink', () => ({
  RouterButton: ({ children }: { children: React.ReactNode }) => (
    <span>{children}</span>
  ),
  RouterLink: ({ children }: { children: React.ReactNode }) => (
    <a href="#record">{children}</a>
  ),
}));
vi.mock('../records/api', async (importOriginal) => ({
  ...(await importOriginal<object>()),
  getRecordLabels: vi.fn(),
}));
vi.mock('./api', async (importOriginal) => ({
  ...(await importOriginal<object>()),
  cancelExtensionRun: vi.fn(),
  getExtensionRun: vi.fn(),
}));

const runId = '55555555-5555-4555-8555-555555555555';
const renderPage = (id = runId) =>
  render(
    <QueryClientProvider
      client={
        new QueryClient({ defaultOptions: { queries: { retry: false } } })
      }
    >
      <ExtensionRunDetailPage runId={id} />
    </QueryClientProvider>,
  );

beforeEach(() => {
  vi.resetAllMocks();
});

it('lets the initiator stop a run they can no longer read', async () => {
  vi.mocked(getExtensionRun).mockRejectedValue(
    new ApiRequestError(403, 'Forbidden', 'forbidden'),
  );
  vi.mocked(cancelExtensionRun).mockResolvedValue(undefined);
  renderPage();

  await userEvent.click(
    await screen.findByRole('button', { name: 'Cancel run' }),
  );

  await waitFor(() => expect(cancelExtensionRun).toHaveBeenCalledWith(runId));
  expect(await screen.findByText('Cancelling this run.')).toBeTruthy();
});

it('treats a malformed run ID as not found without asking the server', async () => {
  renderPage('foo');
  await screen.findByRole('alert');
  expect(getExtensionRun).not.toHaveBeenCalled();
});

const completedRun = (progress: Record<string, unknown>) =>
  ({
    id: runId,
    extension_id: 'acme.invoices',
    contribution_id: null,
    operation_id: 'issue-invoices',
    status: 'completed',
    progress,
    failure: null,
    failure_message: null,
    can_cancel: false,
    scope: 'selection',
    selection_count: 3,
    blueprint_id: null,
    blueprint_version: null,
    context_id: null,
    created_at: '2026-11-28T10:00:00Z',
    completed_at: '2026-11-28T10:01:00Z',
    cancelled_at: null,
    outputs_expire_at: null,
    outputs_expired: false,
    initiated_by_me: true,
    artifacts: [],
  }) satisfies ExtensionRunDetail;

it('lists the records a completed run failed, each with its reason', async () => {
  const failedId = '66666666-6666-4666-8666-666666666666';
  vi.mocked(getRecordLabels).mockResolvedValue({
    items: [
      {
        id: failedId,
        blueprint_code: 'order',
        display: { default: 'Order 17' },
      },
    ],
  });
  vi.mocked(getExtensionRun).mockResolvedValue(
    completedRun({
      outcome: { succeeded: 1, failed: 3 },
      results: [
        { record_id: 'ok', outcome: 'succeeded', message: 'FV 1/2026' },
        { record_id: failedId, outcome: 'failed', message: 'Buyer has no NIP' },
        { outcome: 'failed', message: 'The account is locked' },
        { outcome: 'unknown' },
      ],
    }),
  );
  renderPage();

  expect(await screen.findByText('Failed records')).toBeTruthy();
  expect(screen.getByText('Buyer has no NIP')).toBeTruthy();
  expect(await screen.findByText('Order 17')).toBeTruthy();
  expect(screen.getByText('The account is locked')).toBeTruthy();
  expect(screen.queryByText('FV 1/2026')).toBeNull();
  // The count covers a record the list leaves out.
  expect(screen.getByText('And 1 more failed record.')).toBeTruthy();
});

it('shows a failed result whose ID is not a record as text', async () => {
  vi.mocked(getRecordLabels).mockClear();
  vi.mocked(getExtensionRun).mockResolvedValue(
    completedRun({
      outcome: { succeeded: 0, failed: 1 },
      results: [
        { record_id: 'row-7', outcome: 'failed', message: 'Missing price' },
      ],
    }),
  );
  renderPage();

  expect(await screen.findByText('row-7')).toBeTruthy();
  expect(screen.queryByRole('link', { name: 'row-7' })).toBeNull();
  expect(getRecordLabels).not.toHaveBeenCalled();
});

it('shows why a failed run failed, whatever kind of failure it was', async () => {
  vi.mocked(getExtensionRun).mockResolvedValue({
    ...completedRun({}),
    status: 'failed',
    failure: 'extension_failed',
    failure_message: 'no published blueprint has the code invoice',
  });
  renderPage();

  expect(
    await screen.findByText('no published blueprint has the code invoice'),
  ).toBeTruthy();
});
