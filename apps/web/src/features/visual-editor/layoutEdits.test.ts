import { describe, expect, it } from 'vitest';
import basicDefinition from '../blueprints/templates/basic.yaml?raw';
import productDefinition from '../blueprints/templates/product.yaml?raw';
import {
  addGroup,
  addIncomingRelationship,
  createLayout,
  insertBlock,
  moveBlock,
  moveGroup,
  moveIncomingRelationship,
  removeBlock,
  removeGroup,
  removeIncomingRelationship,
  renameGroup,
  setBlockSettings,
  unwrapBlock,
  wrapBlock,
} from './layoutEdits';
import {
  offeredNewButtons,
  parseLayout,
  placedFields,
  type LayoutBlock,
} from './layoutModel';
import { parseStrictYaml } from '../../components/yamlSyntax';
import { removeView } from './viewEdits';

const layout = (definition: string) => {
  const parsed = parseStrictYaml(definition);
  if ('error' in parsed) throw new Error('invalid YAML');
  const root = parseLayout(
    (parsed.data as { views?: { detail?: unknown } }).views?.detail,
  );
  if (!root) throw new Error('no layout');
  return root;
};

/** A compact outline of a block tree, such as `stack[field:name]`. */
const outline = (block: LayoutBlock): string => {
  const own = block.field ? `${block.type}:${block.field}` : block.type;
  if (block.blocks) return `${own}[${block.blocks.map(outline).join(',')}]`;
  if (block.groups)
    return `${own}[${block.groups
      .map((group) => `${group.label}(${group.blocks.map(outline).join(',')})`)
      .join(',')}]`;
  return own;
};

