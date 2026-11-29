import { describe, expect, it, vi } from 'vitest';
import '../../i18n';
import { scanYaml } from '../../components/yamlOutline';
import { definitionKinds } from './constants';
import type { DefinitionReferences } from './definitionReferences';
import { unselectedIncludeAttributes } from './unselectedIncludeAttributes';

const references: DefinitionReferences = {
  blueprintAttributes: vi.fn(async (code: string, version?: number) =>
    code === 'catalog_item' && version === 2
      ? ['name', 'code', 'photo', 'datasheet'].map((attribute) => ({
          code: attribute,
          valueType: 'string',
        }))
      : [],
  ),
  blueprints: vi.fn(async () => []),
  contexts: vi.fn(async () => []),
  roles: vi.fn(async () => []),
};

const sheet = (extra = '') => `format_version: 1
code: sheet
name: Sheet
kind: record
includes:
  - alias: catalog
    code: catalog_item
    version: 2
attributes:
  - code: name
    from: catalog.name
  - code: code
    from: catalog.code
    description: |
      The supplier's code
${extra}views:
  dropdown_option:
    type: dropdown_option
    fields: [name]
`;

const hints = (text: string) =>
  unselectedIncludeAttributes(
    definitionKinds.blueprint,
    scanYaml(text),
    references,
  );

const applyFix = (
  text: string,
  {
    edits,
  }: { edits: { range: { start: number; end: number }; text: string }[] },
) =>
  edits.reduceRight(
    (result, edit) =>
      result.slice(0, edit.range.start) +
      edit.text +
      result.slice(edit.range.end),
    text,
  );

describe('unselected include attributes', () => {
  it('points at the include version and names what is not selected', async () => {
    const text = sheet();
    const [hint, ...rest] = await hints(text);
    expect(rest).toEqual([]);
    expect(text.slice(hint.range.start, hint.range.end)).toBe('2');
    expect(hint.message).toBe(
      'Mixin catalog_item version 2 has 2 attributes this blueprint does not select: photo, datasheet. A blueprint only gets the mixin attributes it selects with “from: catalog.…”.',
    );
    expect(hint.fix?.title).toBe('Select photo, datasheet');
  });

  it('adds the missing attributes after the last one', async () => {
    const text = sheet();
    const [hint] = await hints(text);
    const fixed = applyFix(text, hint.fix!);
    expect(fixed).toContain(`  - code: code
    from: catalog.code
    description: |
      The supplier's code
  - code: photo
    from: catalog.photo
  - code: datasheet
    from: catalog.datasheet
views:`);
    expect(await hints(fixed)).toEqual([]);
  });

  it('leaves out of the fix codes the blueprint already declares', async () => {
    const [hint] = await hints(
      sheet(`  - code: photo
    value_type: file
`),
    );
    expect(hint.message).toContain('photo, datasheet');
    expect(hint.fix?.title).toBe('Select datasheet');
  });

  it('says nothing when every mixin attribute is selected', async () => {
    expect(
      await hints(
        sheet(`  - code: photo
    from: catalog.photo
  - code: datasheet
    from: catalog.datasheet
`),
      ),
    ).toEqual([]);
  });

  it('only applies to blueprints', async () => {
    expect(
      await unselectedIncludeAttributes(
        definitionKinds.rule,
        scanYaml(sheet()),
        references,
      ),
    ).toEqual([]);
  });
});
