import type { PaletteSurface } from '../extensions/actionPaletteStore';
import { extensionOutlets } from '../extensions/constants';
import type {
  BlueprintWithAttributes,
  RecordItem,
  RecordSearchScope,
} from '../records/api';

type Blueprint = BlueprintWithAttributes['blueprint'];

const revisionSurface = (
  blueprint: Blueprint,
  contextId: string | undefined,
) => {
  const runtimeScope = {
    blueprintId: blueprint.id,
    blueprintVersion: blueprint.version,
  };
  return {
    runtimeScope,
    target: {
      ...runtimeScope,
      blueprintCode: blueprint.code,
      // The Explorer's value-resolution context, when one is selected.
      contextId: contextId ?? null,
    },
  };
};

/** Where the shown revision's Explorer actions are offered; they name no rows. */
export const explorerActionSurface = (
  blueprint: Blueprint,
  contextId: string | undefined,
  search?: RecordSearchScope,
): PaletteSurface => {
  const { runtimeScope, target } = revisionSurface(blueprint, contextId);
  return {
    outlet: extensionOutlets.explorerAction,
    runtimeScope,
    target: { ...target, recordIds: [], search },
  };
};

/**
 * Where bulk actions are offered for the selection, or undefined unless
 * there is one and all of it is from the shown revision.
 */
export const explorerBulkActionSurface = (
  blueprint: Blueprint,
  contextId: string | undefined,
  selectedItems: readonly RecordItem[],
  search?: RecordSearchScope,
): PaletteSurface | undefined => {
  if (
    selectedItems.length === 0 ||
    selectedItems.some((item) => item.blueprint_version !== blueprint.version)
  )
    return undefined;
  const { runtimeScope, target } = revisionSurface(blueprint, contextId);
  return {
    outlet: extensionOutlets.explorerBulkAction,
    runtimeScope,
    target: {
      ...target,
      recordIds: selectedItems.map((item) => item.id),
      recordTags: selectedItems.map((item) => item.system_tags),
      search,
    },
  };
};
