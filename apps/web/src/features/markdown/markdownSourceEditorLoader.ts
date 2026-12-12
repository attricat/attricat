import { useEffect, useState } from 'react';
import type { MarkdownSourceEditor } from './MarkdownSourceEditor';

type SourceEditor = typeof MarkdownSourceEditor;

let loaded: SourceEditor | undefined;

/**
 * `MarkdownSourceEditor`, fetched the first time a Markdown field is edited
 * so CodeMirror stays out of the pages that never edit one. Undefined until
 * it arrives, and for good if it cannot be fetched: the field keeps its
 * textarea.
 */
export const useMarkdownSourceEditor = () => {
  const [editor, setEditor] = useState(() => loaded);
  useEffect(() => {
    if (loaded) return;
    let current = true;
    import('./MarkdownSourceEditor').then(
      ({ MarkdownSourceEditor }) => {
        loaded = MarkdownSourceEditor;
        if (current) setEditor(() => MarkdownSourceEditor);
      },
      () => undefined,
    );
    return () => {
      current = false;
    };
  }, []);
  return editor;
};
