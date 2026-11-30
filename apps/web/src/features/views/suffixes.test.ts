import { describe, expect, it } from 'vitest';
import { layoutSuffixPaths, suffixText } from './suffixes';

describe('suffixText', () => {
  const paths = ['conversion.unit.code', 'item.base_unit.code'];

  it('shows the first path with a value', () => {
    expect(
      suffixText(paths, {
        'conversion.unit.code': 'box',
        'item.base_unit.code': 'pcs',
      }),
    ).toBe('box');
    expect(suffixText(paths, { 'item.base_unit.code': 'pcs' })).toBe('pcs');
  });

  it('skips empty values and shows nothing when no path has one', () => {
    expect(
      suffixText(paths, {
        'conversion.unit.code': '',
        'item.base_unit.code': null,
      }),
    ).toBeUndefined();
    expect(suffixText(paths, {})).toBeUndefined();
    expect(suffixText(undefined, { unit: 'kg' })).toBeUndefined();
  });
});

describe('layoutSuffixPaths', () => {
  it('collects the suffix paths of field blocks at any depth', () => {
    expect(
      layoutSuffixPaths({
        type: 'stack',
        children: [
          {
            type: 'field',
            field: 'quantity',
            suffix: ['conversion.unit.code', 'item.base_unit.code'],
          },
          {
            type: 'tabs',
            tabs: [
              {
                label: 'More',
                children: [
                  {
                    type: 'field',
                    field: 'base_quantity',
                    suffix: ['item.base_unit.code'],
                  },
                  { type: 'field', field: 'note' },
                ],
              },
            ],
          },
        ],
      }).sort(),
    ).toEqual(['conversion.unit.code', 'item.base_unit.code']);
  });

  it('reads nothing from a view that is not a layout', () => {
    expect(
      layoutSuffixPaths({
        type: 'table',
        columns: [{ field: 'quantity', suffix: ['unit'] }],
      }),
    ).toEqual([]);
    expect(layoutSuffixPaths(undefined)).toEqual([]);
  });
});
