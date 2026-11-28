// @vitest-environment jsdom
import { beforeEach, expect, it, vi } from 'vitest';

const runId = '00000000-0000-4000-8000-000000000001';
const recordId = '00000000-0000-4000-8000-000000000002';

beforeEach(() => {
  sessionStorage.clear();
  vi.resetModules();
});

it('still watches the runs started in this tab after a reload', async () => {
  const before = await import('./runWatchStore');
  before.useRunWatchStore.getState().watch(runId, [recordId]);

  vi.resetModules();
  const after = await import('./runWatchStore');
  expect(after.useRunWatchStore.getState().runIds).toEqual([runId]);
  expect(after.useRunWatchStore.getState().records).toEqual({
    [runId]: [recordId],
  });

  after.useRunWatchStore.getState().unwatch(runId);
  vi.resetModules();
  const finished = await import('./runWatchStore');
  expect(finished.useRunWatchStore.getState().runIds).toEqual([]);
});

it('ignores a stored value it does not recognize', async () => {
  sessionStorage.setItem('attricat.extension-runs.watched', '{"runIds": 1}');
  const { useRunWatchStore } = await import('./runWatchStore');
  expect(useRunWatchStore.getState().runIds).toEqual([]);
});
