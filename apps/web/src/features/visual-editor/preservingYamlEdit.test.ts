import { describe, expect, it } from 'vitest';
import { parse } from 'yaml';
import { editYaml } from './preservingYamlEdit';

const setIn = (text: string, path: (number | string)[], value: unknown) =>
  editYaml(text, (document) => document.setIn(path, value));

describe('editYaml', () => {
  it.each([
    'Tick [ x ] to agree',
    'Use { code } here',
    'First line\nTick [ x ] to agree',
    `It's "[ x ]": agreed`,
  ])('writes the brackets of a text as they are: %s', (description) => {
    const text = 'name: Item\ndescription: old\nfields: [name, sku]\n';
    expect(parse(setIn(text, ['description'], description))).toEqual({
      name: 'Item',
      description,
      fields: ['name', 'sku'],
    });
  });

  it('does not take the spacing of a text for the flow style', () => {
    const text = 'a: Tick [ x ] or [ y ] or [ z ]\nb: [one, two]\n';
    expect(setIn(text, ['b', 1], 'three')).toBe(
      'a: Tick [ x ] or [ y ] or [ z ]\nb: [one, three]\n',
    );
  });

  it('matches the flow style after an apostrophe in a key', () => {
    const text = "a: [one]\nit's: [one, two]\n";
    expect(setIn(text, ["it's", 1], 'three')).toBe(
      "a: [one]\nit's: [one, three]\n",
    );
  });

  it('keeps the padding the author uses', () => {
    const text = 'a: [ one, two ]\nb: {x: [ 1 ]}\n';
    expect(setIn(text, ['b', 'x', 0], 2)).toBe(
      'a: [ one, two ]\nb: {x: [ 2 ]}\n',
    );
  });

  it('keeps the indentation of a bracket on its own line', () => {
    const text = 'a:\n  b: [\n    one, # first\n    two\n  ]\n  c: [x]\n';
    const edited = setIn(text, ['a', 'b', 1], 'three');
    expect(parse(edited)).toEqual({ a: { b: ['one', 'three'], c: ['x'] } });
    expect(edited).toMatch(/^ {2,}\]$/m);
  });
});
