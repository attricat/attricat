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
