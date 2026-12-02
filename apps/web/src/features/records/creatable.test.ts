import { describe, expect, it } from 'vitest';
import type { Attribute, BlueprintWithAttributes } from './api';
import { offersCreate, offersLinkedCreate } from './creatable';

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

describe('offersLinkedCreate', () => {
  const link: Attribute = {
    code: 'stock_item',
    name: 'Stock item',
    value_type: 'relationship',
  };
  const title: Attribute = {
    code: 'title',
    name: 'Title',
    value_type: 'string',
  };

  it('offers a form that starts out linking through an enterable relationship', () => {
    expect(offersLinkedCreate(blueprint([title, link]), 'stock_item')).toBe(
      true,
    );
  });

  it('offers no form of its own for records that are part of another', () => {
    const line = blueprint([title, link, { ...link, code: 'document' }]);
    const owned = {
      ...line,
      owner: {
        blueprint: 'receipt',
        attribute: 'lines',
        back_link: 'document',
      },
    };
    expect(offersCreate(owned)).toBe(false);
    // Neither from a record it links to, nor from its owner, whose lines
    // table adds them.
    expect(offersLinkedCreate(owned, 'stock_item')).toBe(false);
    expect(offersLinkedCreate(owned, 'document')).toBe(false);
  });

  it('offers none when a movement sets the relationship', () => {
    const issue = blueprint([title, link], {
      movements: [
        {
          code: 'stock',
          direction: 'out',
          quantity: 'quantity',
          target: {
            relationship: 'stock_item',
            blueprint: 'stock_level',
            balance: 'quantity',
            key: 'product',
            values: { product: 'product' },
            create_missing: false,
            editable: false,
          },
        },
      ],
    });
    expect(offersCreate(issue)).toBe(true);
    expect(offersLinkedCreate(issue, 'stock_item')).toBe(false);
    // A target people pick themselves can start out set.
    const picked = blueprint([title, link], {
      movements: issue.blueprint.movements?.map((movement) => ({
        ...movement,
        target: { ...movement.target, editable: true },
      })),
    });
    expect(offersLinkedCreate(picked, 'stock_item')).toBe(true);
  });

  it('offers none for a read-only relationship, unless the record schema requires it', () => {
    const readonlyLink = { ...link, readonly: true };
    expect(
      offersLinkedCreate(blueprint([title, readonlyLink]), 'stock_item'),
    ).toBe(false);
    expect(
      offersLinkedCreate(
        blueprint([title, readonlyLink], {
          record_schema: { type: 'object', required: ['stock_item'] },
        }),
        'stock_item',
      ),
    ).toBe(true);
  });

  it('offers none for a relationship the blueprint does not have', () => {
    expect(offersLinkedCreate(blueprint([title, link]), 'missing')).toBe(false);
  });
});
