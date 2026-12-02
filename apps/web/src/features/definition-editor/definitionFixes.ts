import i18n from '../../i18n';
import {
  choicesOf,
  primaryType,
  unwrapSchema,
  type SchemaNode,
} from './definitionSchema';
import {
  type TextRange,
  type YamlOutline,
  type YamlPath,
} from '../../components/yamlOutline';
import { yamlKey, yamlValue } from '../../components/yamlSyntax';
import { lineEnd, lineStart } from './textLines';

/** A text change that resolves a diagnostic, offered as a quick fix. */
export type DefinitionFix = {
  edits: { range: TextRange; text: string }[];
  title: string;
};

/** Keys this far apart or closer are offered as likely typos. */
const maxSuggestionDistance = 2;

const distance = (left: string, right: string) => {
  const previous = Array.from(
    { length: right.length + 1 },
    (_, index) => index,
  );
  for (let row = 1; row <= left.length; row++) {
    let diagonal = previous[0];
    previous[0] = row;
    for (let column = 1; column <= right.length; column++) {
      const above = previous[column];
      previous[column] = Math.min(
        previous[column] + 1,
        previous[column - 1] + 1,
        diagonal + (left[row - 1] === right[column - 1] ? 0 : 1),
      );
      diagonal = above;
    }
  }
  return previous[right.length];
};

export const closestKey = (key: string, candidates: string[]) => {
  let best: string | undefined;
  let bestDistance = maxSuggestionDistance + 1;
  for (const candidate of candidates) {
    const candidateDistance = distance(key, candidate);
    if (candidateDistance < bestDistance) {
      best = candidate;
      bestDistance = candidateDistance;
    }
  }
  return best;
};

/** What would resolve an error, located in the text once it is known. */
type FixIntent =
  | { kind: 'renameKey'; to: string }
  | { kind: 'insertKey'; key: string; node: SchemaNode }
  | { kind: 'replaceValue'; choices: unknown[] };

export type Located = { fix?: FixIntent; message: string; path: YamlPath };

/** A plain starting value for an inserted key, or none for tables. */
const startingValue = (root: SchemaNode, property: SchemaNode) => {
  const node = unwrapSchema(root, property);
  if (node.const !== undefined) return node.const;
  if (node.default !== undefined && node.default !== null) return node.default;
  const choices = choicesOf(node);
  if (choices) return primaryType(node) === 'boolean' ? false : choices[0];
  switch (primaryType(node)) {
    case 'string':
      return '';
    case 'boolean':
      return false;
    case 'integer':
    case 'number':
      return 0;
    case 'array': {
      const items = node.items && unwrapSchema(root, node.items);
      return items && primaryType(items) === 'object' ? undefined : [];
    }
    default:
      return undefined;
  }
};

const isSingleLine = (text: string, { start, end }: TextRange) =>
  !text.slice(start, end).includes('\n');

/**
 * Where a new key of `mapping` goes: before the first root key for the root
 * mapping, or after a block mapping's first single-line `key: value`, at its
 * indentation. Flow mappings and mappings without one get no insertion point.
 */
const keyInsertion = (
  outline: YamlOutline,
  text: string,
  mapping: YamlPath,
) => {
  const children = outline.entries.filter(
    ({ path }) =>
      path.length === mapping.length + 1 &&
      typeof path.at(-1) === 'string' &&
      mapping.every((segment, index) => path[index] === segment),
  );
  if (!mapping.length) {
    const first = children.sort(
      (left, right) => left.range.start - right.range.start,
    )[0];
    const offset = first ? lineStart(text, first.range.start) : text.length;
    return { offset, line: (body: string) => `${body}\n` };
  }
  const collection = outline.collections.find(
    ({ kind, path }) =>
      kind === 'map' &&
      path.length === mapping.length &&
      mapping.every((segment, index) => path[index] === segment),
  );
  if (!collection || collection.flow) return undefined;
  const anchor = children.find(
    ({ valueRange }) => valueRange && isSingleLine(text, valueRange),
  );
  if (!anchor) return undefined;
  const indent = ' '.repeat(
    anchor.range.start - lineStart(text, anchor.range.start),
  );
  return {
    offset: lineEnd(text, anchor.range.start),
    line: (body: string) => `\n${indent}${body}`,
  };
};

export const resolveFix = (
  root: SchemaNode,
  outline: YamlOutline,
  text: string,
  { fix, path }: Located,
): DefinitionFix | undefined => {
  const t = i18n.t.bind(i18n);
  switch (fix?.kind) {
    case 'renameKey': {
      const located = outline.entryAt(path);
      if (!located) return undefined;
      return {
        edits: [{ range: located.range, text: yamlKey(fix.to) }],
        title: t('definitionEditor.fixes.renameKey', { key: fix.to }),
      };
    }
    case 'insertKey': {
      const value = startingValue(root, fix.node);
      const insertion = keyInsertion(outline, text, path);
      if (value === undefined || !insertion) return undefined;
      const body = `${yamlKey(fix.key)}: ${yamlValue(value)}`;
      return {
        edits: [
          {
            range: { end: insertion.offset, start: insertion.offset },
            text: insertion.line(body),
          },
        ],
        title: t('definitionEditor.fixes.insertKey', { key: fix.key }),
      };
    }
    case 'replaceValue': {
      const entry = outline.entryAt(path);
      if (!entry?.valueRange || entry.value === undefined) return undefined;
      const choices = fix.choices.filter(
        (choice) => typeof choice !== 'object' && choice !== entry.value,
      );
      const choice =
        choices.length === 1
          ? choices[0]
          : closestKey(String(entry.value), choices.map(String));
      if (choice === undefined) return undefined;
      const value =
        choices.find((candidate) => String(candidate) === String(choice)) ??
        choice;
      return {
        edits: [{ range: entry.valueRange, text: yamlValue(value) }],
        title: t('definitionEditor.fixes.replaceValue', {
          value: yamlValue(value),
        }),
      };
    }
    default:
      return undefined;
  }
};
