import { useState } from 'react';
import { z } from 'zod';
import {
  readStoredJson,
  storageAreas,
  writeStoredJson,
} from '../../components/browserStorage';
import { definitionSplitBreakpoint } from './constants';

/** How much of the workspace's width the editor takes beside the preview. */
export const editorShareLimits = { default: 0.6, max: 0.8, min: 0.3 } as const;
/** How far one arrow key press moves the divider. */
export const editorShareStep = 0.05;

// Remembers how the user arranged definition editors, for every editor.
const storageKey = 'attricat.definition-editor-layout';
// Only the width is kept: every editor opens with its preview shown.
const layoutSchema = z.object({
  editorShare: z.number().min(editorShareLimits.min).max(editorShareLimits.max),
});
type DefinitionLayout = z.infer<typeof layoutSchema> & {
  previewHidden: boolean;
};

export const clampEditorShare = (share: number) =>
  Math.min(editorShareLimits.max, Math.max(editorShareLimits.min, share));

/**
 * The editor's share of the width, kept across visits, and whether the
 * preview is hidden, for this visit only. `resize` only previews a width;
 * `commitResize` keeps it.
 */
export const useDefinitionLayout = () => {
  const [layout, setLayout] = useState<DefinitionLayout>(() => ({
    editorShare:
      readStoredJson(storageAreas.local, storageKey, layoutSchema)
        ?.editorShare ?? editorShareLimits.default,
    previewHidden: false,
  }));
  const save = (next: DefinitionLayout) => {
    setLayout(next);
    writeStoredJson(storageAreas.local, storageKey, {
      editorShare: next.editorShare,
    });
  };
  return {
    ...layout,
    commitResize: (share: number) =>
      save({ ...layout, editorShare: clampEditorShare(share) }),
    resize: (share: number) =>
      setLayout({ ...layout, editorShare: clampEditorShare(share) }),
    togglePreview: () =>
      setLayout({ ...layout, previewHidden: !layout.previewHidden }),
  };
};

/** A definition workspace's layout, shared by the editors that switch. */
export type DefinitionLayoutState = ReturnType<typeof useDefinitionLayout>;

/**
 * The grid of a definition workspace: the editor, the split handle and the
 * preview side by side from the split breakpoint, the handle as their gap.
 */
export const definitionSplitGrid = ({
  editorShare,
  previewHidden,
}: Pick<DefinitionLayout, 'editorShare' | 'previewHidden'>) => ({
  display: 'grid',
  gap: { [definitionSplitBreakpoint]: 0, xs: 2 },
  gridTemplateColumns: {
    [definitionSplitBreakpoint]: previewHidden
      ? 'minmax(0, 1fr)'
      : `minmax(0, ${editorShare}fr) auto minmax(0, ${1 - editorShare}fr)`,
  },
});
