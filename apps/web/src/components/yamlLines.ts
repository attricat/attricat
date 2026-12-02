export type Line = { start: number; end: number; text: string };

/** The line around `offset`, without its line break, `\n` or `\r\n`. */
export const lineAt = (text: string, offset: number): Line => {
  const start = text.lastIndexOf('\n', offset - 1) + 1;
  const newline = text.indexOf('\n', offset);
  const lineBreak = newline < 0 ? text.length : newline;
  const end =
    lineBreak > start && text[lineBreak - 1] === '\r'
      ? lineBreak - 1
      : lineBreak;
  return { end, start, text: text.slice(start, end) };
};

export const previousLine = (text: string, line: Line): Line | undefined =>
  line.start === 0 ? undefined : lineAt(text, line.start - 1);

/** Indentation, `- ` item markers, and the column where content starts. */
export const lineShape = (text: string) => {
  const indent = text.length - text.trimStart().length;
  let content = indent;
  const dashes: number[] = [];
  while (
    text[content] === '-' &&
    (content + 1 === text.length || text[content + 1] === ' ')
  ) {
    dashes.push(content);
    content++;
    while (text[content] === ' ') content++;
  }
  return { content, dashes, indent };
};

export const isBlank = (text: string) => {
  const trimmed = text.trim();
  return trimmed === '' || trimmed.startsWith('#');
};

/** Splits `key: value` text at its mapping colon, honoring quotes. */
export const colonIndex = (text: string) => {
  let quote: string | undefined;
  for (let index = 0; index < text.length; index++) {
    const character = text[index]!;
    if (quote) {
      if (character === quote) quote = undefined;
      continue;
    }
    if (character === '"' || character === "'") quote = character;
    else if (character === '#' && (index === 0 || text[index - 1] === ' '))
      return -1;
    else if (
      character === ':' &&
      (index + 1 === text.length || text[index + 1] === ' ')
    )
      return index;
    else if (character === '[' || character === '{') return -1;
  }
  return -1;
};