describe('layout edits', () => {
  it('reads the product layout as a tree', () => {
    const root = layout(productDefinition);
    expect(outline(root)).toBe(
      'stack[stack[field:name,field:sku,field:status],tabs[{{Overview}}(grid[field:price,field:color,field:website],field:description),{{Images}}(field:main_photo,field:product_images)]]',
    );
    expect(root.blocks?.[0].component).toBe('attricat.record_heading');
    expect(root.blocks?.[1].groups?.[0].path).toEqual([
      'children',
      1,
      'tabs',
      0,
    ]);
    expect([...placedFields(root)]).toContain('product_images');
  });

  it('creates a layout with a heading after the other views', () => {
    const bare = removeView(basicDefinition, 'detail');
    const created = createLayout(bare, {
      blocks: [{ field: 'notes', type: 'field' }],
      headingFields: ['name'],
    });
    expect(created).toContain(`    fields: [name]
  detail:
    type: stack
    children:
      - type: stack
        component: { id: attricat.record_heading, version: 1 }
        children:
          - { type: field, field: name }
      - { type: field, field: notes }
  table:`);
  });

  it('inserts, changes and removes blocks', () => {
    const grid = insertBlock(
      basicDefinition,
      ['children'],
      { type: 'grid' },
      1,
    );
    expect(outline(layout(grid))).toBe(
      'stack[stack[field:name],grid[],field:notes]',
    );
    expect(grid).toContain('      - type: grid\n        children: []\n');
    const filled = insertBlock(grid, ['children', 1, 'children'], {
      field: 'notes',
      type: 'field',
    });
    expect(filled).toContain(
      '      - type: grid\n        children: [{ type: field, field: notes }]\n',
    );
    const columns = setBlockSettings(filled, ['children', 1], { columns: 3 });
    expect(layout(columns).blocks?.[1].columns).toBe(3);
    expect(setBlockSettings(columns, ['children', 1], { columns: null })).toBe(
      filled,
    );
    const plain = setBlockSettings(basicDefinition, ['children', 1], {
      component: null,
    });
    expect(plain).toContain(
      '      - type: field\n        field: notes\n  table:',
    );
    expect(removeBlock(grid, ['children', 1])).toBe(basicDefinition);
  });

  it('moves blocks within a list, into a container and back out', () => {
    const product = productDefinition;
    // The description, last in the Overview tab, goes first in it.
    const first = moveBlock(
      product,
      ['children', 1, 'tabs', 0, 'children', 1],
      ['children', 1, 'tabs', 0, 'children'],
      0,
    );
    expect(outline(layout(first))).toContain(
      '{{Overview}}(field:description,grid[',
    );
    // The SKU leaves the heading for the Images tab.
    const across = moveBlock(
      product,
      ['children', 0, 'children', 1],
      ['children', 1, 'tabs', 1, 'children'],
      2,
    );
    expect(outline(layout(across))).toBe(
      'stack[stack[field:name,field:status],tabs[{{Overview}}(grid[field:price,field:color,field:website],field:description),{{Images}}(field:main_photo,field:product_images,field:sku)]]',
    );
    // A container never moves into itself.
    expect(
      moveBlock(
        product,
        ['children', 1],
        ['children', 1, 'tabs', 0, 'children'],
        0,
      ),
    ).toBe(product);
  });

  it('wraps a block in a container and unwraps it again', () => {
    const wrapped = wrapBlock(
      basicDefinition,
      ['children', 1],
      'tabs',
      'Notes',
    );
    expect(outline(layout(wrapped))).toBe(
      'stack[stack[field:name],tabs[Notes(field:notes)]]',
    );
    expect(unwrapBlock(wrapped, ['children', 1])).toBe(basicDefinition);
    const unwrapped = unwrapBlock(productDefinition, ['children', 1]);
    expect(outline(layout(unwrapped))).toBe(
      'stack[stack[field:name,field:sku,field:status],grid[field:price,field:color,field:website],field:description,field:main_photo,field:product_images]',
    );
  });

  it('keeps the comment above a container it unwraps', () => {
    const commented = `views:
  detail:
    type: stack
    children:
      - {type: field, field: name}
      # Shipping details
      - type: grid
        columns: 2
        children:
          - {type: field, field: weight}
          - {type: field, field: size}
`;
    expect(unwrapBlock(commented, ['children', 1])).toContain(
      '      # Shipping details\n      - {type: field, field: weight}',
    );
  });

  it('adds, renames, moves and removes tabs', () => {
    const tabs = ['children', 1];
    const added = addGroup(productDefinition, tabs, 'Logistics');
    const renamed = renameGroup(added, tabs, 2, 'Stock');
    const moved = moveGroup(renamed, tabs, 2, 0);
    expect(layout(moved).blocks?.[1].groups?.map(({ label }) => label)).toEqual(
      ['Stock', '{{Overview}}', '{{Images}}'],
    );
    expect(removeGroup(moved, tabs, 0)).toBe(productDefinition);
  });

  it('adds an incoming list and sets up its relationships and table', () => {
    const list = ['children', 2];
    const added = insertBlock(basicDefinition, ['children'], {
      label: 'Orders',
      relationships: [{ field: 'customer', sourceBlueprint: 'order' }],
      type: 'incoming_relationship_list',
    });
    expect(added).toContain(
      '      - type: incoming_relationship_list\n' +
        '        label: Orders\n' +
        '        page_size: 10\n' +
        '        relationships:\n' +
        '          - { source_blueprint: order, field: customer }\n',
    );
    const incoming = layout(added).blocks?.[2];
    expect(incoming?.label).toBe('Orders');
    expect(incoming?.otherKeys).toEqual([]);
    expect(incoming?.incoming).toEqual({
      columns: [],
      create: true,
      display: 'links',
      editable: false,
      pageSize: 10,
      relationships: [{ field: 'customer', sourceBlueprint: 'order' }],
    });

    const two = addIncomingRelationship(added, list, {
      field: 'client',
      sourceBlueprint: 'invoice',
    });
    const moved = moveIncomingRelationship(two, list, 1, 0);
    expect(
      layout(moved).blocks?.[2].incoming?.relationships.map(
        ({ sourceBlueprint }) => sourceBlueprint,
      ),
    ).toEqual(['invoice', 'order']);
    expect(removeIncomingRelationship(two, list, 1)).toBe(added);
    // New buttons: one off, then all off on the list, then one back on.
    const newButtons = (definition: string) => {
      const incoming = layout(definition).blocks?.[2].incoming;
      return incoming && offeredNewButtons(incoming);
    };
    const oneOff = setBlockSettings(two, list, { newButtons: [true, false] });
    expect(oneOff).toContain(
      '          - { source_blueprint: invoice, field: client, create: false }\n',
    );
    expect(newButtons(oneOff)).toEqual([true, false]);
    const allOff = setBlockSettings(oneOff, list, {
      newButtons: [false, false],
    });
    expect(allOff).toContain('        page_size: 10\n        create: false\n');
    expect(allOff).not.toContain('client, create');
    expect(newButtons(allOff)).toEqual([false, false]);
    expect(setBlockSettings(allOff, list, { newButtons: [true, false] })).toBe(
      oneOff,
    );
    expect(setBlockSettings(oneOff, list, { newButtons: [true, true] })).toBe(
      two,
    );
    // A table has no New buttons, so it drops what leaves them out.
    const allOffTable = setBlockSettings(allOff, list, { display: 'table' });
    expect(allOffTable).not.toContain('create');

    const table = setBlockSettings(added, list, {
      display: 'table',
      editable: true,
      pageSize: 25,
      tableColumns: ['number', 'total'],
    });
    expect(layout(table).blocks?.[2].incoming).toMatchObject({
      columns: ['number', 'total'],
      display: 'table',
      editable: true,
      pageSize: 25,
    });
    expect(table).toContain(
      '        display: table\n' +
        '        page_size: 25\n' +
        '        editable: true\n' +
        '        columns: [number, total]\n',
    );
    // Back to links, the table's settings go.
    expect(
      setBlockSettings(table, list, { display: 'links', pageSize: 10 }),
    ).toBe(added);
  });
});
