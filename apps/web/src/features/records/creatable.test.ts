import { describe, expect, it } from 'vitest';
import type { Attribute, BlueprintWithAttributes } from './api';
import { offersCreate } from './creatable';

const blueprint = (
  attributes: Attribute[],
  extra: Partial<BlueprintWithAttributes['blueprint']> = {},
): BlueprintWithAttributes => ({
  blueprint: {
    id: '123e4567-e89b-12d3-a456-426614174000',
    code: 'stock_item',
    name: 'Stock item',
    status: 'published',
    version: 1,
    views: {},
    ...extra,
  },
  attributes,
  table_path_attributes: [],
});

const readonly = (code: string): Attribute => ({
  code,
  name: code,
  value_type: 'string',
  readonly: true,
});

describe('offersCreate', () => {
  it('offers a create form when some field can be filled in', () => {
    expect(
      offersCreate(
        blueprint([
          readonly('number'),
          { code: 'title', name: 'Title', value_type: 'string' },
        ]),
      ),
    ).toBe(true);
  });

  it('offers none when every field is read-only, generated or a balance', () => {
    expect(
      offersCreate(
        blueprint([
          { ...readonly('number'), generated: { format: 'STK-{n}' } },
          {
            code: 'quantity',
            name: 'Quantity',
            value_type: 'number',
            readonly: true,
            balance: { min: 0 },
          },
          readonly('value'),
        ] as Attribute[]),
      ),
    ).toBe(false);
  });

  it("counts owned records, entered as the new record's lines, as fillable", () => {
    expect(
      offersCreate(
        blueprint([
          { ...readonly('number'), generated: { format: 'PZ/{n}' } },
          {
            code: 'lines',
            name: 'Lines',
            value_type: 'owned_records',
            readonly: true,
          },
        ] as Attribute[]),
      ),
    ).toBe(true);
  });

  it('counts a read-only field the record schema requires as fillable', () => {
    expect(
      offersCreate(
        blueprint([readonly('code')], {
          record_schema: { type: 'object', required: ['code'] },
        }),
      ),
    ).toBe(true);
  });
});
