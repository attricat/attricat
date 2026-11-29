import i18n from '../../i18n';
import type { TextRange, YamlOutline } from '../../components/yamlOutline';
import { yamlValue } from '../../components/yamlSyntax';
import {
  aliasKey,
  attributePathSeparator,
  attributesKey,
  codeKey,
  definitionKinds,
  fromKey,
  includesKey,
  versionKey,
  type DefinitionKind,
} from './constants';
import type { DefinitionFix } from './definitionDiagnostics';
import type { DefinitionReferences } from './definitionReferences';
import { lineEnd, lineStart } from './textLines';

export type IncludeHint = {
  fix?: DefinitionFix;
  message: string;
  range: TextRange;
};

type Include = {
  alias: string;
  code: string;
  range: TextRange;
  version: number;
};

const pinnedIncludes = (outline: YamlOutline): Include[] =>
  outline.entries.flatMap(({ path, value }) => {
    if (
      path.length !== 3 ||
      path[0] !== includesKey ||
      path[2] !== aliasKey ||
      typeof value !== 'string'
    )
      return [];
    const code = outline.valueAt([includesKey, path[1], codeKey]);
    const version = outline.entryAt([includesKey, path[1], versionKey]);
    if (
      typeof code !== 'string' ||
      typeof version?.value !== 'number' ||
      !version.valueRange
    )
      return [];
    return [
      { alias: value, code, range: version.valueRange, version: version.value },
    ];
  });

/**
 * Appends attribute items after the last one in a block `attributes` list,
 * indented like its first item. Undefined when there is no such list.
 */
const attributeInsertion = (outline: YamlOutline) => {
  const { text } = outline;
  const list = outline.collections.find(
    ({ kind, path }) =>
      kind === 'seq' && path.length === 1 && path[0] === attributesKey,
  );
  if (!list || list.flow) return undefined;
  const items = outline.entries.filter(
    ({ path }) => path.length > 2 && path[0] === attributesKey,
  );
  const first = items.find(({ path }) => path[1] === 0);
  if (!first) return undefined;
  const firstLine = lineStart(text, first.range.start);
  const dash = text.indexOf('-', firstLine);
  if (dash < 0 || dash > first.range.start) return undefined;
  const itemIndent = ' '.repeat(dash - firstLine);
  const keyIndent = ' '.repeat(first.range.start - firstLine);
  const last = Math.max(
    ...items.map(({ range, valueRange }) => valueRange?.end ?? range.end),
  );
  // A block scalar's range runs past its final line break.
  const content = text.slice(0, last).trimEnd().length;
  return {
    offset: lineEnd(text, content),
    item: (code: string, from: string) =>
      `\n${itemIndent}- ${codeKey}: ${yamlValue(code)}\n${keyIndent}${fromKey}: ${yamlValue(from)}`,
  };
};

/**
 * Hints at mixin attributes a blueprint includes but does not select.
 * A blueprint only gets the mixin attributes it names with `from`, so
 * pointing an include at a newer mixin revision does not add the
 * attributes that revision introduced.
 */
export const unselectedIncludeAttributes = async (
  kind: DefinitionKind,
  outline: YamlOutline,
  references: DefinitionReferences,
): Promise<IncludeHint[]> => {
  if (kind !== definitionKinds.blueprint) return [];
  const includes = pinnedIncludes(outline);
  if (includes.length === 0) return [];
  const attributeEntries = outline.entries.filter(
    ({ path }) => path.length === 3 && path[0] === attributesKey,
  );
  const selected = new Set(
    attributeEntries
      .filter(
        ({ path, value }) => path[2] === fromKey && typeof value === 'string',
      )
      .map(({ value }) => String(value)),
  );
  const declared = new Set(
    attributeEntries
      .filter(({ path }) => path[2] === codeKey)
      .map(({ value }) => String(value)),
  );
  const insertion = attributeInsertion(outline);
  const mixins = await Promise.all(
    includes.map((include) =>
      references.blueprintAttributes(include.code, include.version),
    ),
  );
  return includes.flatMap((include, index) => {
    const path = (code: string) =>
      `${include.alias}${attributePathSeparator}${code}`;
    const missing = mixins[index]
      .map(({ code }) => code)
      .filter((code) => !selected.has(path(code)));
    if (missing.length === 0) return [];
    // A code the blueprint already declares needs a new name, so only the
    // others can be added as they are.
    const addable = missing.filter((code) => !declared.has(code));
    const t = i18n.t.bind(i18n);
    return [
      {
        fix:
          insertion && addable.length > 0
            ? {
                edits: [
                  {
                    range: { end: insertion.offset, start: insertion.offset },
                    text: addable
                      .map((code) => insertion.item(code, path(code)))
                      .join(''),
                  },
                ],
                title: t('definitionEditor.fixes.selectIncludeAttributes', {
                  codes: addable.join(', '),
                }),
              }
            : undefined,
        message: t('definitionEditor.diagnostics.unselectedIncludeAttributes', {
          alias: include.alias,
          code: include.code,
          codes: missing.join(', '),
          count: missing.length,
          version: include.version,
        }),
        range: include.range,
      },
    ];
  });
};
