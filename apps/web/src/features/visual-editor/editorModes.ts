// Imported by the Playwright setup too, so this module imports nothing.

/** Where the editor mode choice is kept, for every blueprint. */
export const editorModeStorageKey = 'attricat.definition-editor-mode';
export const editorModes = {
  visual: 'visual',
  yaml: 'yaml',
} as const;
export type EditorMode = (typeof editorModes)[keyof typeof editorModes];
