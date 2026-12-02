import { randomUuid } from '../../components/randomUuid';
import type {
  ExploreNavigationConfiguration,
  ExploreNavigationEntry,
} from './schemas';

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

/**
 * Keys the always-present group of shortcuts without a section. dnd-kit
 * needs it apart from every row key, and saved rows are keyed by blueprint
 * code, so it contains a character codes cannot.
 */
export const ungroupedSectionKey = 'ungrouped:';

/** Why a section cannot be saved, if it cannot. */
export const sectionProblems = {
  required: 'required',
  duplicate: 'duplicate',
} as const;
export type SectionProblem =
  (typeof sectionProblems)[keyof typeof sectionProblems];

/**
 * The editable sections for saved navigation: each declared section in order,
 * empty ones included, then the ungrouped shortcuts, as the sidebar shows
 * them.
 */
export const navigationDraftFromConfiguration = ({
  explore_navigation,
  sections,
}: ExploreNavigationConfiguration): NavigationDraftSection[] => {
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
  const inSection = (name: string | undefined) =>
    explore_navigation.filter((entry) => entry.section === name).map(row);
  return [
    ...sections.map((name) => ({
      key: `section:${name}`,
      name,
      rows: inSection(name),
    })),
    { key: ungroupedSectionKey, name: null, rows: inSection(undefined) },
  ];
};

/** The named sections in order and the ungrouped shortcuts that follow them. */
export const splitDraftSections = (
  sections: readonly NavigationDraftSection[],
): { named: NavigationDraftSection[]; ungrouped: NavigationDraftSection } => {
  const ungrouped = sections.find(
    (section) => section.key === ungroupedSectionKey,
  ) ?? { key: ungroupedSectionKey, name: null, rows: [] };
  return {
    named: sections.filter((section) => section.key !== ungroupedSectionKey),
    ungrouped,
  };
};

/** The navigation to save, with every section in its current order. */
export const navigationDraftConfiguration = (
  sections: readonly NavigationDraftSection[],
): ExploreNavigationConfiguration => ({
  explore_navigation: sections.flatMap(({ name, rows }) =>
    rows.map(({ blueprint_code, visible_to_role_codes }) => ({
      blueprint_code,
      visible_to_role_codes,
      ...(name === null ? {} : { section: name.trim() }),
    })),
  ),
  sections: sections.flatMap(({ name }) =>
    name === null ? [] : [name.trim()],
  ),
});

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

/** A copy of `items` with the items at `index` and `target` exchanged. */
export const swapped = <T>(
  items: readonly T[],
  index: number,
  target: number,
) => {
  const next = [...items];
  [next[index], next[target]] = [next[target], next[index]];
  return next;
};

/**
 * Moves a row one place up (`-1`) or down (`1`). From a section's first or
 * last row it moves into the neighbouring section, to its end when moving up
 * and its start when moving down, so the arrows alone can place a shortcut
 * in any section.
 */
export const moveRow = (
  sections: readonly NavigationDraftSection[],
  rowKey: string,
  direction: -1 | 1,
): NavigationDraftSection[] => {
  const from = sections.findIndex((section) =>
    section.rows.some((row) => row.rowKey === rowKey),
  );
  if (from < 0) return [...sections];
  const { rows } = sections[from];
  const index = rows.findIndex((row) => row.rowKey === rowKey);
  const target = index + direction;
  if (target >= 0 && target < rows.length) {
    const next = swapped(rows, index, target);
    return sections.map((section, at) =>
      at === from ? { ...section, rows: next } : section,
    );
  }
  const to = from + direction;
  if (to < 0 || to >= sections.length) return [...sections];
  const row = rows[index];
  return sections.map((section, at) => {
    if (at === from)
      return { ...section, rows: rows.filter((other) => other !== row) };
    if (at === to)
      return {
        ...section,
        rows: direction < 0 ? [...section.rows, row] : [row, ...section.rows],
      };
    return section;
  });
};

/** Whether `moveRow` can move the row: not before the first shortcut or after the last. */
export const canMoveRow = (
  sections: readonly NavigationDraftSection[],
  sectionIndex: number,
  index: number,
  direction: -1 | 1,
) =>
  direction < 0
    ? sectionIndex > 0 || index > 0
    : sectionIndex < sections.length - 1 ||
      index < sections[sectionIndex].rows.length - 1;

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
  const { named, ungrouped } = splitDraftSections(sections);
  // A new section goes after the others, still above the ungrouped shortcuts.
  return {
    key,
    sections: [...named, { key, name: '', rows: [] }, ungrouped],
  };
};

/** What keeps each named section from being saved, by section key. */
export const sectionProblemsByKey = (
  sections: readonly NavigationDraftSection[],
): Map<string, SectionProblem> => {
  const problems = new Map<string, SectionProblem>();
  const seen = new Set<string>();
  for (const { key, name } of sections) {
    if (name === null) continue;
    const trimmed = name.trim();
    if (!trimmed) problems.set(key, sectionProblems.required);
    else if (seen.has(trimmed)) problems.set(key, sectionProblems.duplicate);
    if (trimmed) seen.add(trimmed);
  }
  return problems;
};

/** What dnd-kit drags: a shortcut, or a whole named section. */
export const dragTypes = { shortcut: 'shortcut', section: 'section' } as const;

/**
 * A named section's sortable ID. Its key already names the zone its
 * shortcuts drop into, and dnd-kit needs every ID to be unique.
 */
export const sortableSectionId = (key: string) => `sortable-section:${key}`;
