import {
  usePaletteSurface,
  type PaletteSurface,
} from '../extensions/actionPaletteStore';

/** Offers the page's own extension actions in the command palette. */
export const useExplorerActionPalette = (surface: PaletteSurface | undefined) =>
  usePaletteSurface('explorer-toolbar', surface);

/**
 * Offers the selection's extension actions in the command palette, while a
 * selection exists in the shown revision.
 */
export const useExplorerSelectionPalette = (
  surface: PaletteSurface | undefined,
) => usePaletteSurface('explorer-selection', surface);
