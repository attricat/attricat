import { arrayMove, move } from '@dnd-kit/helpers';
import type { DragEndEvent } from '@dnd-kit/react';
import { isSortable } from '@dnd-kit/react/sortable';

/**
 * The order a sortable list has after a drop; `ids` itself when nothing
 * moved. When the pointer rests before letting go, the drag can end over no
 * target, and `move` then ignores it although the list already shows the item
 * in its new place. The item's own index still says where that is.
 */
export const droppedOrder = (ids: string[], event: DragEndEvent) => {
  const { source, target } = event.operation;
  if (event.canceled) return ids;
  const from = ids.indexOf(String(source?.id));
  const order =
    !target && isSortable(source) && from >= 0
      ? arrayMove(ids, from, source.index)
      : move(ids, event);
  return order.some((id, index) => id !== ids[index]) ? order : ids;
};
