// @vitest-environment jsdom
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { cleanup, render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, describe, expect, it, vi } from 'vitest';
import '../../../i18n';
import { authQueryKeys } from '../../auth/queryKeys';
import {
  unlockRecordStatus,
  type Attribute,
  type StatusTransitionAccess,
} from '../api';
import { savedStatusLocks } from '../status';
import { StatusLockNotice } from './StatusLockNotice';

vi.mock('../api', async (importOriginal) => ({
  ...(await importOriginal<typeof import('../api')>()),
  unlockRecordStatus: vi.fn(),
}));

const recordId = '123e4567-e89b-12d3-a456-426614174010';
const updatedAt = '2026-10-21T09:00:00Z';

const saleStatus = (lock: 'all' | string[]): Attribute => ({
  code: 'sale_status',
  name: 'Sale status',
  value_type: 'string',
  value_schema: {
    type: 'string',
    enum: ['reserved', 'sold', 'archived'],
    'x-attricat-status': {
      version: 1,
      options: [
        { code: 'reserved', label: 'Reserved' },
        { code: 'sold', label: 'Sold', lock },
        { code: 'archived', label: 'Archived', lock: 'all' },
      ],
      transitions: [
        { from: 'reserved', to: 'sold', code: 'sell' },
        { from: 'sold', to: 'reserved', code: 'correct-sale' },
        { from: 'sold', to: 'archived', code: 'archive' },
      ],
    },
  },
});
const title: Attribute = { code: 'title', name: 'Title', value_type: 'string' };
const price: Attribute = { code: 'price', name: 'Price', value_type: 'number' };

const edge = (to: string, allowed: boolean): StatusTransitionAccess => ({
  attribute_code: 'sale_status',
  from: 'sold',
  to,
  code: null,
  allowed,
  denial_code: null,
  denial_reason: null,
});

const renderNotice = (
  status: Attribute,
  value: string,
  transitions: StatusTransitionAccess[],
  capabilities: { records_unlock?: boolean } = {},
) => {
  const attributes = [status, title, price];
  const client = new QueryClient({
    defaultOptions: { queries: { staleTime: Infinity } },
  });
  client.setQueryData(authQueryKeys.session(), {
    user_id: 'user-1',
    workspace_id: 'workspace-1',
    capabilities,
  });
  return render(
    <QueryClientProvider client={client}>
      <StatusLockNotice
        contextId={null}
        locks={savedStatusLocks(
          attributes,
          [
            {
              kind: 'scalar',
              attribute_code: 'sale_status',
              context_id: 'default',
              value,
            },
          ],
          'default',
          [],
        )}
        recordId={recordId}
        transitions={transitions}
        updatedAt={updatedAt}
      />
    </QueryClientProvider>,
  );
};

afterEach(() => {
  cleanup();
  vi.mocked(unlockRecordStatus).mockReset();
});

describe('StatusLockNotice', () => {
  it('lets owners unlock to any status, outside the declared transitions', async () => {
    vi.mocked(unlockRecordStatus).mockResolvedValue(
      {} as Awaited<ReturnType<typeof unlockRecordStatus>>,
    );
    renderNotice(saleStatus('all'), 'archived', [], { records_unlock: true });
    // One line: the fields explain the lock themselves.
    expect(screen.getByRole('alert').textContent).toBe(
      'Record locked (Archived)Unlock…',
    );
    await userEvent.click(screen.getByRole('button', { name: 'Unlock…' }));
    await userEvent.click(screen.getByRole('button', { name: 'Unlock' }));
    await waitFor(() =>
      expect(unlockRecordStatus).toHaveBeenCalledWith(recordId, {
        attributeCode: 'sale_status',
        contextId: null,
        to: 'reserved',
        expectedUpdatedAt: updatedAt,
      }),
    );
  });

  it('names a partial lock and suggests a permitted transition', async () => {
    renderNotice(saleStatus(['price']), 'sold', [edge('reserved', true)], {
      records_unlock: true,
    });
    expect(screen.getByRole('alert').textContent).toBe(
      'Some fields locked (Sold)Unlock…',
    );
  });

  it('shows nothing to people who cannot unlock', () => {
    const { container } = renderNotice(saleStatus('all'), 'archived', []);
    expect(container.textContent).toBe('');
  });

  it('shows nothing when no status locks the record', () => {
    const { container } = renderNotice(saleStatus('all'), 'reserved', [], {
      records_unlock: true,
    });
    expect(container.textContent).toBe('');
  });
});
