import { defaultKeymap, history, historyKeymap } from '@codemirror/commands';
import {
  defineLanguageFacet,
  HighlightStyle,
  Language,
  syntaxHighlighting,
} from '@codemirror/language';
import { Annotation, Compartment, EditorState } from '@codemirror/state';
import { EditorView, keymap } from '@codemirror/view';
import { tags } from '@lezer/highlight';
import { GFM, parser } from '@lezer/markdown';
import { Box } from '@mui/material';
import {
  useEffectEvent,
  useImperativeHandle,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type FocusEventHandler,
  type Ref,
  type RefObject,
} from 'react';
import { monoFontFamily } from '../../app/theme';
import {
  markdownEditorMinRows,
  markdownFormats,
  type MarkdownFormat,
} from './markdownFormats';
import { continueMarkdownList, formatMarkdown } from './markdownFormatting';

export type MarkdownSourceHandle = {
  focus: () => void;
  /** Applies a format to the selection and returns focus to the text. */
  format: (format: MarkdownFormat) => void;
};

export type MarkdownSourceEditorProps = {
  ref?: Ref<MarkdownSourceHandle>;
  value: string;
  disabled: boolean;
  onChange: (value: string) => void;
  /** The field's input classes, so the text sits as in any other field. */
  className?: string;
  labelId: string;
  describedBy?: string;
  invalid: boolean;
  required: boolean;
  onFocus?: FocusEventHandler<HTMLElement>;
  onBlur?: FocusEventHandler<HTMLElement>;
  /**
   * The textarea shown while this editor loads. The editor continues from its
   * focus and selection, so typing carries on across the swap.
   */
  takeOver: RefObject<HTMLTextAreaElement | null>;
  /** Called once the editor is in place and the textarea can go. */
  onReady: () => void;
};

const formatShortcuts = {
  [markdownFormats.bold]: 'Mod-b',
  [markdownFormats.italic]: 'Mod-i',
} as const;

/** Class names for Markdown syntax, styled from the theme below. */
const syntaxClasses = {
  heading: 'markdown-heading',
  strong: 'markdown-strong',
  emphasis: 'markdown-emphasis',
  strikethrough: 'markdown-strikethrough',
  link: 'markdown-link',
  code: 'markdown-code',
  quote: 'markdown-quote',
  mark: 'markdown-mark',
} as const;

// GitHub-flavored Markdown from the parser alone: the full CodeMirror
// Markdown package also loads HTML, CSS and JavaScript parsers for embedded
// code, which more than doubles this chunk.
const markdownLanguage = new Language(
  defineLanguageFacet(),
  parser.configure(GFM),
  [],
  'markdown',
);

const syntaxHighlight = HighlightStyle.define([
  { tag: tags.heading, class: syntaxClasses.heading },
  { tag: tags.strong, class: syntaxClasses.strong },
  { tag: tags.emphasis, class: syntaxClasses.emphasis },
  { tag: tags.strikethrough, class: syntaxClasses.strikethrough },
  { tag: [tags.link, tags.url], class: syntaxClasses.link },
  { tag: tags.monospace, class: syntaxClasses.code },
  { tag: tags.quote, class: syntaxClasses.quote },
  { tag: tags.processingInstruction, class: syntaxClasses.mark },
]);

// The editor sits inside the field's outline and takes its type from it;
// CodeMirror's own rules name `.cm-editor`, so these do too.
const sourceStyles = {
  cursor: 'text',
  '& .cm-editor.cm-focused': { outline: 'none' },
  '& .cm-editor .cm-scroller': {
    fontFamily: 'inherit',
    lineHeight: 'inherit',
  },
  '& .cm-editor .cm-content': {
    caretColor: 'currentcolor',
    minHeight: `${markdownEditorMinRows}lh`,
    p: 0,
  },
  '& .cm-editor .cm-line': { p: 0 },
  [`& .${syntaxClasses.heading}, & .${syntaxClasses.strong}`]: {
    fontWeight: 'fontWeightBold',
  },
  [`& .${syntaxClasses.emphasis}`]: { fontStyle: 'italic' },
  [`& .${syntaxClasses.strikethrough}`]: { textDecoration: 'line-through' },
  [`& .${syntaxClasses.link}`]: { color: 'primary.main' },
  [`& .${syntaxClasses.code}`]: { fontFamily: monoFontFamily },
  [`& .${syntaxClasses.quote}, & .${syntaxClasses.mark}`]: {
    color: 'text.secondary',
  },
} as const;

