import { describe, expect, it } from 'vitest';
import {
  optionKinds,
  recordAndActionOptions,
  relationshipOptionKey,
  scopeOptions,
} from './relationshipAutocompleteOptions';

const matches = [{ id: 'r1', label: 'Oak table', blueprint: 'product' }];

describe('recordAndActionOptions', () => {
  it('lists matches, then create, then browse', () => {
    expect(
      recordAndActionOptions({
        canBrowse: true,
        canCreate: true,
        matches,
        text: 'oak',
      }),
    ).toEqual([
      { kind: optionKinds.record, ...matches[0] },
      { kind: optionKinds.create, query: 'oak' },
      { kind: optionKinds.browse },
    ]);
  });

  it('offers create only with text and permission', () => {
    const kinds = (canCreate: boolean, text: string) =>
      recordAndActionOptions({
        canBrowse: false,
        canCreate,
        matches: [],
        text,
      });
    expect(kinds(true, '')).toEqual([]);
    expect(kinds(false, 'oak')).toEqual([]);
  });
});

it('matches blueprints by name in any case', () => {
  const names: Record<string, string> = { product: 'Product', brand: 'Brand' };
  const search = (text: string) =>
    scopeOptions(['product', 'brand'], (code) => names[code], text).map(
      ({ blueprint }) => blueprint,
    );
  expect(search('PROD')).toEqual(['product']);
  expect(search('')).toEqual(['product', 'brand']);
});

it('gives records, blueprints and actions distinct keys', () => {
  expect(
    relationshipOptionKey({ kind: optionKinds.record, id: 'r1', label: 'A' }),
  ).toBe('r1');
  expect(
    relationshipOptionKey({ kind: optionKinds.scope, blueprint: 'browse' }),
  ).not.toBe(relationshipOptionKey({ kind: optionKinds.browse }));
});
