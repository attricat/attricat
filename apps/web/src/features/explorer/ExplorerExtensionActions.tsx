import { useTranslation } from 'react-i18next';
import type { BlueprintWithAttributes, RecordItem } from '../records/api';
import {
  ExtensionActionMenuItems,
  ExtensionActionsMenuButton,
} from '../extensions/ExtensionActions';
import {
  explorerActionSurface,
  explorerBulkActionSurface,
} from './explorerActionSurfaces';

type Blueprint = BlueprintWithAttributes['blueprint'];

/**
 * Revision-scoped Explorer actions behind one toolbar button, which appears
 * once an extension contributes any. They name no rows.
 */
export const ExplorerExtensionActions = ({
  blueprint,
  contextId,
}: {
  blueprint: Blueprint;
  /** The Explorer's value-resolution context, when one is selected. */
  contextId: string | undefined;
}) => {
  const { t } = useTranslation();
  return (
    <ExtensionActionsMenuButton
      label={t('explorer.extensionToolbarActions')}
      {...explorerActionSurface(blueprint, contextId)}
    />
  );
};

/**
 * Selection-scoped bulk actions as items of the selection's actions menu,
 * for a selection from the shown revision.
 */
export const ExplorerBulkExtensionActions = ({
  blueprint,
  contextId,
  selectedItems,
}: {
  blueprint: Blueprint;
  /** The Explorer's value-resolution context, when one is selected. */
  contextId: string | undefined;
  selectedItems: RecordItem[];
}) => {
  const surface = explorerBulkActionSurface(
    blueprint,
    contextId,
    selectedItems,
  );
  return surface ? <ExtensionActionMenuItems {...surface} /> : null;
};
