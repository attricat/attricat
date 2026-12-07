// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest';

const load = async () => (await import('./fieldDetails')).useFieldDetailsStore;

describe('useFieldDetailsStore', () => {
  afterEach(() => {
    localStorage.clear();
    vi.resetModules();
  });

  it('starts off and remembers the choice for the next page load', async () => {
    const store = await load();
    expect(store.getState().shown).toBe(false);
    store.getState().setShown(true);
    vi.resetModules();
    expect((await load()).getState().shown).toBe(true);
  });

  it('ignores a stored value it does not understand', async () => {
    const { fieldDetailsStorageKey } = await import('./fieldDetails');
    localStorage.setItem(fieldDetailsStorageKey, '"yes"');
    vi.resetModules();
    expect((await load()).getState().shown).toBe(false);
  });
});
