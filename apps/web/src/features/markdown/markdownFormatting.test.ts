import { EditorSelection, EditorState } from '@codemirror/state';
import { describe, expect, it } from 'vitest';
import { markdownFormats, type MarkdownFormat } from './markdownFormats';
import { continueMarkdownList, formatMarkdown } from './markdownFormatting';

/** Applies a format to `doc`, selected between the `|` marks. */
const format = (marked: string, name: MarkdownFormat) => {
  const anchor = marked.indexOf('|');
  const rest = marked.slice(anchor + 1);
  const second = rest.indexOf('|');
  const doc = marked.slice(0, anchor) + rest.replace('|', '');
  const state = EditorState.create({
    doc,
    selection: EditorSelection.single(
      anchor,
      second < 0 ? anchor : anchor + second,
    ),
  });
  const next = state.update(formatMarkdown(state, name)).state;
  const { from, to } = next.selection.main;
  const text = next.doc.toString();
  return from === to
    ? `${text.slice(0, from)}|${text.slice(from)}`
    : `${text.slice(0, from)}|${text.slice(from, to)}|${text.slice(to)}`;
};

describe('formatMarkdown', () => {
  it('wraps the selection and unwraps it again', () => {
    expect(format('a |dry| cloth', markdownFormats.bold)).toBe(
      'a **|dry|** cloth',
    );
    expect(format('a **|dry|** cloth', markdownFormats.bold)).toBe(
      'a |dry| cloth',
    );
    expect(format('a |**dry**| cloth', markdownFormats.bold)).toBe(
      'a |dry| cloth',
    );
    expect(format('|dry|', markdownFormats.italic)).toBe('_|dry|_');
    expect(format('|dry|', markdownFormats.code)).toBe('`|dry|`');
  });

  it('opens an empty pair at the cursor', () => {
    expect(format('a |', markdownFormats.bold)).toBe('a **|**');
    expect(format('a **|**', markdownFormats.bold)).toBe('a |');
  });

  it('prefixes every selected line and removes the prefixes again', () => {
    expect(format('|one\ntwo|', markdownFormats.bulletList)).toBe(
      '- |one\n- two|',
    );
    expect(format('- |one\n- two|', markdownFormats.bulletList)).toBe(
      '|one\ntwo|',
    );
    expect(format('|one\ntwo|', markdownFormats.orderedList)).toBe(
      '1. |one\n2. two|',
    );
    expect(format('on|e', markdownFormats.quote)).toBe('> on|e');
    expect(format('on|e', markdownFormats.heading)).toBe('## on|e');
    expect(format('# on|e', markdownFormats.heading)).toBe('on|e');
  });

  it('finishes a partly formatted selection and keeps indentation', () => {
    expect(format('|- one\ntwo|', markdownFormats.bulletList)).toBe(
      '|- one\n- two|',
    );
    expect(format('- one\n  tw|o', markdownFormats.bulletList)).toBe(
      '- one\n  - tw|o',
    );
  });

  it('links the selection, or a selected address', () => {
    expect(format('see |docs|', markdownFormats.link)).toBe(
      'see [docs](|url|)',
    );
    expect(format('see |', markdownFormats.link)).toBe('see [](|url|)');
    expect(format('|https://example.com/a|', markdownFormats.link)).toBe(
      '[|](https://example.com/a)',
    );
  });
});

/** Presses Enter at the end of `doc`. */
const enter = (doc: string) => {
  const state = EditorState.create({
    doc,
    selection: EditorSelection.cursor(doc.length),
  });
  const edit = continueMarkdownList(state);
  return edit && state.update(edit).state.doc.toString();
};

describe('continueMarkdownList', () => {
  it('starts the next item or quote line', () => {
    expect(enter('- one')).toBe('- one\n- ');
    expect(enter('  * one')).toBe('  * one\n  * ');
    expect(enter('9. nine')).toBe('9. nine\n10. ');
    expect(enter('> said')).toBe('> said\n> ');
  });

  it('ends the list on an empty item', () => {
    expect(enter('- one\n- ')).toBe('- one\n');
    expect(enter('1. ')).toBe('');
  });

  it('leaves other lines to the usual line break', () => {
    expect(enter('plain')).toBeUndefined();
    expect(enter('-dash')).toBeUndefined();
  });
});
