import { CST, Lexer, parseDocument, type Document } from 'yaml';

/**
 * How edited documents are printed: never fold long lines, so a JSON Schema
 * one-liner or a long label stays on its line, and quote with single quotes
 * as the blueprint documentation does.
 */
const printOptions = {
  flowCollectionPadding: true,
  lineWidth: 0,
  singleQuote: true,
} as const;

/** Larger changed regions are replaced whole instead of diffed line by line. */
const maxDiffCells = 1_000_000;

const normalized = (line: string) => line.replace(/\s+/g, '');

type FlowPadding = { map: boolean; seq: boolean };

/**
 * Calls `visit` with each bracket of a flow collection in `text`, and its
 * index. Brackets in scalars and comments are text and are left out.
 */
const flowBrackets = (
  text: string,
  visit: (bracket: string, index: number) => void,
) => {
  let index = 0;
  let scalar = false;
  for (const token of new Lexer().lex(text)) {
    // Control tokens stand for nothing in the text; one announces a scalar.
    if (
      token === CST.DOCUMENT ||
      token === CST.FLOW_END ||
      token === CST.SCALAR
    ) {
      scalar = token === CST.SCALAR;
      continue;
    }
    if (!scalar && ['[', ']', '{', '}'].includes(token)) visit(token, index);
    scalar = false;
    index += token.length;
  }
};

/**
 * Whether the author pads flow sequences and mappings, as in `[ a, b ]`,
 * judged by most of the brackets that open one.
 */
const flowPadding = (text: string): FlowPadding => {
  const votes = { map: 0, seq: 0 };
  flowBrackets(text, (bracket, index) => {
    const next = text[index + 1];
    if ((bracket !== '[' && bracket !== '{') || next === undefined) return;
    if (next === ']' || next === '}' || next === '\n') return;
    const vote = next === ' ' ? 1 : -1;
    if (bracket === '[') votes.seq += vote;
    else votes.map += vote;
  });
  return { map: votes.map > 0, seq: votes.seq > 0 };
};

/**
 * Pads or unpads the flow brackets of the `printed` document to match
 * `padding`. The printer always pads, as `[ a ]` and `{ a: b }`.
 */
const withFlowPadding = (printed: string, padding: FlowPadding) => {
  let result = '';
  let kept = 0;
  const removeSpace = (index: number) => {
    // Two brackets around one space both name it.
    if (printed[index] !== ' ' || index < kept) return;
    result += printed.slice(kept, index);
    kept = index + 1;
  };
  flowBrackets(printed, (bracket, index) => {
    const padded =
      bracket === '[' || bracket === ']' ? padding.seq : padding.map;
    if (padded) return;
    if (bracket === '[' || bracket === '{') removeSpace(index + 1);
    // Several spaces, or one that starts the line, are indentation.
    else if (/\S/.test(printed[index - 2])) removeSpace(index - 1);
  });
  return result + printed.slice(kept);
};

const isBlank = (line: string) => normalized(line) === '';

/**
 * For each line of `printed`, the line of `original` it reprints, or
 * `undefined` for a blank line only the printing has. The printer may drop
 * or add blank lines, such as one before a comment; any other difference
 * beyond spacing returns `undefined`.
 */
const alignPrinting = (original: string[], printed: string[]) => {
  const lineOf: (number | undefined)[] = [];
  let line = 0;
  for (const printedLine of printed) {
    while (
      line < original.length &&
      isBlank(original[line]) &&
      !isBlank(printedLine)
    )
      line += 1;
    if (
      line < original.length &&
      normalized(original[line]) === normalized(printedLine)
    ) {
      lineOf.push(line);
      line += 1;
    } else if (isBlank(printedLine)) lineOf.push(undefined);
    else return undefined;
  }
  return original.slice(line).every(isBlank) ? lineOf : undefined;
};

type Hunk = { end: number; lines: string[]; start: number };

/**
 * The line ranges of `before` that `after` replaces, from a longest common
 * subsequence of their lines. Both come from the same printer, so most
 * lines match and the changed ranges stay small.
 */
