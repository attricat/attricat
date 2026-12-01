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

describe('containedRecordTargets', () => {
  it('lists what the owned records link to, once each', () => {
    // Not orders, through the back link or another relationship to them.
    expect(containedRecordTargets('order', orderLine)).toEqual([
      'item',
      'warehouse',
      'store',
    ]);
  });

  it('waits for the owned blueprint to load', () => {
    expect(containedRecordTargets('order', undefined)).toEqual([]);
  });
});
