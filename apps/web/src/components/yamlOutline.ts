/**
 * A tolerant YAML outline for editor features. It never throws: incomplete
 * input, which is the normal state while typing, yields a best-effort outline
 * of keys and values with their source ranges, plus the cursor's context.
 * Exact parsing and syntax errors come from `parseStrictYaml`.
 */
import {
  isMap,
  isScalar,
  isSeq,
  parseDocument,
  type Node,
  type Pair,
} from 'yaml';
import { CursorFinder } from './yamlCursor';
import { definitionYamlOptions } from './yamlSyntax';
import { lineAt, lineShape, colonIndex } from './yamlLines';

export type YamlPath = (string | number)[];

export type TextRange = { start: number; end: number };

export const rangeContains = (range: TextRange, offset: number) =>
  offset >= range.start && offset <= range.end;

type YamlScalar = string | number | boolean;

export type YamlEntry = {
  path: YamlPath;
  /** The key, or the element itself for sequence items. */
  range: TextRange;
  value?: YamlScalar;
  /** The scalar value as written, including any quotes. */
  valueRange?: TextRange;
};

/** A mapping or sequence and where its content sits in the text. */
export type YamlCollection = {
  /** Whether it is written in flow style, `[…]` or `{…}`. */
  flow: boolean;
  kind: 'map' | 'seq';
  path: YamlPath;
  range: TextRange;
};

export type YamlCursor =
  | {
      kind: 'key';
      /** Inside a flow mapping, where keys are separated by commas. */
      inline: boolean;
      /** Right after a `- `, so the key starts a new sequence item. */
      item: boolean;
      /** The mapping that receives the key. */
      mapping: YamlPath;
      range: TextRange;
    }
  | {
      /** Inside a flow collection, where commas and brackets need quotes. */
      flow: boolean;
      kind: 'value';
      path: YamlPath;
      quoted: boolean;
      range: TextRange;
    };

export type YamlOutline = {
  collections: YamlCollection[];
  /** The text the outline was scanned from. */
  text: string;
  cursor?: YamlCursor;
  entries: YamlEntry[];
  /** Direct child keys already present in a mapping. */
  keysIn: (mapping: YamlPath) => Set<string>;
  /** The entry at exactly this path. */
  entryAt: (path: YamlPath) => YamlEntry | undefined;
  /** Source range for a path, falling back to its nearest ancestor. */
  rangeOf: (path: YamlPath) => TextRange | undefined;
  valueAt: (path: YamlPath) => YamlScalar | undefined;
  /** The scalar items of the sequence at this path, in order. */
  valuesAt: (path: YamlPath) => YamlScalar[];
};

/** A path as a string, for keying maps and sets by path. */
export const pathKey = (path: YamlPath) => JSON.stringify(path);

const toRange = (range: [number, number, number] | null | undefined) =>
  range ? { end: range[1], start: range[0] } : undefined;

const scalarValue = (node: unknown): YamlScalar | undefined => {
  if (!isScalar(node)) return undefined;
  const { value } = node;
  return typeof value === 'string' ||
    typeof value === 'number' ||
    typeof value === 'boolean'
    ? value
    : undefined;
};

const keyName = (pair: Pair) => {
  const key = isScalar(pair.key) ? pair.key.value : pair.key;
  return key === null || key === undefined ? undefined : String(key);
};

