import { describe, expect, it } from 'vitest';
import type { Attribute, BlueprintWithAttributes } from '../records/api';
import { reverseHopPaths } from './useRelationshipFilterPaths';

const blueprint = (
  code: string,
  name: string,
  attributes: Partial<Attribute>[],
) =>
  ({
    blueprint: { code, name, views: {} },
    attributes,
  }) as unknown as BlueprintWithAttributes;

const orderLine = blueprint('order_line', 'Order line', [
  {
    code: 'order',
    name: 'Order',
    value_type: 'relationship',
    target_blueprint_code: 'order',
  },
  {
    code: 'item',
    name: 'Item',
    value_type: 'relationship',
    target_blueprint_code: 'item',
  },
  { code: 'quantity', name: 'Quantity', value_type: 'integer' },
  { code: 'payload', value_type: 'json' },
]);

describe('reverseHopPaths', () => {
  it('reaches back through blueprints linking to the searched one', () => {
    const { relationshipPaths, fieldPaths } = reverseHopPaths(
      'order',
      [{ blueprint: 'order_line', fields: ['order'] }],
      [orderLine],
    );
    // The relationship back to orders is the hop itself, not a path.
    expect(relationshipPaths).toEqual([
      expect.objectContaining({
        attribute: expect.objectContaining({
          code: 'order_line.item',
          name: 'Order line → Item',
          target_blueprint_code: 'item',
        }),
        passed: ['order', 'order_line'],
      }),
    ]);
    // Fields a filter can compare; JSON can't be filtered.
    expect(fieldPaths).toEqual([
      expect.objectContaining({
        code: 'order_line.quantity',
        name: 'Order line → Quantity',
        value_type: 'integer',
      }),
    ]);
  });

  it('leaves out blueprints linking through several relationships', () => {
    const transfer = blueprint('transfer', 'Transfer', [
      { code: 'name', value_type: 'string' },
    ]);
    expect(
      reverseHopPaths(
        'order',
        [{ blueprint: 'transfer', fields: ['from_order', 'to_order'] }],
        [transfer],
      ),
    ).toEqual({ relationshipPaths: [], fieldPaths: [] });
  });

  it('leaves out blueprints named like what the API reads first', () => {
    const linking = [{ blueprint: 'order_line', fields: ['order'] }];
    // A relationship of the order, or the order's own name, would be
    // followed forward instead.
    for (const reserved of ['ORDER_LINE', 'order_line'])
      expect(
        reverseHopPaths('order', linking, [orderLine], [reserved]),
      ).toEqual({ relationshipPaths: [], fieldPaths: [] });
    expect(
      reverseHopPaths('order', linking, [orderLine], ['customer'])
        .relationshipPaths,
    ).toHaveLength(1);
  });

  it('waits for a linking blueprint to load', () => {
    expect(
      reverseHopPaths(
        'order',
        [{ blueprint: 'order_line', fields: ['order'] }],
        [undefined],
      ),
    ).toEqual({ relationshipPaths: [], fieldPaths: [] });
  });
});
