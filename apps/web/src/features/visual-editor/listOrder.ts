/** `items` with the item at `from` moved to position `to`. */
export const moveItemTo = <T>(
  items: readonly T[],
  from: number,
  to: number,
) => {
  const next = [...items];
  const [moved] = next.splice(from, 1);
  next.splice(to, 0, moved);
  return next;
};

/** Joins a repeated key to its position in a list item's identity. */
const positionSeparator = '#';

/**
 * Identities for the items of a list, by their keys: a key the list holds
 * once is its item's identity, and a repeated one is told apart by its
 * position, so dragging and React keys stay unique.
 */
export const listItemIds = (keys: readonly string[]) => {
  const repeated = new Set(
    keys.filter((key, index) => keys.indexOf(key) !== index),
  );
  return keys.map((key, index) =>
    repeated.has(key) ? `${key}${positionSeparator}${index}` : key,
  );
};
