import {
  EditorSelection,
  type EditorState,
  type TransactionSpec,
} from '@codemirror/state';
import { markdownFormats, type MarkdownFormat } from './markdownFormats';

/** Markers that wrap the selected text. */
const inlineMarkers = {
  [markdownFormats.bold]: '**',
  [markdownFormats.italic]: '_',
  [markdownFormats.code]: '`',
} as const;

/** What starts a line of each block format, after its indentation. */
const linePatterns = {
  [markdownFormats.heading]: /^#{1,6}\s+/,
  [markdownFormats.bulletList]: /^[-*+]\s+/,
  [markdownFormats.orderedList]: /^\d+[.)]\s+/,
  [markdownFormats.quote]: /^>\s?/,
} as const;

type LineFormat = keyof typeof linePatterns;

/** Headings start one level below the page's own title. */
const headingPrefix = '## ';

const linePrefix = (format: LineFormat, index: number) => {
  if (format === markdownFormats.heading) return headingPrefix;
  if (format === markdownFormats.bulletList) return '- ';
  if (format === markdownFormats.orderedList) return `${index + 1}. `;
  return '> ';
};

/** Stands for the address in a new link, selected so typing replaces it. */
export const linkPlaceholder = 'url';

const webAddress = /^https?:\/\/\S+$/;

/** Wraps each selection in `marker`, or unwraps one that already is. */
const toggleInline = (state: EditorState, marker: string) =>
  state.changeByRange(({ from, to }) => {
    const size = marker.length;
    if (
      from >= size &&
      state.sliceDoc(from - size, from) === marker &&
      state.sliceDoc(to, to + size) === marker
    )
      return {
        changes: [
          { from: from - size, to: from },
          { from: to, to: to + size },
        ],
        range: EditorSelection.range(from - size, to - size),
      };
    const selected = state.sliceDoc(from, to);
    if (
      selected.length >= size * 2 &&
      selected.startsWith(marker) &&
      selected.endsWith(marker)
    )
      return {
        changes: [
          { from, to: from + size },
          { from: to - size, to },
        ],
        range: EditorSelection.range(from, to - size * 2),
      };
    return {
      changes: [
        { from, insert: marker },
        { from: to, insert: marker },
      ],
      range: EditorSelection.range(from + size, to + size),
    };
  });

/**
 * Starts every selected line with the format's prefix, or removes it when
 * they all have it. Indentation stays, so a nested list item stays nested.
 */
const toggleLines = (state: EditorState, format: LineFormat) =>
  state.changeByRange((range) => {
    const pattern = linePatterns[format];
    const lines = [];
    for (let position = range.from; position <= range.to;) {
      const line = state.doc.lineAt(position);
      const indent = /^\s*/.exec(line.text)?.[0].length ?? 0;
      const existing = pattern.exec(line.text.slice(indent))?.[0];
      lines.push({ from: line.from + indent, existing });
      position = line.to + 1;
    }
    const formatted = lines.every(({ existing }) => existing !== undefined);
    const changes = state.changes(
      lines.map(({ from, existing }, index) => ({
        from,
        to: from + (existing?.length ?? 0),
        insert: formatted ? '' : linePrefix(format, index),
      })),
    );
    return {
      changes,
      range: EditorSelection.range(
        changes.mapPos(range.anchor, 1),
        changes.mapPos(range.head, 1),
      ),
    };
  });

/**
 * Turns the selection into a link's text and selects its address; a selected
 * web address becomes the address instead, leaving the text to type.
 */
const insertLink = (state: EditorState) =>
  state.changeByRange(({ from, to }) => {
    const selected = state.sliceDoc(from, to);
    if (webAddress.test(selected))
      return {
        changes: { from, to, insert: `[](${selected})` },
        range: EditorSelection.cursor(from + 1),
      };
    const address = from + selected.length + '[]('.length;
    return {
      changes: { from, to, insert: `[${selected}](${linkPlaceholder})` },
      range: EditorSelection.range(address, address + linkPlaceholder.length),
    };
  });

/** The edit that applies `format` to the selection, or takes it off again. */
export const formatMarkdown = (
  state: EditorState,
  format: MarkdownFormat,
): TransactionSpec => ({
  ...(format === markdownFormats.link
    ? insertLink(state)
    : format in inlineMarkers
      ? toggleInline(state, inlineMarkers[format as keyof typeof inlineMarkers])
      : toggleLines(state, format as LineFormat)),
  scrollIntoView: true,
  userEvent: 'input',
});

/** A list item or quote line: indentation, marker, then the text. */
const continuedLine = /^(\s*)(?:([-*+])|(\d+)([.)])|(>))(\s+|$)/;

/**
 * What Enter does at the end of a list item or quote line: starts the next
 * one, numbered on, or ends the list when the item is still empty. Undefined
 * anywhere else, where Enter breaks the line as usual.
 */
export const continueMarkdownList = (
  state: EditorState,
): TransactionSpec | undefined => {
  const { main } = state.selection;
  const line = state.doc.lineAt(main.head);
  const match = continuedLine.exec(line.text);
  if (!main.empty || main.head !== line.to || !match) return undefined;
  const [prefix, indent, bullet, number, delimiter, quote, space] = match;
  if (prefix.length === line.length)
    return {
      changes: { from: line.from, to: line.to },
      scrollIntoView: true,
      userEvent: 'delete',
    };
  const marker = bullet ?? quote ?? `${Number(number) + 1}${delimiter}`;
  const insert = `${state.lineBreak}${indent}${marker}${space}`;
  return {
    changes: { from: main.head, insert },
    selection: EditorSelection.cursor(main.head + insert.length),
    scrollIntoView: true,
    userEvent: 'input',
  };
};
