import { randomUuid } from '../../components/randomUuid';
import type { ExploreNavigationEntry } from './schemas';
import { groupExploreNavigation } from './exploreNavigationSections';

/** A shortcut with a key that survives changing its blueprint. */
export type NavigationRow = Omit<ExploreNavigationEntry, 'section'> & {
  rowKey: string;
};

/** A group of shortcuts being edited; `name` is `null` for ungrouped ones. */
export type NavigationDraftSection = {
  key: string;
  name: string | null;
  rows: NavigationRow[];
};

/** Keys the always-present group of shortcuts without a section. */
export const ungroupedSectionKey = 'ungrouped';

/** Why a section name cannot be saved, if it cannot. */
export const sectionNameProblems = {
  required: 'required',
  duplicate: 'duplicate',
} as const;
export type SectionNameProblem =
  (typeof sectionNameProblems)[keyof typeof sectionNameProblems];

/** The editable sections for saved entries, ungrouped shortcuts first. */
export const navigationDraftFromEntries = (
  entries: readonly ExploreNavigationEntry[],
): NavigationDraftSection[] => {
  // Saved shortcuts and section names are unique, which keys them until
  // edited.
  const row = ({
    blueprint_code,
    visible_to_role_codes,
  }: ExploreNavigationEntry): NavigationRow => ({
    blueprint_code,
    rowKey: blueprint_code,
    visible_to_role_codes,
  });
  const { ungrouped, sections } = groupExploreNavigation(entries);
  return [
    { key: ungroupedSectionKey, name: null, rows: ungrouped.map(row) },
    ...sections.map((section) => ({
      key: `section:${section.name}`,
      name: section.name,
      rows: section.items.map(row),
    })),
  ];
};

/** The entries to save; sections without shortcuts are left out. */
export const navigationDraftEntries = (
  sections: readonly NavigationDraftSection[],
): ExploreNavigationEntry[] =>
  sections.flatMap(({ name, rows }) =>
    rows.map(({ blueprint_code, visible_to_role_codes }) => ({
      blueprint_code,
      visible_to_role_codes,
      ...(name === null ? {} : { section: name.trim() }),
    })),
  );

/** Every row's key by section key, the shape dnd-kit's `move` rearranges. */
export const rowKeysBySection = (
  sections: readonly NavigationDraftSection[],
): Record<string, string[]> =>
  Object.fromEntries(
    sections.map(({ key, rows }) => [key, rows.map((row) => row.rowKey)]),
  );

/** The sections with their rows placed as `rowKeys` lists them. */
export const withRowKeysBySection = (
  sections: readonly NavigationDraftSection[],
  rowKeys: Record<string, string[]>,
): NavigationDraftSection[] => {
  const rows = new Map(
    sections.flatMap((section) =>
      section.rows.map((row) => [row.rowKey, row] as const),
    ),
  );
  return sections.map((section) => ({
    ...section,
    rows: (rowKeys[section.key] ?? []).flatMap((key) => {
      const row = rows.get(key);
      return row ? [row] : [];
    }),
  }));
};

/** Moves a row to the end of another section. */
export const moveRowToSection = (
  sections: readonly NavigationDraftSection[],
  rowKey: string,
  sectionKey: string,
): NavigationDraftSection[] => {
  const row = sections
    .flatMap((section) => section.rows)
    .find((candidate) => candidate.rowKey === rowKey);
  if (!row) return [...sections];
  return sections.map((section) => {
    const rows = section.rows.filter(
      (candidate) => candidate.rowKey !== rowKey,
    );
    return section.key === sectionKey
      ? { ...section, rows: [...rows, row] }
      : { ...section, rows };
  });
};

/** Removes a section and keeps its shortcuts at the end of the ungrouped ones. */
export const removeSection = (
  sections: readonly NavigationDraftSection[],
  sectionKey: string,
): NavigationDraftSection[] => {
  const removed = sections.find((section) => section.key === sectionKey);
  return sections
    .filter((section) => section.key !== sectionKey)
    .map((section) =>
      section.key === ungroupedSectionKey
        ? { ...section, rows: [...section.rows, ...(removed?.rows ?? [])] }
        : section,
    );
};

export const addSection = (
  sections: readonly NavigationDraftSection[],
): { key: string; sections: NavigationDraftSection[] } => {
  const key = randomUuid();
  return { key, sections: [...sections, { key, name: '', rows: [] }] };
};

/** What keeps each named section from being saved, by section key. */
export const sectionNameProblemsByKey = (
  sections: readonly NavigationDraftSection[],
): Map<string, SectionNameProblem> => {
  const problems = new Map<string, SectionNameProblem>();
  const seen = new Set<string>();
  for (const { key, name, rows } of sections) {
    // Empty sections are not saved, so their names do not matter.
    if (name === null || rows.length === 0) continue;
    const trimmed = name.trim();
    if (!trimmed) problems.set(key, sectionNameProblems.required);
    else if (seen.has(trimmed))
      problems.set(key, sectionNameProblems.duplicate);
    seen.add(trimmed);
  }
  return problems;
};
