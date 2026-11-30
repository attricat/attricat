import { describe, expect, it } from 'vitest';
import {
  columnSuffixPaths,
  layoutSuffixPaths,
  suffixText,
  tableColumnSuffixes,
} from './suffixes';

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

describe('tableColumnSuffixes', () => {
  it('maps each column field to its first suffix paths', () => {
    const suffixes = tableColumnSuffixes({
      type: 'table',
      columns: [
        { field: 'number' },
        { field: 'base_quantity', suffix: ['item.base_unit.code'] },
        {
          field: 'quantity',
          suffix: ['conversion.unit.code', 'item.base_unit.code'],
        },
        { field: 'quantity', suffix: ['unit_note'] },
      ],
    });
    expect([...suffixes]).toEqual([
      ['base_quantity', ['item.base_unit.code']],
      ['quantity', ['conversion.unit.code', 'item.base_unit.code']],
    ]);
    expect(columnSuffixPaths(suffixes)).toEqual([
      'item.base_unit.code',
      'conversion.unit.code',
    ]);
  });

  it('finds nothing without a table view', () => {
    expect(tableColumnSuffixes(undefined).size).toBe(0);
    expect(tableColumnSuffixes({ type: 'stack', children: [] }).size).toBe(0);
  });
});
