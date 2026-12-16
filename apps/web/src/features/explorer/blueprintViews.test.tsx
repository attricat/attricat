// @vitest-environment jsdom
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { renderHook } from '@testing-library/react';
import type { ReactNode } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { authQueryKeys } from '../auth/queryKeys';
import { useBlueprintViews, useRecordBlueprintView } from './blueprintViews';
import { blueprintViewsStorageKeyPrefix } from './constants';

const as = (user_id: string, workspace_id = 'w') => {
  const client = new QueryClient({
    defaultOptions: { queries: { staleTime: Infinity } },
  });
  client.setQueryData(authQueryKeys.session(), { user_id, workspace_id });
  return {
    wrapper: ({ children }: { children: ReactNode }) => (
      <QueryClientProvider client={client}>{children}</QueryClientProvider>
    ),
  };
};
const viewsOf = (...viewer: Parameters<typeof as>) =>
  renderHook(() => useBlueprintViews(), as(...viewer)).result.current;

describe('blueprint views', () => {
  beforeEach(() => {
    localStorage.clear();
    vi.useFakeTimers({
      now: new Date('2026-12-03T09:00:00Z'),
      toFake: ['Date'],
    });
  });
  afterEach(() => vi.useRealTimers());

  it('remembers the latest view of each blueprint', () => {
    const { rerender } = renderHook(
      ({ code }: { code?: string }) => useRecordBlueprintView(code),
      { ...as('ada'), initialProps: { code: 'orders' } as { code?: string } },
    );
    vi.setSystemTime(new Date('2026-12-04T09:00:00Z'));
    rerender({ code: 'items' });
    rerender({ code: undefined });

    expect(viewsOf('ada')).toEqual({
      orders: '2026-12-03T09:00:00.000Z',
      items: '2026-12-04T09:00:00.000Z',
    });
  });

  it('keeps people and workspaces sharing a browser apart', () => {
    renderHook(() => useRecordBlueprintView('orders'), as('ada'));

    expect(viewsOf('bob')).toEqual({});
    expect(viewsOf('ada', 'other')).toEqual({});
  });

  it('ignores stored data it does not understand', () => {
    localStorage.setItem(
      `${blueprintViewsStorageKeyPrefix}w.ada`,
      '{"orders":"soon"}',
    );
    expect(viewsOf('ada')).toEqual({});
  });
});
