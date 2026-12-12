import type { BlueprintWithAttributes, RecordItem } from '../records/api';
import { usePaletteSurface } from '../extensions/actionPaletteStore';
import {
  explorerActionSurface,
  explorerBulkActionSurface,
} from './explorerActionSurfaces';

/**
 * Offers the Explorer's extension actions in the command palette: the
 * toolbar's, and the selection's while one exists in the shown revision.
 */
export const useExplorerPaletteSurfaces = ({
  blueprint,
  contextId,
  enabled,
  selectedItems,
}: {
  blueprint: BlueprintWithAttributes['blueprint'];
  contextId: string | undefined;
  enabled: boolean;
  selectedItems: readonly RecordItem[];
}) => {
  usePaletteSurface(
    'explorer-toolbar',
    enabled ? explorerActionSurface(blueprint, contextId) : undefined,
  );
  usePaletteSurface(
    'explorer-selection',
    enabled
      ? explorerBulkActionSurface(blueprint, contextId, selectedItems)
      : undefined,
  );
};
