import type { Monaco } from '@monaco-editor/react';
import type { editor } from 'monaco-editor';
import { revealHighlightMs } from './constants';
import type { DefinitionTarget } from './definitionNavigation';

export type MountedEditor = {
  editor: editor.IStandaloneCodeEditor;
  monaco: Monaco;
};

/** Names the cursor moves made by revealing a target for the preview. */
export const revealSelectionSource = 'definitionReveal';

/** Monaco's class for briefly highlighting a range it navigated to. */
const rangeHighlightClass = 'rangeHighlight';

/**
 * Selects `focus` in the editor, scrolls it into view, and highlights the
 * block around it for a moment so the eye finds it.
 */
export const revealDefinitionTarget = (
  { editor, monaco }: MountedEditor,
  { block, focus }: DefinitionTarget,
) => {
  const model = editor.getModel();
  if (!model) return;
  const toRange = ({ end, start }: { end: number; start: number }) =>
    monaco.Range.fromPositions(
      model.getPositionAt(start),
      model.getPositionAt(end),
    );
  const selection = toRange(focus);
  // Below the large breakpoint the preview sits under the editor.
  editor.getDomNode()?.scrollIntoView({ block: 'nearest' });
  editor.setSelection(selection, revealSelectionSource);
  editor.revealRangeInCenterIfOutsideViewport(selection);
  editor.focus();
  const highlight = editor.createDecorationsCollection([
    {
      options: { className: rangeHighlightClass, isWholeLine: true },
      range: toRange(block),
    },
  ]);
  window.setTimeout(() => highlight.clear(), revealHighlightMs);
};
