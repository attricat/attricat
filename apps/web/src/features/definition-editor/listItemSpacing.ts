/** Two items set a list's style; with fewer there is none to follow. */
const itemsThatSetStyle = 2;

/**
 * Whether a new multi-line item of a block list gets a blank line before it,
 * given how many items the list has and whether they are separated by blank
 * lines. A list follows its own style once it has one; otherwise, as in the
 * templates, items are separated.
 */
export const separatesNewItem = (itemCount: number, separated: boolean) =>
  itemCount > 0 && (itemCount < itemsThatSetStyle || separated);
