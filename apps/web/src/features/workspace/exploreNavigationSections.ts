/** Shortcuts grouped as the sidebar shows them. */
export type ExploreNavigationGroups<T> = {
  /** Shortcuts without a section, listed after the sections under "Shortcuts". */
  ungrouped: T[];
  /** Named sections in the order of their first shortcut. */
  sections: { name: string; items: T[] }[];
};

/**
 * Groups shortcuts by `section`: each section where its first shortcut
 * appears, and those without one apart, keeping the saved order within each.
 */
export const groupExploreNavigation = <T extends { section?: string }>(
  items: readonly T[],
): ExploreNavigationGroups<T> => {
  const ungrouped: T[] = [];
  const sections = new Map<string, T[]>();
  for (const item of items) {
    if (item.section === undefined) {
      ungrouped.push(item);
      continue;
    }
    const section = sections.get(item.section);
    if (section) section.push(item);
    else sections.set(item.section, [item]);
  }
  return {
    ungrouped,
    sections: [...sections].map(([name, sectionItems]) => ({
      name,
      items: sectionItems,
    })),
  };
};

/**
 * The Explorer search a shortcut opens: its blueprint, locked so the list
 * stays on it. Every link to a blueprint that has a shortcut uses it too.
 */
export const shortcutExploreSearch = (blueprintCode: string) => ({
  blueprint: blueprintCode,
  locked: true,
});
