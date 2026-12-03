import { describe, expect, it } from 'vitest';
import type {
  Attribute,
  BlueprintWithAttributes,
  FormAttributeValue,
} from './api';
import {
  enterableOnCreate,
  recordSchemaRequiredAttributes,
  withFillableReadonlyAttributes,
} from './enterableAttributes';
import { attributeValueTypes } from './valueTypes';

const attribute = (code: string, options: object = {}) =>
  ({
    code,
    value_type: attributeValueTypes.string,
    ...options,
  }) as Attribute;

describe('recordSchemaRequiredAttributes', () => {
  it('reads only string codes of a well-formed list', () => {
    expect(recordSchemaRequiredAttributes({ required: ['a', 1] })).toEqual([
      'a',
    ]);
    expect(recordSchemaRequiredAttributes({ required: 'a' })).toEqual([]);
    expect(recordSchemaRequiredAttributes(null)).toEqual([]);
  });
});

describe('withFillableReadonlyAttributes', () => {
  const blueprint = (...attributes: Attribute[]) =>
    ({
      attributes,
      blueprint: { record_schema: { required: ['sku', 'number'] } },
    }) as unknown as BlueprintWithAttributes;

  it('unlocks a required readonly attribute until it holds a value', () => {
    const source = blueprint(attribute('sku', { readonly: true }));
    expect(
      withFillableReadonlyAttributes(source, []).attributes[0].readonly,
    ).toBe(false);
    expect(
      withFillableReadonlyAttributes(source, [
        { attribute_code: 'sku' } as FormAttributeValue,
      ]),
    ).toBe(source);
  });

  it('keeps generated and optional readonly attributes locked', () => {
    const source = blueprint(
      attribute('number', { generated: {}, readonly: true }),
      attribute('note', { readonly: true }),
    );
    expect(withFillableReadonlyAttributes(source, [])).toBe(source);
  });
});

it('leaves out fields nothing can be entered in, unless they hold a value', () => {
  const attributes = [
    attribute('title'),
    attribute('locked', { readonly: true }),
    attribute('number', { generated: {} }),
    attribute('moved'),
    attribute('lines', {
      readonly: true,
      value_type: attributeValueTypes.ownedRecords,
    }),
  ];
  const codes = (values: Record<string, string>) =>
    enterableOnCreate(attributes, values, new Set(['moved'])).map(
      ({ code }) => code,
    );
  expect(codes({})).toEqual(['title', 'lines']);
  expect(codes({ locked: 'x' })).toEqual(['title', 'locked', 'lines']);
});
