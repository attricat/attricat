import { beforeEach, describe, expect, it, vi } from 'vitest';
import '../../i18n';
import { toast } from '../../components/toast';
import { extensionRunStatuses } from './constants';
import { notifyRunFinished } from './runNotifications';
import type { ExtensionRun } from './schemas';

vi.mock('../../components/toast', () => ({
  toast: { error: vi.fn(), info: vi.fn(), success: vi.fn(), warning: vi.fn() },
}));

const failed = (failure_message: string | null) =>
  ({
    id: '00000000-0000-4000-8000-000000000001',
    status: extensionRunStatuses.failed,
    failure: 'extension_failed',
    failure_message,
  }) as ExtensionRun;

describe('notifyRunFinished', () => {
  beforeEach(() => vi.clearAllMocks());

  it("adds the extension's explanation to a failed run's toast", () => {
    notifyRunFinished(failed('NIP is invalid'), vi.fn());
    expect(vi.mocked(toast.error).mock.calls[0]?.[0]).toBe(
      'Extension run failed: NIP is invalid',
    );
  });

  it('keeps the plain notice when the extension gave none', () => {
    notifyRunFinished(failed(null), vi.fn());
    expect(vi.mocked(toast.error).mock.calls[0]?.[0]).toBe(
      'Extension run failed.',
    );
  });

  const completed = (progress: Record<string, unknown>) =>
    ({
      id: '00000000-0000-4000-8000-000000000002',
      status: extensionRunStatuses.completed,
      failure: null,
      progress,
    }) as unknown as ExtensionRun;

  it('warns with the first reason when a completed run failed records', () => {
    notifyRunFinished(
      completed({
        outcome: { succeeded: 1, failed: 2 },
        results: [
          { record_id: 'a', outcome: 'succeeded', message: 'FV 1/2026' },
          { record_id: 'b', outcome: 'failed', message: 'NIP is invalid' },
          { record_id: 'c', outcome: 'failed', message: 'Buyer is missing' },
        ],
      }),
      vi.fn(),
    );
    expect(toast.success).not.toHaveBeenCalled();
    expect(vi.mocked(toast.warning).mock.calls[0]?.[0]).toBe(
      'Extension run completed, but 2 records failed: NIP is invalid',
    );
  });

  it('warns with the count when the extension reported only counts', () => {
    notifyRunFinished(completed({ outcome: { failed: 1 } }), vi.fn());
    expect(vi.mocked(toast.warning).mock.calls[0]?.[0]).toBe(
      'Extension run completed, but 1 record failed.',
    );
  });

  it('reports success when nothing failed', () => {
    notifyRunFinished(completed({ outcome: { succeeded: 3 } }), vi.fn());
    expect(toast.success).toHaveBeenCalled();
    expect(toast.warning).not.toHaveBeenCalled();
  });
});
