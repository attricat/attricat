import { describe, expect, it } from 'vitest';
import {
  addSection,
  canMoveRow,
  moveRow,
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
  it('round-trips saved navigation with ungrouped shortcuts last', () => {
    const sections = navigationDraftFromConfiguration(saved);
    expect(sections.map((section) => section.name)).toEqual([
      'Sales',
      'Empty',
      null,
    ]);
    expect(navigationDraftConfiguration(sections).sections).toEqual([
      'Sales',
      'Empty',
    ]);
    expect(navigationDraftConfiguration(sections).explore_navigation).toEqual([
      { blueprint_code: 'order', section: 'Sales', visible_to_role_codes: [] },
      {
        blueprint_code: 'invoice',
        section: 'Sales',
        visible_to_role_codes: [],
      },
      { blueprint_code: 'product', visible_to_role_codes: ['reader'] },
    ]);
  });

  it('moves shortcuts one place, across section boundaries, and keeps emptied sections', () => {
    const sections = navigationDraftFromConfiguration(saved);
    const codes = (draft: typeof sections) =>
      draft.map((section) => section.rows.map((row) => row.blueprint_code));
    expect(codes(sections)).toEqual([['order', 'invoice'], [], ['product']]);
    // Within a section, rows swap.
    expect(codes(moveRow(sections, 'invoice', -1))).toEqual([
      ['invoice', 'order'],
      [],
      ['product'],
    ]);
    // Past a section's edge, a row joins the neighbour: at its end going up,
    // at its start going down, and into an empty section.
    expect(codes(moveRow(sections, 'invoice', 1))).toEqual([
      ['order'],
      ['invoice'],
      ['product'],
    ]);
    expect(codes(moveRow(sections, 'product', -1))).toEqual([
      ['order', 'invoice'],
      ['product'],
      [],
    ]);
    const emptied = moveRow(moveRow(sections, 'invoice', 1), 'order', 1);
    expect(codes(emptied)).toEqual([[], ['order', 'invoice'], ['product']]);
    expect(navigationDraftConfiguration(emptied).sections).toEqual([
      'Sales',
      'Empty',
    ]);
    // Nothing moves before the first shortcut or after the last.
    expect(codes(moveRow(sections, 'order', -1))).toEqual(codes(sections));
    expect(codes(moveRow(emptied, 'product', 1))).toEqual(codes(emptied));
    expect(canMoveRow(sections, 0, 0, -1)).toBe(false);
    expect(canMoveRow(sections, 0, 0, 1)).toBe(true);
    expect(canMoveRow(emptied, 2, 0, 1)).toBe(false);
    expect(canMoveRow(emptied, 1, 0, -1)).toBe(true);
  });

  it('rearranges rows from dragged row keys', () => {
    const sections = navigationDraftFromConfiguration(saved);
    const keys = rowKeysBySection(sections);
    const sales = sections[0].key;
    expect(
      withRowKeysBySection(sections, {
        [ungroupedSectionKey]: [],
        [sales]: ['invoice', ...keys[ungroupedSectionKey], 'order'],
      }).map((section) => section.rows.map((row) => row.rowKey)),
    ).toEqual([['invoice', 'product', 'order'], [], []]);
  });

  it('keeps the shortcuts of a removed section', () => {
    const sections = navigationDraftFromConfiguration(saved);
    const remaining = removeSection(sections, sections[0].key);
    expect(remaining.map((section) => section.name)).toEqual(['Empty', null]);
    expect(remaining[1].rows.map((row) => row.rowKey)).toEqual([
      'product',
      'order',
      'invoice',
    ]);
  });

  it('adds a section after the others, above the ungrouped shortcuts', () => {
    const added = addSection(navigationDraftFromConfiguration(saved));
    expect(added.sections.map((section) => section.name)).toEqual([
      'Sales',
      'Empty',
      '',
      null,
    ]);
    expect(added.sections[2].key).toBe(added.key);
  });

  it('keys sections apart from rows, even for a blueprint coded ungrouped', () => {
    const sections = navigationDraftFromConfiguration({
      explore_navigation: [
        { blueprint_code: 'ungrouped', visible_to_role_codes: [] },
      ],
      sections: [],
    });
    expect(sections.map((section) => section.key)).not.toContain(
      sections[0].rows[0].rowKey,
    );
  });

  it('reports missing and duplicate section names', () => {
    const sections = navigationDraftFromConfiguration(saved);
    const row = sections[0].rows[0];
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
