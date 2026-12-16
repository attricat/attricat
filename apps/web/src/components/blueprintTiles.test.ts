import { describe, expect, it } from 'vitest';
import { blueprintTileColor, blueprintTileLetters } from './blueprintTiles';

describe('blueprintTileLetters', () => {
  it.each([
    ['Sales orders', 'SO'],
    ['Price list items', 'PL'],
    ['products', 'Pr'],
    ['(Old) łóżka', 'OŁ'],
    ['X', 'X'],
    ['—', ''],
  ])('shortens %s to %s', (name, letters) => {
    expect(blueprintTileLetters(name)).toBe(letters);
  });
});

describe('blueprintTileColor', () => {
  it('depends only on the code and varies between codes', () => {
    expect(blueprintTileColor('orders')).toBe(blueprintTileColor('orders'));
    const codes = ['orders', 'items', 'brands', 'leads', 'notes', 'models'];
    expect(new Set(codes.map(blueprintTileColor)).size).toBeGreaterThan(1);
  });
});
