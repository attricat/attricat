import type { BlueprintWithAttributes, RecordItem } from '../records/api';
import { extensionOutlets } from '../extensions/constants';
import { usePaletteSurface } from '../extensions/actionPaletteStore';

/** Offers the Explorer's extension actions in the command palette. */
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
  // The palette offers the toolbar's actions, and the selection's while one
  // exists in the shown revision.
  const explorerScope = {
    blueprintId: blueprint.id,
    blueprintVersion: blueprint.version,
  };
  const selectedInRevision =
    selectedItems.length > 0 &&
    selectedItems.every((item) => item.blueprint_version === blueprint.version);
  usePaletteSurface(
    'explorer-toolbar',
    enabled
      ? {
          outlet: extensionOutlets.explorerAction,
          runtimeScope: explorerScope,
          target: {
            ...explorerScope,
            blueprintCode: blueprint.code,
            contextId: contextId ?? null,
            recordIds: [],
          },
        }
      : undefined,
  );
  usePaletteSurface(
    'explorer-selection',
    enabled && selectedInRevision
      ? {
          outlet: extensionOutlets.explorerBulkAction,
          runtimeScope: explorerScope,
          target: {
            ...explorerScope,
            blueprintCode: blueprint.code,
            contextId: contextId ?? null,
            recordIds: selectedItems.map((item) => item.id),
            recordTags: selectedItems.map((item) => item.system_tags),
          },
        }
      : undefined,
  );
};
