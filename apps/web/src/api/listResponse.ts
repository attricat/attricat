import { z } from 'zod';

/** A list as the API answers it, `{ items: [...] }`, read as its items. */
export const itemsResponseSchema = <T extends z.ZodType>(item: T) =>
  z.object({ items: z.array(item) }).transform(({ items }) => items);

/**
 * One page of a list: its items and the cursor of the next page, `null` on
 * the last one.
 */
export const cursorPageSchema = <T extends z.ZodType>(item: T) =>
  z.object({ items: z.array(item), next_cursor: z.string().nullable() });

/** The query parameter that asks for the page a `next_cursor` names. */
export const cursorParam = 'cursor';

/** The query string that asks for the page at `cursor`, or the first page. */
export const cursorQuery = (cursor?: string) =>
  cursor ? `?${new URLSearchParams({ [cursorParam]: cursor })}` : '';

/** The cursor of the page after `page`, or `undefined` when none follows. */
export const nextPageCursor = (page: { next_cursor: string | null }) =>
  page.next_cursor ?? undefined;

/** The first page of an infinite query paged by cursor. */
export const firstPageCursor = undefined as string | undefined;