/** Walks the document's nodes, recording each key, item, and collection. */
const collect = (
  text: string,
  node: unknown,
  path: YamlPath,
  entries: YamlEntry[],
  collections: YamlCollection[],
) => {
  if (isMap(node)) {
    const range = toRange(node.range);
    if (range)
      collections.push({ flow: Boolean(node.flow), kind: 'map', path, range });
    for (const pair of node.items) {
      const name = keyName(pair);
      const keyRange = isScalar(pair.key) ? toRange(pair.key.range) : undefined;
      if (name === undefined || !keyRange) continue;
      const childPath = [...path, name];
      const value = scalarValue(pair.value);
      const valueRange =
        value === undefined
          ? undefined
          : toRange((pair.value as Node | null)?.range);
      entries.push({ path: childPath, range: keyRange, value, valueRange });
      collect(text, pair.value, childPath, entries, collections);
    }
  } else if (isSeq(node)) {
    const range = toRange(node.range);
    if (range)
      collections.push({ flow: Boolean(node.flow), kind: 'seq', path, range });
    node.items.forEach((item, index) => {
      const childPath = [...path, index];
      const itemRange = toRange((item as Node | null)?.range);
      if (itemRange) {
        const value = scalarValue(item);
        // A block item is located by its first line, as a key is by its name.
        const firstLineEnd = lineAt(text, itemRange.start).end;
        entries.push({
          path: childPath,
          range:
            value === undefined
              ? { ...itemRange, end: Math.min(itemRange.end, firstLineEnd) }
              : itemRange,
          value,
          valueRange: value === undefined ? undefined : itemRange,
        });
      }
      collect(text, item, childPath, entries, collections);
    });
  }
};

/**
 * The text with the cursor line's value blanked, so that an unclosed quote or
 * bracket being typed there does not swallow the lines after it. Offsets are
 * unchanged.
 */
const withoutCursorValue = (text: string, cursor: number | undefined) => {
  if (cursor === undefined) return text;
  const line = lineAt(text, cursor);
  const shape = lineShape(line.text);
  const colon = colonIndex(line.text.slice(shape.content));
  if (colon < 0) return text;
  const valueStart = line.start + shape.content + colon + 1;
  return (
    text.slice(0, valueStart) +
    ' '.repeat(line.end - valueStart) +
    text.slice(line.end)
  );
};

/** The document, reparsed without the cursor's value when that helps. */
const parseOutline = (text: string, cursor: number | undefined) => {
  const options = { ...definitionYamlOptions, uniqueKeys: false };
  const document = parseDocument(text, options);
  if (!document.errors.length || cursor === undefined) return document;
  const recovered = parseDocument(withoutCursorValue(text, cursor), options);
  return recovered.errors.length < document.errors.length
    ? recovered
    : document;
};

export const scanYaml = (text: string, cursor?: number): YamlOutline => {
  const entries: YamlEntry[] = [];
  const collections: YamlCollection[] = [];
  try {
    collect(
      text,
      parseOutline(text, cursor).contents,
      [],
      entries,
      collections,
    );
  } catch {
    // The outline stays empty for input the parser cannot represent.
    entries.length = collections.length = 0;
  }
  const byPath = new Map(entries.map((entry) => [pathKey(entry.path), entry]));
  const keys = new Map<string, Set<string>>();
  const items = new Map<string, YamlEntry[]>();
  for (const entry of entries) {
    const { path } = entry;
    const last = path.at(-1);
    if (typeof last === 'number') {
      const sequence = pathKey(path.slice(0, -1));
      if (!items.has(sequence)) items.set(sequence, []);
      items.get(sequence)!.push(entry);
    }
    if (typeof last !== 'string') continue;
    const parent = pathKey(path.slice(0, -1));
    if (!keys.has(parent)) keys.set(parent, new Set());
    keys.get(parent)!.add(last);
  }
  return {
    collections,
    cursor:
      cursor === undefined
        ? undefined
        : new CursorFinder(text, cursor, entries).find(),
    entries,
    entryAt: (path) => byPath.get(pathKey(path)),
    keysIn: (mapping) => keys.get(pathKey(mapping)) ?? new Set(),
    rangeOf: (path) => {
      for (let length = path.length; length > 0; length--) {
        const entry = byPath.get(pathKey(path.slice(0, length)));
        if (entry) return entry.range;
      }
      return undefined;
    },
    text,
    valueAt: (path) => byPath.get(pathKey(path))?.value,
    valuesAt: (path) =>
      (items.get(pathKey(path)) ?? []).flatMap((entry) =>
        entry.value === undefined ? [] : [entry.value],
      ),
  };
};
