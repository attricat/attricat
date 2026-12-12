import { isMap, YAMLMap, YAMLSeq, type Node } from 'yaml';
import { separatesNewItem } from '../definition-editor/listItemSpacing';

/**
 * Edits of YAML lists that keep the author's layout: blank lines stay
 * where they were, and new items follow the style of their siblings.
 */

/** A new empty list, written on one line. */
export const flowList = () => {
  const list = new YAMLSeq();
  list.flow = true;
  return list;
};

/** Moves the item at `from` to position `to`. */
export const moveItem = (list: YAMLSeq, from: number, to: number) => {
  if (to < 0 || to >= list.items.length || from === to) return;
  const spacing = list.items.map((item) => (item as Node).spaceBefore);
  const [moved] = list.items.splice(from, 1);
  list.items.splice(to, 0, moved);
  // Blank lines belong to positions, not to the items that move.
  list.items.forEach((item, position) => {
    (item as Node).spaceBefore = spacing[position];
  });
};

/**
 * Whether a new multi-line item of `list` gets a blank line before it, as
 * the YAML editor's Insert decides.
 */
export const separatesNewItemOf = (list: YAMLSeq) =>
  separatesNewItem(
    list.items.length,
    list.items.some((item, index) => index > 0 && (item as Node).spaceBefore),
  );

/** Removes the item at `index`; the next item takes over its blank line. */
export const removeItem = (list: YAMLSeq, index: number) => {
  const removed = list.items[index] as Node | undefined;
  if (!removed) return undefined;
  list.items.splice(index, 1);
  const next = list.items[index] as Node | undefined;
  if (index === 0 && next) next.spaceBefore = removed.spaceBefore;
  return removed;
};

/**
 * A new mapping for `list`: on one line like the mapping before it, or
 * like `flow` when the list has none; a multi-line one is separated by a
 * blank line when the list separates its items.
 */
export const newListMap = (list: YAMLSeq, flow: boolean) => {
  const map = new YAMLMap();
  const previous = [...list.items].reverse().find((item) => isMap(item));
  map.flow = previous ? previous.flow === true : flow;
  if (!map.flow) map.spaceBefore = separatesNewItemOf(list);
  return map;
};

/** Inserts `item` at `index`, or last without one. */
export const insertItem = (list: YAMLSeq, item: unknown, index?: number) => {
  if (index === undefined || index >= list.items.length) list.items.push(item);
  else list.items.splice(Math.max(0, index), 0, item);
};
