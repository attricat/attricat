import type { YamlCursor, YamlEntry, YamlPath } from './yamlOutline';
import {
  type Line,
  lineAt,
  previousLine,
  lineShape,
  isBlank,
  colonIndex,
} from './yamlLines';

/** The end of the word at `offset`, for replacing what is already typed. */
const wordEnd = (text: string, offset: number, pattern: RegExp) => {
  let end = offset;
  while (end < text.length && pattern.test(text[end]!)) end++;
  return end;
};

const keyCharacter = /[A-Za-z0-9_.:-]/;

const plainCharacter = /[^\s,\]}#]/;

const unquote = (key: string) => {
  const trimmed = key.trim();
  return /^(["']).*\1$/.test(trimmed) ? trimmed.slice(1, -1) : trimmed;
};

/** Finds what the cursor is about to enter, from the text around it. */
export class CursorFinder {
  constructor(
    private readonly text: string,
    private readonly offset: number,
    private readonly entries: YamlEntry[],
  ) {}

  /**
   * The entry whose key or item starts at this offset. A mapping item starts
   * where its first key does; the key is preferred.
   */
  private entryStartingAt(offset: number) {
    const starting = this.entries.filter(({ range }) => range.start === offset);
    return (
      starting.find(({ path }) => typeof path.at(-1) === 'string') ??
      starting[0]
    );
  }

  /**
   * The mapping that a key written at `column` on `line` belongs to: the
   * mapping of a key above it in the same column, or the `key:` or `- `
   * item that opens a block above it at a lower indentation.
   */
  private mappingAt(line: Line, column: number): YamlPath | undefined {
    for (
      let above = previousLine(this.text, line);
      above;
      above = previousLine(this.text, above)
    ) {
      if (isBlank(above.text)) continue;
      const sibling = this.entryStartingAt(above.start + column);
      if (sibling && typeof sibling.path.at(-1) === 'string')
        return sibling.path.slice(0, -1);
      const shape = lineShape(above.text);
      if (shape.content >= column) continue;
      const opener = this.entryStartingAt(above.start + shape.content);
      // `key:` with nothing after it, or an empty `- ` item, opens the block.
      return opener && opener.value === undefined ? opener.path : undefined;
    }
    return column === 0 ? [] : undefined;
  }

  /** The path of a new `- ` item whose dash is at column `dash`. */
  private itemAt(line: Line, dash: number): YamlPath | undefined {
    for (
      let above = previousLine(this.text, line);
      above;
      above = previousLine(this.text, above)
    ) {
      if (isBlank(above.text)) continue;
      const shape = lineShape(above.text);
      const dashIndex = shape.dashes.indexOf(dash);
      if (dashIndex >= 0) {
        // The previous item, a scalar or a mapping whose first key follows
        // the dash.
        const itemStart =
          above.start + (shape.dashes[dashIndex + 1] ?? shape.content);
        const previous = this.entries.find(
          ({ path, range }) =>
            range.start === itemStart && typeof path.at(-1) === 'number',
        );
        const firstKey = this.entryStartingAt(itemStart);
        const itemPath =
          previous?.path ??
          (firstKey && typeof firstKey.path.at(-2) === 'number'
            ? firstKey.path.slice(0, -1)
            : undefined);
        if (!itemPath) return undefined;
        return [...itemPath.slice(0, -1), (itemPath.at(-1) as number) + 1];
      }
      if (shape.content > dash) continue;
      // `key:` opening the sequence, above or level with its dashes.
      const opener = this.entryStartingAt(above.start + shape.content);
      return opener && opener.value === undefined
        ? [...opener.path, 0]
        : undefined;
    }
    return undefined;
  }

  find(): YamlCursor | undefined {
    const line = lineAt(this.text, this.offset);
    const column = this.offset - line.start;
    const shape = lineShape(line.text);
    if (column < shape.indent && line.text.trim()) return undefined;
    const before = line.text.slice(
      shape.content,
      Math.max(column, shape.content),
    );
    if (/(^|\s)#/.test(before.replace(/(["']).*?\1/g, ''))) return undefined;

    // A `-` needs its space before an item's content can follow it.
    if (shape.dashes.length && line.text[shape.content - 1] === '-')
      return undefined;
    const colon = colonIndex(line.text.slice(shape.content));
    const contentStart = line.start + shape.content;
    // The cursor is on the key, or where a new key goes.
    if (colon < 0 || column <= shape.content + colon) {
      const typed = line.text.slice(shape.content, column);
      if (colon < 0 && !/^[A-Za-z0-9_"'.:-]*$/.test(typed)) return undefined;
      const item = shape.dashes.length > 0;
      const mapping = this.keyMapping(line, shape, item);
      if (!mapping) return undefined;
      const quoted = /^["']/.test(typed);
      const start = contentStart + (quoted ? 1 : 0);
      return {
        inline: false,
        item: item && column >= shape.content,
        kind: 'key',
        mapping,
        range: {
          end: Math.max(
            wordEnd(this.text, this.offset, keyCharacter),
            this.offset,
          ),
          start: Math.min(start, this.offset),
        },
      };
    }

    const keyText = line.text.slice(shape.content, shape.content + colon);
    const keyEntry = this.entryStartingAt(contentStart);
    const keyPath =
      keyEntry?.path ??
      (() => {
        const mapping = this.keyMapping(line, shape, shape.dashes.length > 0);
        return mapping ? [...mapping, unquote(keyText)] : undefined;
      })();
    if (!keyPath) return undefined;
    const valueStart = line.start + shape.content + colon + 1;
    return this.valueCursor(keyPath, valueStart, line.end);
  }

  private keyMapping(
    line: Line,
    shape: ReturnType<typeof lineShape>,
    item: boolean,
  ) {
    const existing = this.entryStartingAt(line.start + shape.content);
    if (existing && typeof existing.path.at(-1) === 'string')
      return existing.path.slice(0, -1);
    if (!item) return this.mappingAt(line, shape.content);
    // `- ` alone, or a new item key: the item is a mapping of its sequence.
    const dash = shape.dashes.at(-1)!;
    if (existing && typeof existing.path.at(-1) === 'number')
      return existing.path;
    const nullItem = this.entries.find(
      ({ path, range }) =>
        typeof path.at(-1) === 'number' &&
        range.start >= line.start + dash &&
        range.start <= line.end,
    );
    return nullItem?.path ?? this.itemAt(line, dash);
  }

  /** The value context after `key:`, block or flow. */
  private valueCursor(
    keyPath: YamlPath,
    valueStart: number,
    lineEnd: number,
  ): YamlCursor | undefined {
    // A value needs the space after its key's colon.
    if (this.text[valueStart] !== ' ') return undefined;
    let position = valueStart;
    while (this.text[position] === ' ') position++;
    if (this.offset < position)
      return {
        flow: false,
        kind: 'value',
        path: keyPath,
        quoted: false,
        range: { end: this.offset, start: this.offset },
      };
    const opener = this.text[position];
    if (opener === '[' || opener === '{')
      return this.flowCursor(keyPath, position, lineEnd);
    return this.scalarCursor(keyPath, position, lineEnd);
  }

  private scalarCursor(
    path: YamlPath,
    start: number,
    lineEnd: number,
  ): YamlCursor | undefined {
    const quote = this.text[start];
    if (quote === '"' || quote === "'") {
      const close = this.text.indexOf(quote, start + 1);
      const end = close < 0 || close > lineEnd ? lineEnd : close;
      if (this.offset > end && close >= 0) return undefined;
      return {
        flow: false,
        kind: 'value',
        path,
        quoted: true,
        range: { end, start: start + 1 },
      };
    }
    if (quote === '|' || quote === '>') return undefined;
    const end = wordEnd(this.text, start, /[^\n#]/);
    const valueEnd = this.text.slice(start, end).trimEnd().length + start;
    if (this.offset > valueEnd && this.offset !== start) return undefined;
    return {
      flow: false,
      kind: 'value',
      path,
      quoted: false,
      range: { end: Math.max(valueEnd, this.offset), start },
    };
  }

  /** Walks a flow collection up to the cursor, tracking nesting. */
  private flowCursor(
    path: YamlPath,
    start: number,
    lineEnd: number,
  ): YamlCursor | undefined {
    type Frame = {
      kind: 'map' | 'seq';
      path: YamlPath;
      index: number;
      key?: string;
      /** Where the current element or key started. */
      elementStart: number;
      afterColon: boolean;
    };
    const stack: Frame[] = [];
    let position = start;
    const open = (kind: 'map' | 'seq', framePath: YamlPath) =>
      stack.push({
        afterColon: false,
        elementStart: position + 1,
        index: 0,
        kind,
        path: framePath,
      });
    const elementPath = (frame: Frame) =>
      frame.kind === 'seq'
        ? [...frame.path, frame.index]
        : [...frame.path, frame.key ?? ''];
    while (position < this.offset && position < lineEnd) {
      const character = this.text[position]!;
      const frame = stack.at(-1);
      if (character === '"' || character === "'") {
        const close = this.text.indexOf(character, position + 1);
        if (close < 0 || close >= this.offset) {
          if (!frame) return undefined;
          const end = close < 0 || close > lineEnd ? lineEnd : close;
          if (frame.kind === 'map' && !frame.afterColon)
            return {
              inline: true,
              item: false,
              kind: 'key',
              mapping: frame.path,
              range: { end, start: position + 1 },
            };
          return {
            flow: true,
            kind: 'value',
            path: elementPath(frame),
            quoted: true,
            range: { end, start: position + 1 },
          };
        }
        position = close + 1;
        continue;
      }
      if (character === '[' || character === '{') {
        const childPath = frame ? elementPath(frame) : path;
        open(character === '[' ? 'seq' : 'map', childPath);
      } else if (character === ']' || character === '}') {
        stack.pop();
        if (!stack.length) return undefined;
      } else if (frame && character === ',') {
        frame.index++;
        frame.key = undefined;
        frame.afterColon = false;
        frame.elementStart = position + 1;
      } else if (
        frame?.kind === 'map' &&
        !frame.afterColon &&
        character === ':'
      ) {
        frame.key = unquote(this.text.slice(frame.elementStart, position));
        frame.afterColon = true;
        frame.elementStart = position + 1;
      }
      position++;
    }
    const frame = stack.at(-1);
    if (!frame) return undefined;
    let elementStart = frame.elementStart;
    while (this.text[elementStart] === ' ') elementStart++;
    const end = Math.max(
      wordEnd(this.text, this.offset, plainCharacter),
      this.offset,
    );
    const range = { end, start: Math.min(elementStart, this.offset) };
    if (frame.kind === 'map' && !frame.afterColon)
      return {
        inline: true,
        item: false,
        kind: 'key',
        mapping: frame.path,
        range,
      };
    return {
      flow: true,
      kind: 'value',
      path: elementPath(frame),
      quoted: false,
      range,
    };
  }
}
