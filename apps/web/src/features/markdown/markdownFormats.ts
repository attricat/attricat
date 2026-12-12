/** The formatting the Markdown editor's toolbar and shortcuts apply. */
export const markdownFormats = {
  bold: 'bold',
  italic: 'italic',
  heading: 'heading',
  link: 'link',
  bulletList: 'bulletList',
  orderedList: 'orderedList',
  quote: 'quote',
  code: 'code',
} as const;

export type MarkdownFormat =
  (typeof markdownFormats)[keyof typeof markdownFormats];

/** Rows the Markdown source field shows before it grows with its text. */
export const markdownEditorMinRows = 6;
