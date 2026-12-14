import { describe, expect, it } from 'vitest';
import {
  fieldKind,
  fieldKinds,
  PRINCIPAL_SCHEMA_KEY,
  readEmbeddedSchema,
  STATUS_SCHEMA_KEY,
} from './fieldKinds';
import { attributeValueTypes } from './valueTypes';

const single = { imageOnly: false, many: false };

describe('fieldKind', () => {
  it('classifies embedded strings and mappings alike, with annotations before enum', () => {
    const choice = { enum: ['a', 'b'] };
    for (const [schema, expected] of [
      [choice, fieldKinds.choice],
      [{ ...choice, [STATUS_SCHEMA_KEY]: {} }, fieldKinds.status],
      [{ ...choice, [PRINCIPAL_SCHEMA_KEY]: {} }, fieldKinds.person],
    ] as const) {
      for (const input of [schema, JSON.stringify(schema)]) {
        expect(
          fieldKind(
            attributeValueTypes.string,
            readEmbeddedSchema(input),
            single,
          ),
        ).toBe(expected);
      }
    }
  });

  it('distinguishes an absent schema from invalid custom validation', () => {
    expect(readEmbeddedSchema(undefined)).toBeNull();
    expect(readEmbeddedSchema('{')).toBeUndefined();
    expect(readEmbeddedSchema('[]')).toBeUndefined();
  });

  it('only treats image-only files as photos or galleries', () => {
    const file = (imageOnly: boolean, many: boolean) =>
      fieldKind(attributeValueTypes.file, null, { imageOnly, many });
    expect(file(false, true)).toBe(fieldKinds.file);
    expect(file(true, false)).toBe(fieldKinds.photo);
    expect(file(true, true)).toBe(fieldKinds.gallery);
  });
});
