import i18n from '../../i18n';
import {
  rangeContains,
  type TextRange,
  type YamlOutline,
} from '../../components/yamlOutline';
import { yamlString } from '../../components/yamlSyntax';
import {
  aliasKey,
  attributePathSeparator,
  attributesKey,
  codeKey,
  codePattern,
  includesKey,
  type DefinitionKind,
} from './constants';
import {
  referenceAt,
  referenceDeclaration,
  referenceValues,
} from './definitionReferenceTargets';

/** An attribute code or include alias that the definition declares. */
export type DeclaredName = {
  /** Where the name is declared, without quotes. */
  declaration: TextRange;
  name: string;
  /** The table that declares it: `attributes` or `includes`. */
  table: string;
};

const quotes = new Set(['"', "'"]);

/** The leading `length` characters of a scalar, skipping an opening quote. */
const nameRange = (text: string, range: TextRange, length: number) => {
  const start = range.start + (quotes.has(text[range.start]) ? 1 : 0);
  return { end: start + length, start };
};

/** Tables whose items declare a name, and the key that holds it. */
const declaringKeys: Record<string, string> = {
  [attributesKey]: codeKey,
  [includesKey]: aliasKey,
};

const declarationAt = (
  text: string,
  outline: YamlOutline,
  offset: number,
): DeclaredName | undefined => {
  const entry = outline.entries.find(
    ({ path, value, valueRange }) =>
      path.length === 3 &&
      declaringKeys[String(path[0])] === path[2] &&
      typeof value === 'string' &&
      valueRange !== undefined &&
      rangeContains(valueRange, offset),
  );
  if (!entry?.valueRange || typeof entry.value !== 'string') return undefined;
  return {
    declaration: nameRange(text, entry.valueRange, entry.value.length),
    name: entry.value,
    table: String(entry.path[0]),
  };
};

/**
 * The declared name at `offset`: on its declaration, or on the first
 * segment of a reference to it, such as `category` in `category.name`.
 */
export const declaredNameAt = (
  kind: DefinitionKind,
  text: string,
  outline: YamlOutline,
  offset: number,
): DeclaredName | undefined => {
  const declared = declarationAt(text, outline, offset);
  if (declared) return declared;
  const target = referenceAt(kind, outline, offset);
  const declaration = target && referenceDeclaration(outline, target);
  if (!target || !declaration) return undefined;
  const [name] = target.value.split(attributePathSeparator);
  if (!rangeContains(nameRange(text, target.range, name.length), offset))
    return undefined;
  return declarationAt(text, outline, declaration.start);
};

/** Where `declared` is declared and every reference to it. */
export const nameUsages = (
  kind: DefinitionKind,
  text: string,
  outline: YamlOutline,
  { declaration, name }: DeclaredName,
): TextRange[] => [
  declaration,
  ...referenceValues(kind, outline).flatMap((target) => {
    const declared = referenceDeclaration(outline, target);
    return declared &&
      nameRange(text, declared, name.length).start === declaration.start
      ? [nameRange(text, target.range, name.length)]
      : [];
  }),
];

/**
 * What to write at a name's `range` to rename it to `name`: in quotes where
 * the name is a whole unquoted value that YAML would not read as text.
 */
export const renamedText = (
  outline: YamlOutline,
  range: TextRange,
  name: string,
) => {
  const isWholeScalar = outline.entries.some((entry) =>
    [entry.range, entry.valueRange].some(
      (scalar) => scalar?.start === range.start && scalar.end === range.end,
    ),
  );
  return isWholeScalar ? yamlString(name) : name;
};

const validCode = new RegExp(codePattern);

/** Why `code` is not a valid code, if it is not. */
export const invalidCodeProblem = (code: string) =>
  validCode.test(code)
    ? undefined
    : i18n.t('definitionEditor.diagnostics.invalidCode');

/**
 * Why `name` cannot replace `declared`, if it cannot. Taking a name another
 * attribute or include declares would merge their references.
 */
export const renameProblem = (
  outline: YamlOutline,
  declared: DeclaredName,
  name: string,
) => {
  const invalid = invalidCodeProblem(name);
  if (invalid) return invalid;
  const taken =
    name !== declared.name &&
    outline.entries.some(
      ({ path, value }) =>
        path.length === 3 &&
        declaringKeys[String(path[0])] === path[2] &&
        value === name,
    );
  return taken
    ? i18n.t('definitionEditor.diagnostics.nameTaken', { name })
    : undefined;
};
