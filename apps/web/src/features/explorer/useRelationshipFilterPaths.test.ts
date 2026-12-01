import { describe, expect, it } from 'vitest';
import type { Attribute, BlueprintWithAttributes } from '../records/api';
import { containedRecordTargets } from './useRelationshipFilterPaths';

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
    code: 'replaces',
    name: 'Replaces',
    value_type: 'relationship',
    target_blueprint_code: 'order',
  },
  {
    code: 'item',
    name: 'Item',
    value_type: 'relationship',
    target_blueprint_code: 'item',
  },
  {
    code: 'warehouse',
    name: 'Warehouse',
    value_type: 'relationship',
    target_blueprint_codes: ['warehouse', 'store'],
  },
  {
    code: 'spare',
    name: 'Spare',
    value_type: 'relationship',
    target_blueprint_code: 'item',
  },
  { code: 'quantity', name: 'Quantity', value_type: 'integer' },
  { code: 'payload', value_type: 'json' },
]);

const owned = { blueprint: 'order_line', fields: ['order'], owned_by: 'order' };

describe('containedRecordTargets', () => {
  it('lists what the records that are part of these link to, once each', () => {
    // Not orders, through the owning relationship or another back to them.
    expect(containedRecordTargets('order', [owned], [orderLine])).toEqual([
      'item',
      'warehouse',
      'store',
    ]);
  });

  it('leaves out blueprints whose records are not part of these', () => {
    expect(
      containedRecordTargets(
        'order',
        [{ blueprint: 'order_line', fields: ['order'], owned_by: null }],
        [orderLine],
      ),
    ).toEqual([]);
  });

  it('waits for an owned blueprint to load', () => {
    expect(containedRecordTargets('order', [owned], [undefined])).toEqual([]);
  });
});
