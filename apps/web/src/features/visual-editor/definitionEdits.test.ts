import { describe, expect, it } from 'vitest';
import productDefinition from '../blueprints/templates/product.yaml?raw';
import basicDefinition from '../blueprints/templates/basic.yaml?raw';
import {
  addAttribute,
  changeAttribute,
  moveAttribute,
  removeAttribute,
  renameAttribute,
  setAttributeKind,
  setBlueprintProperties,
  setRequired,
} from './definitionEdits';
import { setDropdownFields } from './viewEdits';
import { parseVisualBlueprint, type VisualBlueprint } from './visualModel';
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
    const renamed = setBlueprintProperties(productDefinition, { name: 'Item' });
    expect(changedLines(productDefinition, renamed)).toEqual(['name: Item']);
    expect(renamed.split('\n')).toHaveLength(
      productDefinition.split('\n').length,
    );
    // Flow collections keep their spacing although the printer would pad them.
    expect(renamed).toContain('fields: [name, sku]');
    expect(renamed).toContain('# Lexicon references such as {{Product}}');
  });

  it('keeps status tones visible after a blueprint edit', () => {
    const renamed = setBlueprintProperties(productDefinition, { name: 'Item' });
    const status = blueprint(renamed).attributes.find(
      ({ code }) => code === 'status',
    );
    expect(status?.statusOptions).toContainEqual({
      code: 'active',
      label: 'Active',
      color: 'green',
    });
  });

  it('sets and clears tile and status colors without changing transitions', () => {
    const source = productDefinition.replace(
      '"color": "success"',
      '"tone": "success"',
    );
    const index = blueprint(source).attributes.findIndex(
      ({ code }) => code === 'status',
    );
    const colored = changeAttribute(
      setBlueprintProperties(source, { color: 'pink' }),
      index,
      { statusColor: { code: 'active', color: 'purple' } },
    );
    expect(blueprint(colored).color).toBe('pink');
    expect(blueprint(colored).attributes[index].statusOptions).toContainEqual({
      code: 'active',
      label: 'Active',
      color: 'purple',
    });
    expect(colored).not.toContain('"tone"');
    const cleared = changeAttribute(
      setBlueprintProperties(colored, { color: '' }),
      index,
      { statusColor: { code: 'active' } },
    );
    expect(blueprint(cleared).color).toBeUndefined();
    expect(
      blueprint(cleared).attributes[index].statusOptions?.find(
        ({ code }) => code === 'active',
      )?.color,
    ).toBeUndefined();
    expect(cleared).toContain('transitions');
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

  it('preserves stored codes and untranslated labels when coloring a choice', () => {
    const options = [
      { code: 's', label: '{{Small}}' },
      { code: 'l', label: '' },
    ];
    const source = addAttribute(basicDefinition, {
      code: 'size',
      name: 'Size',
      kind: fieldKinds.choice,
      required: false,
      settings: { choices: options },
    });
    const colored = changeAttribute(source, 2, {
      choices: [{ ...options[0], color: 'teal' }, options[1]],
    });
    expect(colored).not.toContain('x-attricat-enum-labels');
    expect(blueprint(colored).attributes[2].choices).toEqual([
      { ...options[0], color: 'teal' },
      options[1],
    ]);
    const reset = changeAttribute(colored, 2, { choices: options });
    expect(blueprint(reset).attributes[2].choices).toEqual(options);
  });

  it('keeps the default of a choice among its options', () => {
    const options = [
      { code: 's', label: 'Small' },
      { code: 'm', label: 'Medium' },
    ];
    const source = changeAttribute(
      addAttribute(basicDefinition, {
        code: 'size',
        kind: fieldKinds.choice,
        name: 'Size',
        settings: { choices: options },
      }),
      2,
      { defaultValue: 'm' },
    );
    const defaultAfter = (choices: typeof options) =>
      blueprint(changeAttribute(source, 2, { choices })).attributes[2]
        .defaultValue;
    expect(defaultAfter([options[0], { code: 'large', label: 'Large' }])).toBe(
      'large',
    );
    expect(defaultAfter([options[1]])).toBe('m');
    // The server refuses a default that is not an option.
    expect(defaultAfter([options[0]])).toBeUndefined();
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
    expect(after.views.dropdownOption?.fields).toEqual(['name']);
    expect(after.views.table?.columns?.map(({ field }) => field)).not.toContain(
      'sku',
    );
    expect(removed).not.toMatch(/field: sku/);
    expect(removed).toContain('"required":["name","price","status"]');
  });

  it('renames references with the field', () => {
    const renamed = renameAttribute(basicDefinition, 0, 'title');
    if (!('definition' in renamed)) throw new Error(renamed.problem);
    expect(renamed.definition).toContain('fields: [title]');
    expect(renamed.definition).toContain('"required":["title"]');
    expect(renamed.definition).not.toMatch(/\bfield: name\b/);
    expect(renameAttribute(basicDefinition, 0, 'notes')).toHaveProperty(
      'problem',
    );
  });

  it.each(['2024', 'true', 'null'])(
    'keeps %s text when renaming to it',
    (code) => {
      const renamed = renameAttribute(basicDefinition, 0, code);
      if (!('definition' in renamed)) throw new Error(renamed.problem);
      const { attributes, views } = blueprint(renamed.definition);
      expect(attributes[0].code).toBe(code);
      expect(views.dropdownOption?.fields).toEqual([code]);
      expect(renamed.definition).toContain(`"required":["${code}"]`);
    },
  );

  it('moves fields and keeps blank lines in place', () => {
    const moved = moveAttribute(basicDefinition, 1, 0);
    expect(blueprint(moved).attributes.map(({ code }) => code)).toEqual([
      'notes',
      'name',
    ]);
    expect(moved).toContain('attributes:\n  - code: notes');
    expect(moved).toContain('value_type: string\n\n  - code: name');
  });

  it('manages required fields', () => {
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

  it('adds photos and galleries with their upload settings', () => {
    const photo = addAttribute(basicDefinition, {
      code: 'photo',
      kind: fieldKinds.photo,
      name: 'Photo',
    });
    expect(photo).toContain(
      '  - code: photo\n    name: Photo\n    value_type: file\n    image_only: true\n',
    );
    const gallery = addAttribute(photo, {
      code: 'gallery',
      kind: fieldKinds.gallery,
      name: 'Gallery',
    });
    expect(gallery).toContain(
      '    value_type: file\n    cardinality: many\n    image_only: true\n',
    );
    expect(
      blueprint(gallery)
        .attributes.slice(-2)
        .map(({ kind, files }) => ({
          files,
          kind,
        })),
    ).toEqual([
      { files: { imageOnly: true, many: false }, kind: fieldKinds.photo },
      { files: { imageOnly: true, many: true }, kind: fieldKinds.gallery },
    ]);
  });

  it('reads a hand-written image file as the matching preset', () => {
    const definition = addAttribute(basicDefinition, {
      code: 'images',
      kind: fieldKinds.file,
      name: 'Images',
    }).replace(
      '    value_type: file\n',
      '    value_type: file\n    cardinality: many\n    ordered: false\n    allowed_extensions: [png]\n    image_only: true\n',
    );
    const images = blueprint(definition).attributes.at(-1);
    expect(images?.kind).toBe(fieldKinds.gallery);
    // Settings the editor does not show stay in YAML.
    expect(images?.advancedKeys).toEqual(['ordered', 'allowed_extensions']);
    // Fewer images keeps the other settings but drops ordering.
    const one = changeAttribute(definition, images!.location, {
      files: { many: false },
    });
    expect(blueprint(one).attributes.at(-1)?.kind).toBe(fieldKinds.photo);
    expect(one).not.toMatch(/cardinality|ordered/);
    expect(one).toContain('allowed_extensions: [png]');
  });

  it('drops every upload setting when a file becomes another kind', () => {
    const gallery = addAttribute(basicDefinition, {
      code: 'gallery',
      kind: fieldKinds.gallery,
      name: 'Gallery',
    }).replace(
      '    image_only: true\n',
      '    image_only: true\n    max_bytes: 1024\n',
    );
    const location = blueprint(gallery).attributes.length - 1;
    const text = setAttributeKind(gallery, location, fieldKinds.text);
    expect(text).not.toMatch(/cardinality|image_only|max_bytes/);
    expect(blueprint(text).attributes.at(-1)?.files).toBeUndefined();
  });
});
