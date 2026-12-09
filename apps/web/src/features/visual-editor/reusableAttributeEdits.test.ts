import { describe, expect, it } from 'vitest';
import imageDefinition from '../reusable-attributes/templates/image.yaml?raw';
import textDefinition from '../reusable-attributes/templates/text.yaml?raw';
import { changeAttribute, setAttributeKind } from './definitionEdits';
import { parseVisualReusableAttribute } from './visualModel';
import { fieldKinds, standaloneAttribute } from './constants';

const read = (definition: string) => {
  const parsed = parseVisualReusableAttribute(definition);
  if (!('attribute' in parsed)) throw new Error('unreadable');
  return parsed.attribute;
};

describe('reusable attribute edits', () => {
  it('reads the template as one attribute with search settings', () => {
    expect(read(textDefinition)).toMatchObject({
      code: 'short_description',
      facetable: false,
      kind: fieldKinds.text,
      maxLength: 280,
      name: 'Short description',
      searchable: true,
    });
    // Its file policy is left to YAML.
    expect(read(imageDefinition).advancedKeys).toEqual(['file_policy']);
    expect(parseVisualReusableAttribute('- a')).toEqual({ error: 'shape' });
  });

  it('edits the top level and keeps comments', () => {
    const edited = changeAttribute(textDefinition, standaloneAttribute, {
      code: 'summary',
      facetable: true,
      maxLength: 140,
      name: 'Summary',
    });
    expect(edited).toBe(
      textDefinition
        .replace('code: short_description', 'code: summary')
        .replace('name: Short description', 'name: Summary')
        .replace('searchable: true\n', 'searchable: true\nfacetable: true\n')
        .replace('maxLength: 280', 'maxLength: 140'),
    );
    const unsearched = changeAttribute(edited, standaloneAttribute, {
      facetable: false,
      searchable: false,
    });
    // The comment about search goes with the setting; the others stay.
    expect(unsearched).not.toMatch(/searchable|facetable/i);
    expect(unsearched).toContain('# value_schema is JSON Schema');
  });

  it('links to one blueprint by its code', () => {
    const linked = setAttributeKind(
      textDefinition,
      standaloneAttribute,
      fieldKinds.link,
      { targets: ['product'] },
    );
    expect(linked).toContain('value_type: relationship');
    expect(linked).toContain('target_blueprint_code: product');
    expect(linked).not.toContain('value_schema');
    expect(read(linked)).toMatchObject({
      kind: fieldKinds.link,
      targets: ['product'],
    });
    const anyBlueprint = changeAttribute(linked, standaloneAttribute, {
      targets: [],
    });
    expect(anyBlueprint).not.toContain('target_blueprint');
  });

  it('drops the file policy when a file becomes text', () => {
    const text = setAttributeKind(
      imageDefinition,
      standaloneAttribute,
      fieldKinds.text,
    );
    expect(text).toContain('value_type: string');
    expect(text).not.toMatch(/file_policy|cardinality/);
  });

  it('writes keys in their place whatever order they are set in', () => {
    let edited = setAttributeKind(
      textDefinition,
      standaloneAttribute,
      fieldKinds.link,
    );
    edited = changeAttribute(edited, standaloneAttribute, {
      targets: ['supplier'],
    });
    edited = changeAttribute(edited, standaloneAttribute, { facetable: true });
    expect(edited).toBe(`code: short_description
name: Short description
value_type: relationship

# Searchable values are matched by the Explorer search box.
searchable: true
facetable: true
target_blueprint_code: supplier
cardinality: one
`);
  });

  it('writes upload settings into file_policy', () => {
    expect(read(imageDefinition).kind).toBe(fieldKinds.photo);
    const gallery = setAttributeKind(
      textDefinition,
      standaloneAttribute,
      fieldKinds.gallery,
    );
    expect(gallery).toContain(
      'file_policy:\n  cardinality: many\n  image_only: true\n',
    );
    expect(read(gallery)).toMatchObject({
      advancedKeys: [],
      files: { imageOnly: true, many: true },
      kind: fieldKinds.gallery,
    });
    // A plain file needs no file_policy; the server fills in its defaults.
    const file = changeAttribute(gallery, standaloneAttribute, {
      files: { imageOnly: false, many: false },
    });
    expect(file).not.toContain('file_policy');
    expect(read(file).kind).toBe(fieldKinds.file);
    const photo = changeAttribute(file, standaloneAttribute, {
      files: { imageOnly: true },
    });
    expect(photo).toContain('file_policy:\n  image_only: true\n');
  });
});
