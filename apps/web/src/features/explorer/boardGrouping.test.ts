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
            { code: 'released', label: 'Released', tone: 'success' },
          ],
        },
      }),
    ]);

    expect(fields).toMatchObject([
      {
        code: 'state',
        label: 'state',
        options: [
          { code: 'draft', label: 'Draft' },
          { code: 'released', label: 'Released', color: 'success' },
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

  it('moves a status along its transitions and any other choice freely', () => {
    const [state, size] = boardGroupFields([
      attribute('size', { enum: ['s', 'm'] }),
      attribute('state', {
        'x-attricat-status': {
          version: 1,
          options: [
            { code: 'draft', label: 'Draft' },
            { code: 'released', label: 'Released' },
          ],
          transitions: [
            { from: null, to: 'draft' },
            { from: 'draft', to: 'released' },
          ],
        },
      }),
    ]);

    expect(state.canMove('draft', 'released')).toBe(true);
    expect(state.canMove(null, 'draft')).toBe(true);
    expect(state.canMove('released', 'draft')).toBe(false);
    expect(state.canMove(null, 'released')).toBe(false);
    expect(size.canMove('m', 's')).toBe(true);
  });
});
