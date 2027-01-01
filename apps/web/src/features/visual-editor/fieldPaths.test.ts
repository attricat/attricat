import { expect, it } from 'vitest';
import { browsePathOptions, type CatalogueBlueprint } from './fieldPaths';
import { parseVisualBlueprint } from './visualModel';

const attributesOf = (...lines: string[]) => {
  const parsed = parseVisualBlueprint(
    [
      'format_version: 1',
      'code: item',
      'name: Item',
      'kind: record',
      'attributes:',
      '  - code: link',
      '    value_type: relationship',
      '    target_blueprint: model',
      ...lines.map((line) => `    ${line}`),
      '',
    ].join('\n'),
  );
  if (!('blueprint' in parsed)) throw new Error('not a blueprint');
  return parsed.blueprint.attributes;
};

const catalogue = new Map<string, CatalogueBlueprint>([
  [
    'model',
    {
      attributes: attributesOf('cardinality: one'),
      code: 'model',
      name: 'Model',
    },
  ],
]);

const pathsThrough = (...lines: string[]) =>
  browsePathOptions(attributesOf(...lines), catalogue).map(({ path }) => path);

it('offers paths only through links to one record', () => {
  expect(pathsThrough('cardinality: one')).toEqual(['link', 'link.link']);
  expect(pathsThrough('cardinality: many')).toEqual(['link']);
  // The server's default: many, or one for a tree.
  expect(pathsThrough()).toEqual(['link']);
  expect(pathsThrough('hierarchy: tree')).toEqual(['link', 'link.link']);
});
