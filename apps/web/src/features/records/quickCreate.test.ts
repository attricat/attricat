import { describe, expect, it } from 'vitest';
import type { BlueprintWithAttributes } from './api';
import {
  quickCreateFieldCodes,
  quickCreateInitialValues,
  quickCreateLayout,
} from './quickCreate';

const targetId = '123e4567-e89b-12d3-a456-426614174001';

const blueprint = ({
  views = {},
  required = [],
}: {
  views?: Record<string, unknown>;
  required?: string[];
} = {}): BlueprintWithAttributes =>
  ({
    blueprint: {
      id: '123e4567-e89b-12d3-a456-426614174000',
      code: 'contact',
      name: 'Contact',
      version: 1,
      status: 'published',
      views,
      record_schema: { type: 'object', required },
    },
    attributes: [
      { code: 'name', value_type: 'string' },
      { code: 'email', value_type: 'string' },
      { code: 'notes', value_type: 'string' },
      { code: 'number', value_type: 'string', readonly: true },
      { code: 'active', value_type: 'boolean' },
      {
        code: 'region',
        value_type: 'relationship',
        cardinality: 'one',
        target_blueprint_code: 'region',
      },
    ],
    table_path_attributes: [],
  }) as unknown as BlueprintWithAttributes;

describe('quickCreateFieldCodes', () => {
  it('lists the view fields, then required fields the view leaves out', () => {
    expect(
      quickCreateFieldCodes(
        blueprint({
          views: { quick_create: { type: 'quick_create', fields: ['email'] } },
          required: ['name', 'email'],
        }),
      ),
    ).toEqual(['email', 'name']);
  });

  it('shows the required fields without a view', () => {
    expect(quickCreateFieldCodes(blueprint({ required: ['name'] }))).toEqual([
      'name',
    ]);
  });

  it('falls back to the label fields, leaving out relationship paths', () => {
    expect(
      quickCreateFieldCodes(
        blueprint({
          views: {
            dropdown_option: {
              type: 'dropdown_option',
              fields: ['name', 'region.name'],
            },
          },
        }),
      ),
    ).toEqual(['name']);
  });

  it('is empty, for the full form, when nothing narrows it', () => {
    expect(quickCreateFieldCodes(blueprint())).toEqual([]);
  });

  it('leaves out fields a person cannot enter and fields filled in for them', () => {
    expect(
      quickCreateFieldCodes(
        blueprint({
          views: {
            quick_create: {
              type: 'quick_create',
              fields: ['number', 'region', 'name', 'missing'],
            },
          },
        }),
        new Set(['region']),
      ),
    ).toEqual(['name']);
  });
});

describe('quickCreateLayout', () => {
  it('stacks the fields in order', () => {
    expect(quickCreateLayout(['name', 'email'])).toEqual({
      type: 'stack',
      children: [
        { type: 'field', field: 'name' },
        { type: 'field', field: 'email' },
      ],
    });
  });
});

describe('quickCreateInitialValues', () => {
  const labelled = blueprint({
    views: {
      dropdown_option: { type: 'dropdown_option', fields: ['name', 'email'] },
    },
  });

  it('puts the typed query in the first text field of the label', () => {
    expect(
      quickCreateInitialValues({ blueprint: labelled, query: '  Kim  ' }),
    ).toEqual({ values: { name: 'Kim' }, fixed: new Set() });
  });

  it('fills in exact picker filters and a target scope, and fixes them', () => {
    const { values, fixed } = quickCreateInitialValues({
      blueprint: labelled,
      query: 'Kim',
      targetFilters: [{ field: 'region', selected_target_ids: [targetId] }],
      targetValueFilters: [
        { field: 'active', operator: 'eq', value: true },
        { field: 'notes', operator: 'contains', value: 'x' },
        { field: 'number', operator: 'eq', value: '7' },
      ],
    });
    expect(values).toEqual({ active: 'true', name: 'Kim', region: targetId });
    expect([...fixed].sort()).toEqual(['active', 'region']);
  });

  it('skips the label field when a filter already fixes it', () => {
    expect(
      quickCreateInitialValues({
        blueprint: labelled,
        query: 'Kim',
        targetValueFilters: [{ field: 'name', operator: 'eq', value: 'Ada' }],
      }).values,
    ).toEqual({ name: 'Ada', email: 'Kim' });
  });
});
