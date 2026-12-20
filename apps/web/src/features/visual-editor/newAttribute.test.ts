import { describe, expect, it } from 'vitest';
import { parse } from 'yaml';
import { fieldKinds } from './constants';
import { withNewAttribute } from './newAttribute';
import { parseVisualBlueprint } from './visualModel';

const definition = `format_version: 1
code: material
name: Material
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [name]
  table:
    type: table
    columns:
      - field: name
attributes:
  - code: name
    value_type: string
`;

const add = (options?: { showInTable: boolean }) => {
  const parsed = parseVisualBlueprint(definition);
  if (!('blueprint' in parsed)) throw new Error('unreadable');
  return parse(
    withNewAttribute(
      definition,
      parsed.blueprint,
      {
        code: 'recycled_share',
        kind: fieldKinds.text,
        name: 'Recycled share',
        required: false,
        settings: {},
      },
      options,
    ),
  ) as {
    attributes: { code: string }[];
    views: { table: { columns: { field: string }[] } };
  };
};

describe('withNewAttribute', () => {
  it('appends the attribute and leaves a configured table alone', () => {
    const next = add();
    expect(next.attributes.map(({ code }) => code)).toEqual([
      'name',
      'recycled_share',
    ]);
    expect(next.views.table.columns).toEqual([{ field: 'name' }]);
  });

  it('also adds a table column when asked, so the field shows in the Explorer', () => {
    expect(add({ showInTable: true }).views.table.columns).toEqual([
      { field: 'name' },
      { field: 'recycled_share' },
    ]);
  });
});
