import { useState } from 'react';
import { z } from 'zod';
import {
  readStoredJson,
  storageAreas,
  writeStoredJson,
} from '../../components/browserStorage';
import {
  editorModes,
  editorModeStorageKey,
  type EditorMode,
} from './editorModes';

const modeSchema = z.enum(editorModes);

/**
 * Whether the blueprint editor shows the visual editor or YAML, kept across
 * visits. New users start in the visual editor.
 */
export const useEditorMode = () => {
  const [mode, setMode] = useState<EditorMode>(
    () =>
      readStoredJson(storageAreas.local, editorModeStorageKey, modeSchema) ??
      editorModes.visual,
  );
  return [
    mode,
    (next: EditorMode) => {
      setMode(next);
      writeStoredJson(storageAreas.local, editorModeStorageKey, next);
    },
  ] as const;
};
