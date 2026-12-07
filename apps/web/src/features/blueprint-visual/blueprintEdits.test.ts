import { describe, expect, it } from 'vitest';
import productDefinition from '../blueprints/templates/product.yaml?raw';
import basicDefinition from '../blueprints/templates/basic.yaml?raw';
import {
  addAttribute,
  attributeReferenceCount,
  changeAttribute,
  moveAttribute,
  removeAttribute,
  renameAttribute,
  setAttributeKind,
  setBlueprintProperty,
  setDropdownFields,
  setRequired,
  setTableColumn,
} from './blueprintEdits';
import { parseVisualBlueprint, type VisualBlueprint } from './blueprintModel';
import { fieldKinds } from './constants';

const blueprint = (definition: string): VisualBlueprint => {
  const parsed = parseVisualBlueprint(definition);
  if (!('blueprint' in parsed)) throw new Error('not a blueprint');
  return parsed.blueprint;
};

/** The lines of `after` that differ from `before`, by a plain line diff. */
const changedLines = (before: string, after: string) => {
  const kept = new Set(before.split('\n'));
  return after.split('\n').filter((line) => !kept.has(line));
};

describe('blueprint edits', () => {
  it('changes one line and keeps the rest of the formatting', () => {
    const renamed = setBlueprintProperty(productDefinition, 'name', 'Item');
    expect(changedLines(productDefinition, renamed)).toEqual(['name: Item']);
    expect(renamed.split('\n')).toHaveLength(
      productDefinition.split('\n').length,
    );
    // Flow collections keep their spacing although the printer would pad them.
    expect(renamed).toContain('fields: [name, sku]');
    expect(renamed).toContain('# Lexicon references such as {{Product}}');
  });

  it('quotes labels that start with a lexicon reference', () => {
    const named = changeAttribute(basicDefinition, 0, { name: '{{Title}}' });
    expect(named).toContain("name: '{{Title}}'");
    expect(blueprint(named).attributes[0].name).toBe('{{Title}}');
  });

  it('adds a field after the others with the same spacing', () => {
    const added = addAttribute(basicDefinition, {
      code: 'price',
      kind: fieldKinds.number,
      name: 'Price',
      required: true,
    });
    expect(
      added.endsWith(
        '\n  - code: price\n    name: Price\n    value_type: number\n',
      ),
    ).toBe(true);
    expect(added).toContain('\n\n  - code: price');
    const price = blueprint(added).attributes.at(-1);
    expect(price).toMatchObject({
      code: 'price',
      kind: 'number',
      required: true,
    });
    expect(added).toContain(
      `record_schema: '{"type":"object","required":["name","price"]}'`,
    );
  });

  it('writes choice options with labels into the value schema', () => {
    const added = addAttribute(basicDefinition, {
      code: 'size',
      kind: fieldKinds.choice,
      name: 'Size',
      settings: {
        choices: [
          { code: 's', label: 'Small' },
          { code: 'm', label: '' },
        ],
      },
    });
    expect(blueprint(added).attributes.at(-1)).toMatchObject({
      choices: [
        { code: 's', label: 'Small' },
        { code: 'm', label: '' },
      ],
      customValidation: false,
      kind: 'choice',
    });
    const changed = changeAttribute(added, 2, {
      choices: [{ code: 'm', label: 'Medium' }],
    });
    expect(blueprint(changed).attributes[2].choices).toEqual([
      { code: 'm', label: 'Medium' },
    ]);
  });

  it('sets and clears limits in a JSON string schema', () => {
    const limited = changeAttribute(basicDefinition, 0, {
      maxLength: 80,
      minLength: null,
    });
    expect(limited).toContain(
      `value_schema: '{"type":"string","maxLength":80}'`,
    );
    const cleared = changeAttribute(limited, 0, { maxLength: null });
    expect(cleared).not.toContain('value_schema');
  });

  it('names the JSON type of a new limit', () => {
    const added = addAttribute(basicDefinition, {
      code: 'price',
      kind: fieldKinds.number,
      name: 'Price',
    });
    expect(changeAttribute(added, 2, { minimum: 0 })).toContain(
      `value_schema: '{"type":"number","minimum":0}'`,
    );
  });

  it('edits a YAML mapping schema key by key', () => {
    const definition = [
      'format_version: 1',
      'code: shirt',
      'name: Shirt',
      'kind: record',
      'attributes:',
      '  - code: size',
      '    value_type: string',
      '    value_schema:',
      '      type: string',
      '      # The sizes we stock.',
      '      enum: [s, m]',
      '',
    ].join('\n');
    const changed = changeAttribute(definition, 0, {
      choices: [
        { code: 's', label: '' },
        { code: 'm', label: '' },
        { code: 'l', label: 'Large' },
      ],
    });
    expect(changed).toContain('# The sizes we stock.');
    expect(blueprint(changed).attributes[0].choices).toHaveLength(3);
  });

  it('drops settings of the old kind when the kind changes', () => {
    const product = blueprint(productDefinition);
    const index = product.attributes.findIndex(({ code }) => code === 'price');
    const changed = setAttributeKind(
      productDefinition,
      index,
      fieldKinds.link,
      {
        targets: ['category'],
      },
    );
    expect(blueprint(changed).attributes[index]).toMatchObject({
      cardinality: 'one',
      kind: 'link',
      targets: ['category'],
    });
    expect(blueprint(changed).attributes[index].minimum).toBeUndefined();
  });

  it('removes a field with its view blocks, columns and required entry', () => {
    const product = blueprint(productDefinition);
    const index = product.attributes.findIndex(({ code }) => code === 'sku');
    const removed = removeAttribute(productDefinition, index);
    const after = blueprint(removed);
    expect(after.attributes.map(({ code }) => code)).not.toContain('sku');
    expect(after.dropdownFields).toEqual(['name']);
    expect(after.tableColumns).not.toContain('sku');
    expect(removed).not.toMatch(/field: sku/);
    expect(removed).toContain('"required":["name","price","status"]');
  });

  it('counts references and renames them with the field', () => {
    expect(attributeReferenceCount(basicDefinition, 0)).toBeGreaterThan(2);
    const renamed = renameAttribute(basicDefinition, 0, 'title');
    if (!('definition' in renamed)) throw new Error(renamed.problem);
    expect(renamed.definition).toContain('fields: [title]');
    expect(renamed.definition).toContain('"required":["title"]');
    expect(renamed.definition).not.toMatch(/\bfield: name\b/);
    expect(renameAttribute(basicDefinition, 0, 'notes')).toHaveProperty(
      'problem',
    );
  });

  it('moves fields and keeps blank lines in place', () => {
    const moved = moveAttribute(basicDefinition, 1, 0);
    expect(blueprint(moved).attributes.map(({ code }) => code)).toEqual([
      'notes',
      'name',
    ]);
    expect(moved).toContain('attributes:\n  - code: notes');
    expect(moved).toContain('value_type: string\n\n  - code: name');
  });

  it('manages picker labels, table columns and required fields', () => {
    const labelled = setDropdownFields(basicDefinition, ['name', 'notes']);
    expect(labelled).toContain('fields: [name, notes]');
    const shown = setTableColumn(labelled, 'notes', true);
    expect(blueprint(shown).tableColumns).toEqual(['name', 'notes']);
    expect(
      blueprint(setTableColumn(shown, 'notes', false)).tableColumns,
    ).toEqual(['name']);
    const optional = setRequired(basicDefinition, 'name', false);
    expect(optional).toContain(`record_schema: '{"type":"object"}'`);
  });

  it('creates a record schema when the first field becomes required', () => {
    const definition = [
      'format_version: 1',
      'code: note',
      'name: Note',
      'kind: record',
      'attributes:',
      '  - code: title',
      '    value_type: string',
      '',
    ].join('\n');
    const required = setRequired(definition, 'title', true);
    expect(required).toContain(
      `kind: record\nrecord_schema: '{"type":"object","required":["title"]}'\nattributes:`,
    );
    const withLabel = setDropdownFields(definition, ['title']);
    expect(withLabel).toContain(
      'views:\n  dropdown_option:\n    type: dropdown_option\n    fields: [title]\nattributes:',
    );
  });

  it('separates a new field like the YAML editor and keeps blank lines', () => {
    const single = `code: x
attributes:
  - code: title
    value_type: string

  # Kept for later.

views:
  table:
    type: table
    columns: [{ field: title }]
`;
    expect(
      addAttribute(single, { code: 'z', kind: fieldKinds.text, name: 'Z' }),
    ).toBe(
      single.replace(
        '    value_type: string\n',
        '    value_type: string\n\n  - code: z\n    name: Z\n    value_type: string\n',
      ),
    );
    const compact =
      'code: x\nattributes:\n  - code: a\n    value_type: string\n  - code: b\n    value_type: string\n';
    expect(
      addAttribute(compact, { code: 'z', kind: fieldKinds.text, name: 'Z' }),
    ).toBe(`${compact}  - code: z\n    name: Z\n    value_type: string\n`);
  });
});
