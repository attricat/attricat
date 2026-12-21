import { describe, expect, it } from 'vitest';
import type { Attribute } from '../records/api';
import { boardGroupFields } from './boardGrouping';

const attribute = (code: string, value_schema?: unknown) =>
  ({ code, name: null, value_type: 'string', value_schema }) as Attribute;

describe('boardGroupFields', () => {
  it('offers statuses first, then other fixed choices, and skips free values', () => {
    const fields = boardGroupFields([
      attribute('title'),
      attribute('size', {
        enum: ['s', 'm'],
        'x-attricat-enum-labels': { s: 'Small' },
      }),
      attribute('state', {
        'x-attricat-status': {
          version: 1,
          options: [
            { code: 'draft', label: 'Draft' },
            { code: 'released', label: 'Released' },
          ],
        },
      }),
    ]);

    expect(fields).toEqual([
      {
        code: 'state',
        label: 'state',
        options: [
          { code: 'draft', label: 'Draft' },
          { code: 'released', label: 'Released' },
        ],
      },
      {
        code: 'size',
        label: 'size',
        options: [
          { code: 's', label: 'Small' },
          { code: 'm', label: 'm' },
        ],
      },
    ]);
  });
});
