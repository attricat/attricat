import { describe, expect, it } from 'vitest';
import {
  draftMapping,
  initialDraft,
  missingKeyAttributes,
  repeatedColumns,
} from './mapping';
import type { RecordImport, RecordImportOptions } from './schemas';

const recordImport = {
  mapping: null,
  suggested_mapping: {
    columns: [
      { column: 0, attribute_code: 'sku' },
      { column: 2, attribute_code: 'name', context_code: 'pl' },
    ],
    update_key: null,
  },
} as unknown as RecordImport;

const options: RecordImportOptions = {
  blueprint_code: 'product',
  attributes: [],
  contexts: ['default', 'pl'],
  unique_keys: [{ code: 'sku', attributes: ['sku'] }],
};

describe('import mapping drafts', () => {
  it('starts from the suggestion and sends it back unchanged', () => {
    expect(draftMapping(initialDraft(recordImport))).toEqual({
      columns: [
        {
          column: 0,
          attribute_code: 'sku',
          context_code: null,
          relationship_match: null,
        },
        {
          column: 2,
          attribute_code: 'name',
          context_code: 'pl',
          relationship_match: null,
        },
      ],
      update_key: null,
    });
  });

  it('leaves out ignored columns and names the default context by omission', () => {
    expect(
      draftMapping({
        columns: {
          0: undefined,
          1: { attribute_code: 'name', context_code: 'default' },
        },
        updateKey: 'sku',
      }),
    ).toEqual({
      columns: [
        {
          column: 1,
          attribute_code: 'name',
          context_code: null,
          relationship_match: null,
        },
      ],
      update_key: 'sku',
    });
  });

  it('finds columns that fill the same attribute and context twice', () => {
    expect(
      repeatedColumns({
        columns: {
          0: { attribute_code: 'name' },
          1: { attribute_code: 'name', context_code: 'pl' },
          2: { attribute_code: 'name', context_code: 'default' },
        },
        updateKey: null,
      }),
    ).toEqual(new Set([2]));
  });

  it('names update key attributes no default-context column fills', () => {
    expect(
      missingKeyAttributes(
        {
          columns: { 0: { attribute_code: 'sku', context_code: 'pl' } },
          updateKey: 'sku',
        },
        options,
      ),
    ).toEqual(['sku']);
    expect(
      missingKeyAttributes(
        { columns: { 0: { attribute_code: 'sku' } }, updateKey: 'sku' },
        options,
      ),
    ).toEqual([]);
  });
});