const lineHunks = (before: string[], after: string[]): Hunk[] => {
  let prefix = 0;
  while (
    prefix < before.length &&
    prefix < after.length &&
    before[prefix] === after[prefix]
  )
    prefix += 1;
  let suffix = 0;
  while (
    suffix < before.length - prefix &&
    suffix < after.length - prefix &&
    before[before.length - 1 - suffix] === after[after.length - 1 - suffix]
  )
    suffix += 1;
  const left = before.slice(prefix, before.length - suffix);
  const right = after.slice(prefix, after.length - suffix);
  if (left.length === 0 && right.length === 0) return [];
  if (left.length * right.length > maxDiffCells)
    return [{ end: prefix + left.length, lines: right, start: prefix }];

  // lengths[i][j]: the common subsequence length of left[i..] and right[j..].
  const width = right.length + 1;
  const lengths = new Uint32Array((left.length + 1) * width);
  for (let i = left.length - 1; i >= 0; i -= 1)
    for (let j = right.length - 1; j >= 0; j -= 1)
      lengths[i * width + j] =
        left[i] === right[j]
          ? lengths[(i + 1) * width + j + 1] + 1
          : Math.max(lengths[(i + 1) * width + j], lengths[i * width + j + 1]);

  const hunks: Hunk[] = [];
  let open: Hunk | undefined;
  let i = 0;
  let j = 0;
  const close = () => {
    if (open) hunks.push(open);
    open = undefined;
  };
  while (i < left.length || j < right.length) {
    if (i < left.length && j < right.length && left[i] === right[j]) {
      close();
      i += 1;
      j += 1;
      continue;
    }
    open ??= { end: prefix + i, lines: [], start: prefix + i };
    if (
      j < right.length &&
      (i === left.length ||
        lengths[i * width + j + 1] >= lengths[(i + 1) * width + j])
    ) {
      open.lines.push(right[j]);
      j += 1;
    } else {
      i += 1;
      open.end = prefix + i;
    }
  }
  close();
  return hunks;
};

/**
 * Applies `edit` to the YAML document `text` and returns the new text,
 * keeping the author's formatting on every line the edit does not change.
 *
 * The `yaml` library keeps comments and most styles, but reprints some
 * details, such as spacing inside flow collections. So the edit is printed
 * twice, before and after, and only the lines that differ between those two
 * printings replace the matching lines of `text`. When the printer changed
 * more than spacing and blank lines, the printed document is returned as is.
 *
 * Throws when `text` is not valid YAML.
 */
export const editYaml = (
  text: string,
  edit: (document: Document.Parsed) => void,
): string => {
  // The YAML 1.2 core schema reads `yes` and `on` as strings, like the API.
  const document = parseDocument(text, { merge: false, version: '1.2' });
  if (document.errors.length > 0) throw document.errors[0];
  const printedBefore = document.toString(printOptions);
  edit(document);
  const printedAfter = document.toString(printOptions);
  if (printedBefore === printedAfter) return text;

  const original = text.split('\n');
  const padding = flowPadding(text);
  const before = withFlowPadding(printedBefore, padding).split('\n');
  const after = withFlowPadding(printedAfter, padding).split('\n');
  const lineOf = alignPrinting(original, before);
  if (!lineOf) return printedAfter;

  const result = [...original];
  for (const { end, lines, start } of lineHunks(before, after).reverse()) {
    const replaced = lineOf
      .slice(start, end)
      .filter((line): line is number => line !== undefined);
    // An insertion goes right after the line it follows in the printing, so
    // a blank line the author kept below that line stays below the new ones.
    const previous = lineOf
      .slice(0, start)
      .filter((line): line is number => line !== undefined)
      .at(-1);
    const from = replaced[0] ?? (previous === undefined ? 0 : previous + 1);
    const to = replaced.length > 0 ? replaced.at(-1)! + 1 : from;
    result.splice(from, to - from, ...lines);
  }
  return result.join('\n');
};
