import { describe, expect, it } from 'vitest';
import type { BlueprintWithAttributes } from '../records/api';
import { attributeSchema } from '../records/schemas';
import {
  buildExplorerTableColumns,
  configuredColumnLabel,
} from './explorerTableColumns';

const attributes = [
  attributeSchema.parse({
    code: 'product_family',
    name: 'Family',
    value_type: 'string',
  }),
  attributeSchema.parse({ code: 'unit_price', value_type: 'number' }),
  attributeSchema.parse({
    code: 'brand',
    value_type: 'relationship',
    target_blueprint_code: 'brand',
  }),
];

const blueprintWithTable = (
  table: unknown,
  tablePathAttributes: BlueprintWithAttributes['table_path_attributes'] = [],
) =>
  ({
    blueprint: { views: { table } },
    attributes,
    table_path_attributes: tablePathAttributes,
  }) as unknown as BlueprintWithAttributes;

describe('buildExplorerTableColumns', () => {
  it('labels unlabelled columns with attribute names', () => {
    const columns = buildExplorerTableColumns(
      blueprintWithTable({
        type: 'table',
        columns: [{ field: 'product_family' }, { field: 'unit_price' }],
      }),
      true,
    );
    expect(columns.map(configuredColumnLabel)).toEqual([
      'Family',
      'unit price',
    ]);
  });

  it('prefers configured column labels over attribute names', () => {
    const columns = buildExplorerTableColumns(
      blueprintWithTable({
        type: 'table',
        columns: [
          { field: 'product_family' },
          { field: 'product_family', label: 'Line' },
          { field: 'brand.brand_name' },
        ],
      }),
      true,
    );
    expect(columns.map(configuredColumnLabel)).toEqual([
      'Family',
      'Line',
      'brand.brand name',
    ]);
  });

  it('names a related field by its blueprint and its own name', () => {
    const columns = buildExplorerTableColumns(
      blueprintWithTable(
        {
          type: 'table',
          columns: [
            { field: 'brand.brand_name' },
            { field: 'brand.country.iso_code' },
            { field: 'brand.founded', label: 'Since' },
            { field: 'spec.thickness_mm' },
          ],
        },
        [
          {
            code: 'brand.brand_name',
            value_type: 'string',
            sortable: true,
            name: 'Name',
            blueprint_name: 'Brand',
          },
          {
            code: 'brand.country.iso_code',
            value_type: 'string',
            sortable: true,
            blueprint_name: 'Country',
          },
          {
            code: 'brand.founded',
            value_type: 'date',
            sortable: true,
            name: 'Founded',
            blueprint_name: 'Brand',
          },
          // Several blueprints declare it, so none is named.
          {
            code: 'spec.thickness_mm',
            value_type: 'number',
            sortable: true,
            name: 'Thickness',
          },
        ],
      ),
      true,
    );
    expect(columns.map(configuredColumnLabel)).toEqual([
      'Brand: Name',
      'Country: iso code',
      'Since',
      'Thickness',
    ]);
  });
});
