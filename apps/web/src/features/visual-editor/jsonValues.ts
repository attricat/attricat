/** Readers of values parsed from a definition, which may hold anything. */

/** `value` when it is text. */
export const text = (value: unknown) =>
  typeof value === 'string' ? value : undefined;

/** The texts of the list `value`; none when it is not a list. */
export const strings = (value: unknown) =>
  Array.isArray(value)
    ? value.filter((item): item is string => typeof item === 'string')
    : [];
