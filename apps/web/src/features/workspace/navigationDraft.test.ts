import { describe, expect, it } from 'vitest';
import {
  moveRowToSection,
  navigationDraftConfiguration,
  navigationDraftFromConfiguration,
  removeSection,
  rowKeysBySection,
  sectionProblemsByKey,
  sectionProblems,
  ungroupedSectionKey,
  withRowKeysBySection,
} from './navigationDraft';

const saved = {
  explore_navigation: [
    { blueprint_code: 'order', section: 'Sales', visible_to_role_codes: [] },
    { blueprint_code: 'product', visible_to_role_codes: ['reader'] },
    { blueprint_code: 'invoice', section: 'Sales', visible_to_role_codes: [] },
  ],
  sections: ['Sales', 'Empty'],
};

describe('navigation draft', () => {
  it('round-trips saved navigation with ungrouped shortcuts first', () => {
    const sections = navigationDraftFromConfiguration(saved);
    expect(sections.map((section) => section.name)).toEqual([
      null,
      'Sales',
      'Empty',
    ]);
    expect(navigationDraftConfiguration(sections).sections).toEqual([
      'Sales',
      'Empty',
    ]);
    expect(navigationDraftConfiguration(sections).explore_navigation).toEqual([
      { blueprint_code: 'product', visible_to_role_codes: ['reader'] },
      { blueprint_code: 'order', section: 'Sales', visible_to_role_codes: [] },
      {
        blueprint_code: 'invoice',
        section: 'Sales',
        visible_to_role_codes: [],
      },
    ]);
  });

  it('moves shortcuts between sections and keeps emptied sections', () => {
    const sections = navigationDraftFromConfiguration(saved);
    const sales = sections[1].key;
    const moved = moveRowToSection(
      moveRowToSection(sections, 'order', ungroupedSectionKey),
      'invoice',
      ungroupedSectionKey,
    );
    expect(moved[1].rows).toEqual([]);
    expect(navigationDraftConfiguration(moved)).toEqual({
      explore_navigation: [
        { blueprint_code: 'product', visible_to_role_codes: ['reader'] },
        { blueprint_code: 'order', visible_to_role_codes: [] },
        { blueprint_code: 'invoice', visible_to_role_codes: [] },
      ],
      sections: ['Sales', 'Empty'],
    });
    expect(
      navigationDraftConfiguration(moveRowToSection(sections, 'product', sales))
        .explore_navigation,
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
    const sections = navigationDraftFromConfiguration(saved);
    const keys = rowKeysBySection(sections);
    const sales = sections[1].key;
    expect(
      withRowKeysBySection(sections, {
        [ungroupedSectionKey]: [],
        [sales]: ['invoice', 'product', ...keys[sales].slice(0, 1)],
      }).map((section) => section.rows.map((row) => row.rowKey)),
    ).toEqual([[], ['invoice', 'product', 'order'], []]);
  });

  it('keeps the shortcuts of a removed section', () => {
    const sections = navigationDraftFromConfiguration(saved);
    const remaining = removeSection(sections, sections[1].key);
    expect(remaining).toHaveLength(2);
    expect(remaining[0].rows.map((row) => row.rowKey)).toEqual([
      'product',
      'order',
      'invoice',
    ]);
  });

  it('reports missing and duplicate section names', () => {
    const sections = navigationDraftFromConfiguration(saved);
    const row = sections[1].rows[0];
    const problems = sectionProblemsByKey([
      ...sections,
      { key: 'blank', name: ' ', rows: [row] },
      { key: 'copy', name: 'Sales ', rows: [row] },
      { key: 'empty', name: '', rows: [] },
    ]);
    expect([...problems]).toEqual([
      ['blank', sectionProblems.required],
      ['copy', sectionProblems.duplicate],
      ['empty', sectionProblems.required],
    ]);
  });
});
