import { describe, expect, it } from 'vitest';
import {
  moveRowToSection,
  navigationDraftEntries,
  navigationDraftFromEntries,
  removeSection,
  rowKeysBySection,
  sectionNameProblemsByKey,
  sectionNameProblems,
  ungroupedSectionKey,
  withRowKeysBySection,
} from './navigationDraft';

const saved = [
  { blueprint_code: 'order', section: 'Sales', visible_to_role_codes: [] },
  { blueprint_code: 'product', visible_to_role_codes: ['reader'] },
  { blueprint_code: 'invoice', section: 'Sales', visible_to_role_codes: [] },
];

describe('navigation draft', () => {
  it('round-trips saved entries with ungrouped shortcuts first', () => {
    const sections = navigationDraftFromEntries(saved);
    expect(sections.map((section) => section.name)).toEqual([null, 'Sales']);
    expect(navigationDraftEntries(sections)).toEqual([
      { blueprint_code: 'product', visible_to_role_codes: ['reader'] },
      { blueprint_code: 'order', section: 'Sales', visible_to_role_codes: [] },
      {
        blueprint_code: 'invoice',
        section: 'Sales',
        visible_to_role_codes: [],
      },
    ]);
  });

  it('moves shortcuts between sections and drops empty sections', () => {
    const sections = navigationDraftFromEntries(saved);
    const sales = sections[1].key;
    const moved = moveRowToSection(
      moveRowToSection(sections, 'order', ungroupedSectionKey),
      'invoice',
      ungroupedSectionKey,
    );
    expect(moved[1].rows).toEqual([]);
    expect(
      navigationDraftEntries(moved).map((entry) => entry.blueprint_code),
    ).toEqual(['product', 'order', 'invoice']);
    expect(
      navigationDraftEntries(moveRowToSection(sections, 'product', sales)),
    ).toEqual([
      { blueprint_code: 'order', section: 'Sales', visible_to_role_codes: [] },
      {
        blueprint_code: 'invoice',
        section: 'Sales',
        visible_to_role_codes: [],
      },
      {
        blueprint_code: 'product',
        section: 'Sales',
        visible_to_role_codes: ['reader'],
      },
    ]);
  });

  it('rearranges rows from dragged row keys', () => {
    const sections = navigationDraftFromEntries(saved);
    const keys = rowKeysBySection(sections);
    const sales = sections[1].key;
    expect(
      withRowKeysBySection(sections, {
        [ungroupedSectionKey]: [],
        [sales]: ['invoice', 'product', ...keys[sales].slice(0, 1)],
      }).map((section) => section.rows.map((row) => row.rowKey)),
    ).toEqual([[], ['invoice', 'product', 'order']]);
  });

  it('keeps the shortcuts of a removed section', () => {
    const sections = navigationDraftFromEntries(saved);
    const remaining = removeSection(sections, sections[1].key);
    expect(remaining).toHaveLength(1);
    expect(remaining[0].rows.map((row) => row.rowKey)).toEqual([
      'product',
      'order',
      'invoice',
    ]);
  });

  it('reports missing and duplicate names of sections with shortcuts', () => {
    const sections = navigationDraftFromEntries(saved);
    const row = sections[1].rows[0];
    const problems = sectionNameProblemsByKey([
      ...sections,
      { key: 'blank', name: ' ', rows: [row] },
      { key: 'copy', name: 'Sales ', rows: [row] },
      { key: 'empty', name: '', rows: [] },
    ]);
    expect([...problems]).toEqual([
      ['blank', sectionNameProblems.required],
      ['copy', sectionNameProblems.duplicate],
    ]);
  });
});