/** Marks a change that sets the text from outside, which is not reported. */
const external = Annotation.define<boolean>();

/**
 * The Markdown source with its syntax styled: CodeMirror, loaded on first use
 * through `useMarkdownSourceEditor`. The text is kept exactly as typed. Tab
 * leaves the field, as in a textarea.
 */
export const MarkdownSourceEditor = ({
  ref,
  value,
  disabled,
  onChange,
  className,
  labelId,
  describedBy,
  invalid,
  required,
  onFocus,
  onBlur,
  takeOver,
  onReady,
}: MarkdownSourceEditorProps) => {
  const host = useRef<HTMLDivElement>(null);
  const view = useRef<EditorView>(undefined);
  // A render can carry text older than what was typed since. Values the
  // editor reported come back as echoes and must not replace newer text.
  const sent = useRef<string[]>([]);
  const [settings] = useState(() => new Compartment());
  const initialValue = useEffectEvent(() => value);
  const report = useEffectEvent((next: string) => {
    sent.current.push(next);
    onChange(next);
  });
  const ready = useEffectEvent(onReady);

  useLayoutEffect(() => {
    const parent = host.current;
    if (!parent) return;
    const fallback = takeOver.current;
    const focused = fallback !== null && document.activeElement === fallback;
    const doc = initialValue();
    const editor = new EditorView({
      parent,
      state: EditorState.create({
        doc,
        // Continue after the existing text, as when clicking below it.
        selection: focused
          ? {
              anchor: Math.min(fallback.selectionStart, doc.length),
              head: Math.min(fallback.selectionEnd, doc.length),
            }
          : { anchor: doc.length },
        extensions: [
          settings.of([]),
          history(),
          keymap.of([
            ...Object.entries(formatShortcuts).map(([format, key]) => ({
              key,
              run: (target: EditorView) => {
                target.dispatch(
                  formatMarkdown(target.state, format as MarkdownFormat),
                );
                return true;
              },
            })),
            {
              key: 'Enter',
              run: (target: EditorView) => {
                const edit = continueMarkdownList(target.state);
                if (edit) target.dispatch(edit);
                return edit !== undefined;
              },
            },
            ...historyKeymap,
            ...defaultKeymap,
          ]),
          markdownLanguage,
          syntaxHighlighting(syntaxHighlight),
          EditorView.lineWrapping,
          EditorView.updateListener.of((update) => {
            if (
              update.docChanged &&
              !update.transactions.some((transaction) =>
                transaction.annotation(external),
              )
            )
              report(update.state.doc.toString());
          }),
        ],
      }),
    });
    view.current = editor;
    if (focused) editor.focus();
    ready();
    return () => {
      view.current = undefined;
      editor.destroy();
    };
  }, [settings, takeOver]);

  const configuration = useMemo(
    () => [
      EditorView.editable.of(!disabled),
      EditorState.readOnly.of(disabled),
      EditorView.contentAttributes.of({
        'aria-labelledby': labelId,
        'aria-invalid': String(invalid),
        'aria-required': String(required),
        'aria-disabled': String(disabled),
        ...(describedBy ? { 'aria-describedby': describedBy } : {}),
      }),
    ],
    [describedBy, disabled, invalid, labelId, required],
  );
  useLayoutEffect(() => {
    view.current?.dispatch({ effects: settings.reconfigure(configuration) });
  }, [configuration, settings]);

  useLayoutEffect(() => {
    const editor = view.current;
    if (!editor) return;
    const echoed = sent.current.lastIndexOf(value);
    if (echoed >= 0) {
      sent.current.splice(0, echoed + 1);
      return;
    }
    if (editor.state.doc.toString() === value) return;
    editor.dispatch({
      changes: { from: 0, to: editor.state.doc.length, insert: value },
      annotations: external.of(true),
    });
  }, [value]);

  useImperativeHandle(
    ref,
    () => ({
      focus: () => view.current?.focus(),
      format: (format) => {
        const editor = view.current;
        if (!editor) return;
        editor.dispatch(formatMarkdown(editor.state, format));
        editor.focus();
      },
    }),
    [],
  );

  return (
    <Box
      ref={host}
      className={className}
      onFocus={onFocus}
      onBlur={onBlur}
      sx={sourceStyles}
    />
  );
};
