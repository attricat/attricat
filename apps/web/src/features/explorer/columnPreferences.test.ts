// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import {
  clearExplorerColumnPreferences,
  getExplorerColumnPreferences,
  setExplorerColumnPreferences,
} from './columnPreferences';

const blueprintId = '123e4567-e89b-12d3-a456-426614174000';
const columns = ['id', 'display', 'schema', 'name'];

let storage: Map<string, string>;

beforeEach(() => {
  storage = new Map();
  Object.defineProperty(globalThis, 'localStorage', {
    configurable: true,
    value: {
      getItem: (key: string) => storage.get(key) ?? null,
      removeItem: (key: string) => storage.delete(key),
      setItem: (key: string, value: string) => storage.set(key, value),
    },
  });
});

afterEach(() => storage.clear());

describe('explorer column preferences', () => {
  it('keeps preferences for columns another revision does not show', () => {
    const newest = ['id', 'added', 'name'];
    setExplorerColumnPreferences(blueprintId, {
      hidden: ['added'],
      order: ['name', 'added', 'id'],
    });
    // An older revision has no such column.
    setExplorerColumnPreferences(blueprintId, {
      hidden: ['id'],
      order: ['id', 'name'],
    });
    expect(getExplorerColumnPreferences(blueprintId, newest)).toEqual({
      hidden: ['id', 'added'],
      order: ['id', 'added', 'name'],
    });
  });

  it('returns the table order when no preferences are stored', () => {
    expect(getExplorerColumnPreferences(blueprintId, columns)).toEqual({
      hidden: ['schema'],
      order: columns,
    });
  });

  it('hides the publication and schema columns until a viewer chooses them', () => {
    const withPublication = ['id', 'display', 'publication', 'schema', 'name'];
    expect(getExplorerColumnPreferences(blueprintId, withPublication)).toEqual({
      hidden: ['publication', 'schema'],
      order: withPublication,
    });
  });

  it('keeps saved choices while reconciling changed table columns', () => {
    setExplorerColumnPreferences(blueprintId, {
      hidden: ['schema', 'removed'],
      order: ['name', 'removed', 'id'],
    });

    expect(getExplorerColumnPreferences(blueprintId, columns)).toEqual({
      hidden: ['schema'],
      order: ['name', 'id', 'display', 'schema'],
    });
  });

  it('deduplicates corrupt or old saved columns without losing new columns', () => {
    setExplorerColumnPreferences(blueprintId, {
      hidden: ['schema', 'schema'],
      order: ['name', 'name', 'id'],
    });
    expect(getExplorerColumnPreferences(blueprintId, columns)).toEqual({
      hidden: ['schema'],
      order: ['name', 'id', 'display', 'schema'],
    });
  });

  it('hides the system tags column until a viewer chooses it', () => {
    const withTags = [...columns, 'systemTags'];
    expect(getExplorerColumnPreferences(blueprintId, withTags)).toEqual({
      hidden: ['schema', 'systemTags'],
      order: withTags,
    });

    // Preferences stored before the column existed hide it too.
    setExplorerColumnPreferences(blueprintId, { hidden: [], order: columns });
    expect(getExplorerColumnPreferences(blueprintId, withTags)).toEqual({
      hidden: ['systemTags'],
      order: withTags,
    });

    // Once a viewer shows it, it stays shown.
    setExplorerColumnPreferences(blueprintId, { hidden: [], order: withTags });
    expect(getExplorerColumnPreferences(blueprintId, withTags)).toEqual({
      hidden: [],
      order: withTags,
    });
  });

  it('clears saved choices for a blueprint', () => {
    setExplorerColumnPreferences(blueprintId, {
      hidden: ['schema'],
      order: ['display', 'id', 'schema', 'name'],
    });
    clearExplorerColumnPreferences(blueprintId);

    expect(getExplorerColumnPreferences(blueprintId, columns)).toEqual({
      hidden: ['schema'],
      order: columns,
    });
  });
});
