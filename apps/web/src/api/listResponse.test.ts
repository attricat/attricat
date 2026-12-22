import { describe, expect, it } from 'vitest';
import { z } from 'zod';
import {
  cursorPageSchema,
  cursorQuery,
  itemsResponseSchema,
  nextPageCursor,
} from './listResponse';

const item = z.object({ id: z.string() });

describe('list responses', () => {
  it('reads a list from its items and rejects a bare array', () => {
    const schema = itemsResponseSchema(item);
    expect(schema.parse({ items: [{ id: 'a' }] })).toEqual([{ id: 'a' }]);
    expect(schema.safeParse([{ id: 'a' }]).success).toBe(false);
  });

  it('continues a paged list from its next cursor until it is null', () => {
    const schema = cursorPageSchema(item);
    const page = schema.parse({ items: [{ id: 'a' }], next_cursor: 'a b' });
    expect(nextPageCursor(page)).toBe('a b');
    expect(cursorQuery(nextPageCursor(page))).toBe('?cursor=a+b');
    const last = schema.parse({ items: [], next_cursor: null });
    expect(nextPageCursor(last)).toBeUndefined();
    expect(cursorQuery(nextPageCursor(last))).toBe('');
    expect(schema.safeParse({ items: [] }).success).toBe(false);
  });
});
