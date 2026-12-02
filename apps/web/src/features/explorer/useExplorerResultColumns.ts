import { useExtensionRuntime } from '../extensions/useExtensionRuntime';
import { useQueryClient } from '@tanstack/react-query';
import { useMemo } from 'react';
import { useTranslation } from 'react-i18next';
import type { BlueprintWithAttributes, RecordItem } from '../records/api';
import { prefetchRecordPanel } from './prefetchRecordPanel';
import {
  arrangeExplorerColumns,
  buildExplorerColumnDefinitions,
} from './ExplorerResultColumns';
import type { ActionMenuPosition, OpenRecordPanel } from './ExplorerTableCells';
import {
  buildExplorerTableColumns,
  configurableColumnIds,
  explorerColumnLabel,
  explorerColumnValueType,
} from './explorerTableColumns';
import type { AttributeFilterDraft } from './attributeFilterValues';
import { useExplorerColumnPreferences } from './useExplorerColumnPreferences';
import { useTimeZone } from '../../time/useInstantFormat';
import { useLatestCallback } from '../../components/useLatestCallback';

/**
 * The results table's columns as the viewer arranged them, and what the
 * column preferences dialog needs to rearrange them.
 */
export const useExplorerResultColumns = ({
  blueprint,
  contextCodes,
  onFilterCell,
  onFilterSystemTag,
  onOpenActions,
  onOpenPanel,
  onSortChange,
  publicationContextCode,
  publicationContextId,
  publicationSortAvailable,
  relationshipSortAvailable,
  selectionMode,
}: {
  blueprint: BlueprintWithAttributes;
  /** The selected context followed by its ancestors. */
  contextCodes: readonly string[];
  onFilterCell: ((draft: AttributeFilterDraft) => void) | undefined;
  onFilterSystemTag: ((tag: string) => void) | undefined;
  /** Keeps its identity across renders, so rows do not render again. */
  onOpenActions: (recordId: string, position: ActionMenuPosition) => void;
  onOpenPanel: OpenRecordPanel | undefined;
  onSortChange: (field: string) => void;
  publicationContextCode: string;
  publicationContextId: string | undefined;
  publicationSortAvailable: boolean;
  relationshipSortAvailable: boolean;
  selectionMode: boolean;
}) => {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const tableColumns = useMemo(
    () => buildExplorerTableColumns(blueprint, relationshipSortAvailable),
    [blueprint, relationshipSortAvailable],
  );
  const columnIds = configurableColumnIds(tableColumns);
  const columnPreferences = useExplorerColumnPreferences(
    blueprint.blueprint.id,
    columnIds,
  );
  const timeZone = useTimeZone();
  const runtime = useExtensionRuntime();
  // Rows render only when their own data changes, so the column definitions
  // and every callback they close over keep their identity across renders.
  const sortChange = useLatestCallback(onSortChange);
  const filterCell = useLatestCallback((draft: AttributeFilterDraft) =>
    onFilterCell?.(draft),
  );
  const openPanel = useLatestCallback<Parameters<OpenRecordPanel>, void>(
    (recordId, opener) => onOpenPanel?.(recordId, opener),
  );
  const prefetchPanel = useLatestCallback((record: RecordItem) =>
    prefetchRecordPanel(queryClient, record, blueprint, publicationContextId),
  );
  const hasPanel = Boolean(onOpenPanel);
  const hasCellFilter = Boolean(onFilterCell);
  const filterSystemTag = useLatestCallback((tag: string) =>
    onFilterSystemTag?.(tag),
  );
  const hasTagFilter = Boolean(onFilterSystemTag);
  const columnDefinitions = useMemo(
    () =>
      buildExplorerColumnDefinitions({
        blueprint,
        tableColumns,
        contextCodes,
        publicationContextCode,
        publicationContextId,
        publicationSortAvailable,
        runtime: runtime.data,
        onSortChange: sortChange,
        onFilterCell: hasCellFilter ? filterCell : undefined,
        onFilterSystemTag: hasTagFilter ? filterSystemTag : undefined,
        onOpenActions,
        onOpenPanel: hasPanel ? openPanel : undefined,
        onPrefetchPanel: hasPanel ? prefetchPanel : undefined,
        t,
        timeZone,
      }),
    [
      blueprint,
      contextCodes,
      filterCell,
      filterSystemTag,
      hasCellFilter,
      hasTagFilter,
      hasPanel,
      onOpenActions,
      openPanel,
      prefetchPanel,
      publicationContextCode,
      publicationContextId,
      publicationSortAvailable,
      runtime.data,
      sortChange,
      t,
      tableColumns,
      timeZone,
    ],
  );
  const columns = useMemo(
    () =>
      arrangeExplorerColumns(
        columnDefinitions,
        columnPreferences.preferences,
        selectionMode,
      ),
    [columnDefinitions, columnPreferences.preferences, selectionMode],
  );
  const preferenceColumns = columnIds.map((id) => ({
    id,
    label: explorerColumnLabel(t, id, tableColumns, publicationContextCode),
    valueType: explorerColumnValueType(blueprint, id),
  }));
  return { columnPreferences, columns, preferenceColumns };
};
