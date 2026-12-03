import { expect, it } from 'vitest';
import { closestKey } from './definitionFixes';

it('suggests the nearest key within two edits', () => {
  expect(closestKey('lable', ['label', 'table', 'code'])).toBe('table');
  expect(closestKey('atributes', ['attributes', 'includes'])).toBe(
    'attributes',
  );
});

it('suggests nothing for a key unlike any other', () => {
  expect(closestKey('colour', ['label', 'code'])).toBeUndefined();
  expect(closestKey('label', [])).toBeUndefined();
});
