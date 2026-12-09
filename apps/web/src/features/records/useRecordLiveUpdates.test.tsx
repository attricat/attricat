// @vitest-environment jsdom
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { act, renderHook } from '@testing-library/react';
import type { ReactNode } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { RECORD_CHANGE_BATCH_DELAY_MS, recordStreamEvents } from './constants';
import { invalidateRecord } from './invalidateRecord';
import { useRecordLiveUpdates } from './useRecordLiveUpdates';

vi.mock('./invalidateRecord', () => ({ invalidateRecord: vi.fn() }));

const recordId = '123e4567-e89b-12d3-a456-426614174000';

class FakeEventSource extends EventTarget {
  static opened: FakeEventSource[] = [];
  closed = false;
  constructor(readonly url: string) {
    super();
    FakeEventSource.opened.push(this);
  }
  close() {
    this.closed = true;
  }
  send(type: string, data: unknown) {
    this.dispatchEvent(new MessageEvent(type, { data: JSON.stringify(data) }));
  }
}

const latest = () => FakeEventSource.opened.at(-1)!;
const changed = (updatedAt: string) =>
  latest().send(recordStreamEvents.changed, {
    record_id: recordId,
    updated_at: updatedAt,
  });
const settle = () =>
  act(() => vi.advanceTimersByTime(RECORD_CHANGE_BATCH_DELAY_MS));

const setVisibility = (state: DocumentVisibilityState) => {
  Object.defineProperty(document, 'visibilityState', {
    configurable: true,
    value: state,
  });
  act(() => {
    document.dispatchEvent(new Event('visibilitychange'));
  });
};

const render = (updatedAt: string | undefined) => {
  const client = new QueryClient();
  return renderHook(
    ({ version }: { version: string | undefined }) =>
      useRecordLiveUpdates(recordId, version),
    {
      initialProps: { version: updatedAt },
      wrapper: ({ children }: { children: ReactNode }) => (
        <QueryClientProvider client={client}>{children}</QueryClientProvider>
      ),
    },
  );
};

describe('useRecordLiveUpdates', () => {
  beforeEach(() => {
    vi.useFakeTimers();
    FakeEventSource.opened = [];
    vi.stubGlobal('EventSource', FakeEventSource);
    vi.mocked(invalidateRecord).mockReset();
    setVisibility('visible');
  });
  afterEach(() => {
    vi.useRealTimers();
    vi.unstubAllGlobals();
  });

  it('refetches the record once for changes reported close together', () => {
    render('v1');
    expect(latest().url).toBe(`/api/records/${recordId}/events`);

    // The first event reports the version already shown.
    changed('v1');
    settle();
    expect(invalidateRecord).not.toHaveBeenCalled();

    changed('v2');
    changed('v3');
    settle();
    expect(invalidateRecord).toHaveBeenCalledTimes(1);
    expect(vi.mocked(invalidateRecord).mock.calls[0]![1]).toBe(recordId);
  });

  it('keeps one stream as the version on screen moves on', () => {
    const { rerender } = render('v1');
    rerender({ version: 'v2' });
    expect(FakeEventSource.opened).toHaveLength(1);
    changed('v2');
    settle();
    expect(invalidateRecord).not.toHaveBeenCalled();
  });

  it('waits for the record to load and ignores malformed events', () => {
    const { rerender } = render(undefined);
    expect(FakeEventSource.opened).toHaveLength(0);
    rerender({ version: 'v1' });
    latest().dispatchEvent(
      new MessageEvent(recordStreamEvents.changed, { data: 'not json' }),
    );
    latest().send(recordStreamEvents.changed, { updated_at: 'v2' });
    settle();
    expect(invalidateRecord).not.toHaveBeenCalled();
  });

  it('refetches and stops listening once the record is deleted', () => {
    render('v1');
    latest().send(recordStreamEvents.deleted, { record_id: recordId });
    settle();
    expect(latest().closed).toBe(true);
    expect(invalidateRecord).toHaveBeenCalledTimes(1);
  });

  it('closes the stream while the page is hidden and reopens it when shown', () => {
    const { unmount } = render('v1');
    const first = latest();
    setVisibility('hidden');
    expect(first.closed).toBe(true);
    setVisibility('visible');
    expect(FakeEventSource.opened).toHaveLength(2);
    unmount();
    expect(latest().closed).toBe(true);
  });
});
