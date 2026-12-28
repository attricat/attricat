// @vitest-environment jsdom
import { Sortable } from '@dnd-kit/dom/sortable';
import type { DragEndEvent } from '@dnd-kit/react';
import { expect, it } from 'vitest';
import { droppedOrder } from './droppedOrder';

const ids = ['name', 'notes', 'seats'];

/** The end of a drag that has already shown `seats` at `index`. */
const drop = (
  index: number,
  { canceled = false, onItself = false } = {},
): DragEndEvent => {
  const sortable = new Sortable({ id: 'seats', index: 2 }, undefined);
  sortable.index = index;
  return {
    canceled,
    operation: {
      canceled,
      source: sortable.draggable,
      target: onItself ? sortable.droppable : null,
    },
    preventDefault: () => {},
  } as unknown as DragEndEvent;
};

it('takes the place the list shows, with or without a drop target', () => {
  const moved = ['seats', 'name', 'notes'];
  expect(droppedOrder(ids, drop(0, { onItself: true }))).toEqual(moved);
  expect(droppedOrder(ids, drop(0))).toEqual(moved);
});

it('returns the same list when nothing moved', () => {
  expect(droppedOrder(ids, drop(2))).toBe(ids);
  expect(droppedOrder(ids, drop(2, { onItself: true }))).toBe(ids);
  expect(droppedOrder(ids, drop(0, { canceled: true }))).toBe(ids);
});
