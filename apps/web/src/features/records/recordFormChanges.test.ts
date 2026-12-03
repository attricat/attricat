import { describe, expect, it } from 'vitest';
import type { Attribute } from './api';
import {
  changedFieldCodes,
  clearedFieldCodes,
  fieldErrorItems,
  hasQueuedFiles,
  visibleFieldErrors,
} from './recordFormChanges';
import { attributeValueTypes } from './valueTypes';

const attribute = (
  code: string,
  valueType: Attribute['value_type'] = attributeValueTypes.string,
) => ({ code, name: code.toUpperCase(), value_type: valueType }) as Attribute;

const title = attribute('title');
const brand = attribute('brand', attributeValueTypes.relationship);
const photos = attribute('photos', attributeValueTypes.file);

describe('changedFieldCodes', () => {
  it('compares values with the starting ones, a missing one being empty', () => {
    expect(
      changedFieldCodes([title, brand], { title: 'A' }, { title: 'B' }, {}),
    ).toEqual(new Set(['title']));
    expect(changedFieldCodes([title], {}, { title: '' }, undefined)).toEqual(
      new Set(),
    );
  });

  it('counts a file attribute as changed by its queued files alone', () => {
    const fields = { photos: 'ignored' };
    expect(changedFieldCodes([photos], {}, fields, { photos: 0 }).size).toBe(0);
    expect(changedFieldCodes([photos], {}, fields, { photos: 1 })).toEqual(
      new Set(['photos']),
    );
  });
});

describe('clearedFieldCodes', () => {
  it('names emptied scalars, not relationships, files or untouched blanks', () => {
    const initial = { title: 'A', brand: 'id', photos: 'x', note: ' ' };
    const cleared = { title: ' ', brand: '', photos: '', note: '' };
    expect(
      clearedFieldCodes(
        [title, brand, photos, attribute('note')],
        initial,
        cleared,
      ),
    ).toEqual(['title']);
  });
});

describe('visibleFieldErrors', () => {
  const base = {
    fieldErrors: { title: 'Required', photos: 'Required' },
    fileCounts: undefined,
    serverFieldErrors: {},
    submitAttempted: false,
    touchedCodes: new Set<string>(),
  };

  it('holds back errors of untouched fields until a save is attempted', () => {
    expect(visibleFieldErrors(base)).toEqual({});
    expect(
      visibleFieldErrors({ ...base, touchedCodes: new Set(['title']) }),
    ).toEqual({ title: 'Required' });
    expect(visibleFieldErrors({ ...base, submitAttempted: true })).toEqual(
      base.fieldErrors,
    );
  });

  it('always shows server errors, below the form’s own', () => {
    const serverFieldErrors = { title: 'Taken', brand: 'Gone' };
    expect(visibleFieldErrors({ ...base, serverFieldErrors })).toEqual(
      serverFieldErrors,
    );
    expect(
      visibleFieldErrors({
        ...base,
        serverFieldErrors,
        touchedCodes: new Set(['title']),
      }),
    ).toEqual({ title: 'Required', brand: 'Gone' });
  });

  it('drops the error of a file field once a file is queued', () => {
    expect(
      visibleFieldErrors({
        ...base,
        fileCounts: { photos: 1 },
        submitAttempted: true,
      }),
    ).toEqual({ title: 'Required' });
  });
});

it('lists field errors in form order, skipping codes without an attribute', () => {
  expect(
    fieldErrorItems([title, brand], ['brand', 'gone', 'title'], {
      title: 'T',
      brand: 'B',
      gone: 'G',
    }).map(({ id, message }) => [id, message]),
  ).toEqual([
    ['brand', 'B'],
    ['title', 'T'],
  ]);
});

it('knows whether any file is queued', () => {
  expect(hasQueuedFiles(undefined)).toBe(false);
  expect(hasQueuedFiles({ photos: 0 })).toBe(false);
  expect(hasQueuedFiles({ photos: 0, manual: 2 })).toBe(true);
});
