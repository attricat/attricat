const templateCodeLine = /^code: (\S+)$/m;

/** `code`, or `code_2`, `code_3`, … when `taken` already has it. */
export const unusedCode = (code: string, taken: ReadonlySet<string>) => {
  let candidate = code;
  for (let suffix = 2; taken.has(candidate); suffix += 1)
    candidate = `${code}_${suffix}`;
  return candidate;
};

/**
 * Renames a template's code to the first of `code`, `code_2`, `code_3`, …
 * that is not taken, so a new draft can be saved as is.
 */
export const withUnusedCode = (
  definition: string,
  takenCodes: ReadonlySet<string>,
) => {
  const base = definition.match(templateCodeLine)?.[1];
  if (!base) return definition;
  return definition.replace(
    templateCodeLine,
    `code: ${unusedCode(base, takenCodes)}`,
  );
};
