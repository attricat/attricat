import { describe, expect, it } from 'vitest';
import basicDefinition from '../blueprints/templates/basic.yaml?raw';
import productDefinition from '../blueprints/templates/product.yaml?raw';
import {
  addLinkedCreateAction,
  addTableColumn,
  changeTableColumn,
  moveLinkedCreateAction,
  moveTableColumn,
  removeLinkedCreateAction,
  removeTableColumn,
  removeView,
  setDropdownFields,
  setExplorer,
  setViewFields,
  setViewSeparator,
} from './viewEdits';
import { parseVisualBlueprint } from './visualModel';
import { columnRenderers } from './viewModel';

const views = (definition: string) => {
  const parsed = parseVisualBlueprint(definition);
  if (!('blueprint' in parsed)) throw new Error('not a blueprint');
  return parsed.blueprint.views;
};

/** The lines of `after` that differ from `before`, by a plain line diff. */
const changedLines = (before: string, after: string) => {
  const kept = new Set(before.split('\n'));
  return after.split('\n').filter((line) => !kept.has(line));
};

describe('view edits', () => {
  it('reads the views the Views tab edits', () => {
    const product = views(productDefinition);
    expect(product.defined).toEqual(['dropdown_option', 'detail', 'table']);
    expect(product.other).toEqual([]);
    expect(product.dropdownOption).toEqual({
      fields: ['name', 'sku'],
      otherKeys: [],
      separator: ' / ',
    });
    expect(product.table?.columns?.[0]).toEqual({
      field: 'main_photo',
      link: false,
      otherKeys: [],
      renderer: columnRenderers.thumbnail,
    });
  });

  it('changes a field list in place and keeps its quoting', () => {
    const quoted = productDefinition.replace(
      'fields: [name, sku]',
      "fields: ['name', sku]",
    );
    const changed = setDropdownFields(quoted, ['name', 'sku', 'price']);
    expect(changedLines(quoted, changed)).toEqual([
      "    fields: ['name', sku, price]",
    ]);
  });

  it('creates a page title in its place and removes it when emptied', () => {
    const titled = setViewFields(basicDefinition, 'page_title', ['name']);
    expect(titled).toContain(
      'fields: [name]\n  page_title:\n    type: page_title\n    fields: [name]\n  detail:',
    );
    expect(views(titled).pageTitle?.fields).toEqual(['name']);
    expect(setViewFields(titled, 'page_title', [])).toBe(basicDefinition);
    // The picker label stays even when empty, for the check to flag.
    expect(
      views(setViewFields(basicDefinition, 'dropdown_option', []))
        .dropdownOption?.fields,
    ).toEqual([]);
  });

  it('sets and clears a separator', () => {
    const separated = setViewSeparator(
      basicDefinition,
      'dropdown_option',
      ' – ',
    );
    expect(views(separated).dropdownOption?.separator).toBe(' – ');
    expect(setViewSeparator(separated, 'dropdown_option', '')).toBe(
      basicDefinition,
    );
  });

  it('adds, changes, moves and removes table columns', () => {
    const added = addTableColumn(basicDefinition, 'notes');
    expect(added).toContain(
      '      - { field: name }\n      - { field: notes }',
    );
    const labelled = changeTableColumn(added, 1, {
      label: 'Remarks',
      link: false,
    });
    expect(labelled).toContain('- { field: notes, label: Remarks }');
    const moved = moveTableColumn(labelled, 1, 0);
    expect(views(moved).table?.columns?.map(({ field }) => field)).toEqual([
      'notes',
      'name',
    ]);
    const thumbnail = changeTableColumn(moved, 1, {
      renderer: columnRenderers.thumbnail,
    });
    expect(thumbnail).toContain(
      '- { field: name, renderer: { id: attricat.table_image, version: 1 } }',
    );
    expect(
      changeTableColumn(thumbnail, 1, { renderer: columnRenderers.plain }),
    ).toBe(moved);
    // The last column takes the view with it, back to the default columns.
    const one = removeTableColumn(basicDefinition, 0);
    expect(views(one).table).toBeUndefined();
    expect(one).not.toContain('table:');
  });

  it('creates and clears the Explorer defaults', () => {
    const closed = setExplorer(basicDefinition, { browseBy: false });
    expect(closed).toContain(
      '  explorer:\n    type: explorer\n    browse_by: false\n',
    );
    const unlisted = setExplorer(closed, { listed: false });
    expect(views(unlisted).explorer).toEqual({
      browseBy: false,
      listed: false,
      otherKeys: [],
    });
    expect(setExplorer(unlisted, { browseBy: null, listed: true })).toBe(
      basicDefinition,
    );
  });

  it('adds, moves and removes linked-create actions', () => {
    const one = addLinkedCreateAction(basicDefinition, {
      field: 'company',
      sourceBlueprint: 'contact',
    });
    expect(one).toContain(
      '  linked_create:\n    type: linked_create\n    actions: [{ source_blueprint: contact, field: company }]\n',
    );
    const two = addLinkedCreateAction(one, {
      field: 'company',
      sourceBlueprint: 'deal',
    });
    const moved = moveLinkedCreateAction(two, 1, 0);
    expect(
      views(moved).linkedCreate?.actions.map((a) => a.sourceBlueprint),
    ).toEqual(['deal', 'contact']);
    expect(
      removeLinkedCreateAction(removeLinkedCreateAction(moved, 0), 0),
    ).toBe(basicDefinition);
  });

  it('removes a view and an emptied views mapping', () => {
    let definition = basicDefinition;
    for (const name of ['dropdown_option', 'detail', 'table'])
      definition = removeView(definition, name);
    expect(definition).not.toContain('views:');
  });
});
