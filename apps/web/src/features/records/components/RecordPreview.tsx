import { useQuery } from '@tanstack/react-query';
import { Box } from '@mui/material';
import { useMemo, useRef, useState, type ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import { ExtensionIcon, RecordIcon } from '../../../components/systemIcons';
import {
  isExtensionRecordTabKey,
  viewEntryRecordTabKey,
} from '../../extensions/recordTabs';
import { lexiconText } from '../../lexicon/lexicon';
import { viewRecordTabs } from '../../views/layoutView';
import { recordDataTabs } from '../../views/schemas';
import { RecordExtensionTabs } from './RecordExtensionTabs';
import { QueryErrorNotice } from '../../../components/QueryErrorNotice';
import { ApiErrorAlert } from '../../../components/ApiErrorAlert';
import { ExtensionActionMenuItems } from '../../extensions/ExtensionActions';
import { useCan, useCanOn } from '../../auth/useCan';
import { type AttricatRecord, type Attribute } from '../api';
import {
  attributeCardinalities,
  recordPreviewDialogs,
  recordPreviewTabs,
  type RecordPreviewDialog,
  type RecordPreviewTabKey,
} from '../constants';
import { attributeValueTypes } from '../valueTypes';
import { RecordCommentsLink } from '../../record-comments/RecordCommentsLink';
import { RelatedRecordPreviewContext } from '../linkedRecord';
import { pageTitleLabel } from '../pageTitle';
import { useRecordReadAhead } from '../useRecordReadAhead';
import {
  KnownRecordLabelsContext,
  relationshipTargetLabels,
} from '../knownRecordLabels';
import { statusParentContexts } from '../status';
import { useRecordContextSelection } from '../useRecordContexts';
import { useRecordPreviewData } from '../useRecordPreviewData';
import { useRecordLiveUpdates } from '../useRecordLiveUpdates';
import { DataQualityFindingsChip } from './DataQualityFindingsChip';
import { RecordExportStatusChip } from '../../extension-exports/RecordExportStatusChip';
import { reversalRelationship } from '../movements';
import { RecordAgentDrawer } from './RecordAgentDrawer';
import { useAgentsUnavailableReason } from '../../agents/useAgentsUnavailableReason';
import { RecordBlueprintHeaderActions } from './RecordBlueprintHeaderActions';
import type { RecordInlineFieldsHandle } from './RecordInlineFields';
import { RecordPreviewDialogs } from './RecordPreviewDialogs';
import { RecordPreviewContent } from './RecordPreviewContent';
import {
  FieldRevealContext,
  RevealFieldContext,
} from '../../views/fieldReveal';
import { RecordPreviewHeading } from './RecordPreviewHeading';
import { RecordPreviewTabs } from './RecordPreviewTabs';
import { useRecordExtensionTabs } from './useRecordExtensionTabs';
import { useRecordSideTabs } from './useRecordSideTabs';
import { useFindingFieldReveal } from './useFindingFieldReveal';
import { useRecordPreviewTabs } from './useRecordPreviewTabs';
import { RecordPreviewToolbar } from './RecordPreviewToolbar';
import { RelationshipPickerActionBar } from './RelationshipPickerActionBar';
import { useRecordPublications } from './useRecordPublications';
import { capabilities, accessTargetKinds } from '../../auth/capabilities';
import { currentBlueprintOptions } from '../queryOptions';
import { extensionOutlets } from '../../extensions/constants';
import { usePaletteSurface } from '../../extensions/actionPaletteStore';
import { LoadingSpinner } from '../../../components/LoadingState';

export type RecordPreviewFrame = {
  /** The record's blueprint revision, once loaded. */
  blueprint?: { code: string; id: string; name: string; version: number };
  /**
   * The record's `page_title` view label, `null` when its blueprint has none
   * or the fields are empty, or `undefined` until the record has loaded.
   */
  title?: string | null;
  /** Blueprint, sample, schema and data quality indicators. */
  headerActions: ReactNode;
  children: ReactNode;
};

type Props = {
  recordId: string;
  /** Renders smaller headings and one column of fields for a panel beside another page. */
  compact?: boolean;
  /** The context shown until another is chosen. */
  initialContextId?: string;
  /** Right edge of the agent and extension drawers, beside a panel. */
  drawerOffset?: string;
  relationshipPickerToken?: string;
  /** Shows the record's comments in a tab. */
  showComments?: boolean;
  /** The tab to open; changing it opens another. */
  requestedTab?: RecordPreviewTabKey;
  /** Called when the viewer opens another tab. */
  onTabChange?: (key: RecordPreviewTabKey) => void;
  /** Called with the chosen context, or `undefined` for the default one. */
  onContextChange?: (contextId: string | undefined) => void;
  onDeleted: () => unknown;
  onDuplicated: (copy: AttricatRecord) => void;
  /** Places the preview in its page or panel. */
  renderFrame: (frame: RecordPreviewFrame) => ReactNode;
};

/**
 * A record's values, actions and side panels. The record page and the
 * Explorer's record panel differ only in their frame.
 */
export const RecordPreview = ({
  recordId,
  compact = false,
  initialContextId,
  drawerOffset,
  relationshipPickerToken,
  showComments = false,
  requestedTab,
  onTabChange,
  onContextChange,
  onDeleted,
  onDuplicated,
  renderFrame,
}: Props) => {
  const { t } = useTranslation();
  const [dialog, setDialog] = useState<RecordPreviewDialog>();
  const [agentPanelOpen, setAgentPanelOpen] = useState(false);
  // The conversation in the agent panel, or `null` to start a new one.
  const [agentConversationId, setAgentConversationId] = useState<string | null>(
    null,
  );
  const inlineFieldsRef = useRef<RecordInlineFieldsHandle>(null);
  const { contextId, contexts, defaultContextId, setSelectedContext } =
    useRecordContextSelection(initialContextId);
  const selectContext = (id: string) => {
    setSelectedContext(id);
    onContextChange?.(id === defaultContextId ? undefined : id);
  };
  const selectedContextId = contextId ?? undefined;
  const canPublish = useCanOn(
    capabilities.recordsPublish,
    accessTargetKinds.record,
    recordId,
  );
  const canDeleteRecords = useCanOn(
    capabilities.recordsDelete,
    accessTargetKinds.record,
    recordId,
  );
  const canCreateRecords = useCan(capabilities.recordsWrite);
  const canAskAgent = useCan(capabilities.agentsRun);
  const agentsUnavailableReason = useAgentsUnavailableReason();
  const publications = useRecordPublications(recordId, contextId, canPublish);
  const { blueprint, recordForm, resolved, statusTransitions } =
    useRecordPreviewData(recordId, contextId);
  // Values saved elsewhere, such as an extension's recalculation, show here.
  useRecordLiveUpdates(recordId, recordForm.data?.record.updated_at);
  const reversalAttribute = reversalRelationship(
    blueprint.data?.blueprint.movements ??
      recordForm.data?.blueprint.blueprint.movements,
  );
  // A reversal itself cannot be reversed; the server refuses a second one.
  const isReversal = Boolean(
    reversalAttribute &&
    recordForm.data?.values.some(
      (value) => value.attribute_code === reversalAttribute,
    ),
  );
  const canReverse =
    canCreateRecords && Boolean(reversalAttribute) && !isReversal;
  useRecordReadAhead(
    recordId,
    showComments,
    // The form arrives first and carries the same revision.
    previewedRelationshipBlueprints(
      blueprint.data?.attributes ?? recordForm.data?.blueprint.attributes,
    ),
  );
  const resolvedRecord = resolved.data?.record;
  const extensionTabs = useRecordExtensionTabs({
    blueprintCode: blueprint.data?.blueprint.code,
    contextId: selectedContextId,
    record: resolvedRecord,
    recordId,
  });
  // The blueprint may open the page on an extension's tab, which then comes
  // first, and leave out the Data tab; while that tab is unavailable the
  // page opens on the record's data as usual.
  const recordTabs = viewRecordTabs(blueprint.data?.blueprint.views.detail);
  const defaultEntryKey =
    recordTabs?.default === undefined
      ? undefined
      : viewEntryRecordTabKey(recordTabs.default);
  const defaultExtensionTab = extensionTabs.tabs.find(
    (item) => item.key === defaultEntryKey,
  )?.key;
  const dataShown = !(
    defaultExtensionTab && recordTabs?.data === recordDataTabs.hidden
  );
  const defaultTab = defaultExtensionTab ?? recordPreviewTabs.data;
  const {
    fieldsRef,
    lastExtensionTab,
    openTab,
    openedExtensionTabs,
    revealField,
    revealRequest,
    showTab,
    tab,
    tabPanelRef,
  } = useRecordPreviewTabs({
    dataShown,
    defaultTab,
    onTabChange,
    recordId,
    requestedTab,
    showComments,
  });
  // An extension tab a link names that the record lacks shows the default.
  const shownTab =
    isExtensionRecordTabKey(tab) &&
    !extensionTabs.pending &&
    !extensionTabs.tabs.some((item) => item.key === tab)
      ? defaultTab
      : tab;
  // The page waits for the tab it opens on rather than switching to it.
  const awaitingDefaultTab =
    recordTabs?.default !== undefined && extensionTabs.pending;
  const { changeContextRef, revealFindingField } = useFindingFieldReveal({
    contextId,
    contexts: contexts.data,
    resolved,
    revealField,
    selectContext,
  });
  // Where the header's extension actions run, in the menu and the palette.
  const headerSurface = blueprint.data
    ? {
        outlet: extensionOutlets.recordHeaderAction,
        runtimeScope: {
          blueprintId: blueprint.data.blueprint.id,
          blueprintVersion: blueprint.data.blueprint.version,
        },
        target: {
          blueprintId: blueprint.data.blueprint.id,
          blueprintVersion: blueprint.data.blueprint.version,
          blueprintCode: blueprint.data.blueprint.code,
          contextId: selectedContextId ?? null,
          recordIds: [recordId],
          canWrite: recordForm.data?.can_write,
          recordTags: recordForm.data
            ? [recordForm.data.record.system_tags ?? []]
            : undefined,
        },
      }
    : undefined;
  usePaletteSurface('record-header', headerSurface);
  const systemTags = recordForm.data?.record.system_tags ?? [];
  const knownLabels = useMemo(
    () =>
      resolved.data
        ? relationshipTargetLabels(
            resolved.data,
            contextId !== null && contextId === defaultContextId,
          )
        : new Map<string, string>(),
    [contextId, defaultContextId, resolved.data],
  );
  const currentBlueprint = useQuery(
    currentBlueprintOptions(resolvedRecord?.blueprint_id),
  );
  const schemaOutdated =
    currentBlueprint.data && resolvedRecord
      ? currentBlueprint.data.blueprint.version >
        resolvedRecord.blueprint_version
      : undefined;
  const openAgent = (conversationId: string | null) => {
    setAgentConversationId(conversationId);
    setAgentPanelOpen(true);
  };
  const sideTabs = useRecordSideTabs({
    attributes: blueprint.data?.attributes,
    canAskAgent,
    contexts: contexts.data,
    onOpenAgent: openAgent,
    onRevealField: revealFindingField,
    record: resolvedRecord,
    recordId,
    showComments,
    systemMetadata: recordForm.data?.record.system_metadata,
    systemTags,
  });
  const loaded = resolved.data && blueprint.data;
  // The record's fields, or, when an extension tab replaces the Data tab,
  // only the context picker and record actions above the tabs.
  const dataContent = (fieldsHidden: boolean) =>
    resolved.data &&
    blueprint.data &&
    contexts.data && (
      // A single relationship shows its record within the
      // field, on the record page and in the Explorer panel.
      <Box ref={fieldsRef} sx={fieldsHidden ? { mt: 3 } : undefined}>
        <KnownRecordLabelsContext value={knownLabels}>
          <RelatedRecordPreviewContext.Provider value={contextId ?? null}>
            <RecordPreviewContent
              changeContextRef={changeContextRef}
              blueprint={blueprint.data}
              contextId={selectedContextId}
              contexts={contexts.data}
              defaultContextId={defaultContextId}
              recordId={recordId}
              // A cached form keeps the fields in place while the
              // opening refresh runs, but stays locked until it
              // completes so it never becomes a save baseline.
              form={recordForm.data}
              formPending={recordForm.isPending}
              formRefreshing={!recordForm.isFetchedAfterMount}
              statusParentContextIds={statusParentContexts(
                contexts.data,
                contextId,
              )}
              statusTransitions={statusTransitions.data}
              inlineFieldsRef={inlineFieldsRef}
              onContextChange={selectContext}
              resolved={resolved.data}
              singleColumn={compact}
              fieldsHidden={fieldsHidden}
            />
          </RelatedRecordPreviewContext.Provider>
        </KnownRecordLabelsContext>
      </Box>
    );
  const dataTab = {
    key: recordPreviewTabs.data,
    icon: RecordIcon,
    label: t('records.recordDataTab'),
    content: dataContent(false),
  };
  const extensionGroup = extensionTabs.context &&
    extensionTabs.tabs.length > 0 && {
      key: recordPreviewTabs.extensions,
      icon: ExtensionIcon,
      label: recordTabs?.label
        ? lexiconText(recordTabs.label)
        : t('records.recordExtensionsTab'),
      content: (
        <RecordExtensionTabs
          context={extensionTabs.context}
          onChange={openTab}
          opened={openedExtensionTabs}
          tabs={extensionTabs.tabs}
          value={
            isExtensionRecordTabKey(shownTab) ? shownTab : lastExtensionTab
          }
        />
      ),
    };

  return (
    <>
      {renderFrame({
        blueprint: blueprint.data?.blueprint,
        title:
          resolved.data && blueprint.data
            ? pageTitleLabel(
                blueprint.data.blueprint.views,
                blueprint.data.attributes,
                resolved.data.values,
              )
            : undefined,
        headerActions: (
          <RecordBlueprintHeaderActions
            schemaOutdated={schemaOutdated}
            isSample={resolvedRecord?.is_sample}
            trailing={
              <RecordPreviewToolbar
                blueprint={blueprint.data?.blueprint}
                recordId={recordId}
                onOpenAgent={() => openAgent(null)}
                schemaOutdated={schemaOutdated}
                loaded={Boolean(loaded)}
                canWrite={recordForm.data?.can_write === true}
                canCreate={canCreateRecords}
                canAskAgent={canAskAgent}
                agentsUnavailableReason={agentsUnavailableReason}
                onDuplicate={
                  blueprint.data?.blueprint.duplicate
                    ? () => setDialog(recordPreviewDialogs.duplicate)
                    : undefined
                }
                onReverse={
                  canReverse
                    ? () => setDialog(recordPreviewDialogs.reverse)
                    : undefined
                }
                canDelete={canDeleteRecords && Boolean(resolved.data)}
                onDelete={() => setDialog(recordPreviewDialogs.delete)}
                canPublish={canPublish}
                publications={publications}
                extensionActions={
                  headerSurface &&
                  resolved.data && (
                    <ExtensionActionMenuItems {...headerSurface} />
                  )
                }
              />
            }
          >
            <DataQualityFindingsChip
              recordId={recordId}
              onOpen={() => showTab(recordPreviewTabs.dataQuality)}
            />
            <RecordExportStatusChip
              recordId={recordId}
              onOpen={() => showTab(recordPreviewTabs.exports)}
            />
            {/* A panel's tabs sit below the fold; the count leads to them. */}
            {compact && showComments && (
              <RecordCommentsLink
                recordId={recordId}
                onOpen={() => showTab(recordPreviewTabs.comments)}
              />
            )}
          </RecordBlueprintHeaderActions>
        ),
        children: (
          <RevealFieldContext value={revealField}>
            <FieldRevealContext value={revealRequest}>
              {relationshipPickerToken && (
                <RelationshipPickerActionBar
                  recordId={recordId}
                  pickerToken={relationshipPickerToken}
                />
              )}
              {resolved.data && blueprint.data && (
                <RecordPreviewHeading
                  blueprint={blueprint.data}
                  compact={compact}
                  contextId={selectedContextId}
                  recordId={recordId}
                  systemTags={systemTags}
                  values={resolved.data.values}
                />
              )}
              <ApiErrorAlert error={publications.error} sx={{ mt: 3 }} />
              {contexts.isPending && (
                <LoadingSpinner
                  label={t('records.loadingContexts')}
                  sx={{ py: 3 }}
                />
              )}
              <QueryErrorNotice
                error={contexts.error}
                isRetrying={contexts.isFetching}
                onRetry={() => void contexts.refetch()}
              />
              {contexts.data && (
                <>
                  {resolved.isPending && (
                    <LoadingSpinner
                      label={t('records.resolvingValues')}
                      sx={{ mt: 3 }}
                    />
                  )}
                  <ApiErrorAlert error={resolved.error} sx={{ mt: 3 }} />
                  <ApiErrorAlert error={blueprint.error} sx={{ mt: 3 }} />
                </>
              )}
              {resolvedRecord &&
                (awaitingDefaultTab ? (
                  <LoadingSpinner
                    label={t('records.loadingExtensionTabs')}
                    sx={{ mt: 3 }}
                  />
                ) : (
                  <>
                    {!dataShown && dataContent(true)}
                    <RecordPreviewTabs
                      compact={compact}
                      onChange={(key) =>
                        openTab(
                          key === recordPreviewTabs.extensions
                            ? (lastExtensionTab ??
                                defaultExtensionTab ??
                                extensionTabs.tabs[0].key)
                            : key,
                        )
                      }
                      panelRef={tabPanelRef}
                      tabs={
                        extensionGroup && defaultExtensionTab
                          ? [
                              extensionGroup,
                              ...(dataShown ? [dataTab] : []),
                              ...sideTabs,
                            ]
                          : [
                              dataTab,
                              ...sideTabs,
                              ...(extensionGroup ? [extensionGroup] : []),
                            ]
                      }
                      value={
                        isExtensionRecordTabKey(shownTab)
                          ? recordPreviewTabs.extensions
                          : shownTab
                      }
                    />
                  </>
                ))}
            </FieldRevealContext>
          </RevealFieldContext>
        ),
      })}
      <RecordPreviewDialogs
        blueprint={blueprint.data?.blueprint}
        canCreate={canCreateRecords}
        dialog={dialog}
        onClose={() => setDialog(undefined)}
        onDeleted={onDeleted}
        onDuplicated={onDuplicated}
        recordId={recordId}
        reversalAttribute={reversalAttribute}
      />
      <RecordAgentDrawer
        key={`${recordId}:${selectedContextId ?? ''}`}
        recordId={recordId}
        contextId={selectedContextId}
        conversationId={agentConversationId}
        onConversationChange={setAgentConversationId}
        onShowAll={
          resolvedRecord
            ? () => showTab(recordPreviewTabs.conversations)
            : undefined
        }
        offset={drawerOffset}
        onClose={() => setAgentPanelOpen(false)}
        open={agentPanelOpen}
        // Suggestions apply to the fields only when this user can edit them.
        draft={
          recordForm.data?.can_write && contextId
            ? {
                recordId,
                contextId,
                defaultContextId,
                getDraftValues: () =>
                  inlineFieldsRef.current?.getDraftValues() ?? {},
                onApply: (fields) =>
                  inlineFieldsRef.current?.applySmartFillValues(fields),
              }
            : undefined
        }
      />
    </>
  );
};

/** Target blueprints of the relationships whose record a full page previews. */
const previewedRelationshipBlueprints = (attributes: Attribute[] = []) =>
  attributes.flatMap((attribute) =>
    attribute.value_type === attributeValueTypes.relationship &&
    attribute.cardinality === attributeCardinalities.one &&
    attribute.target_blueprint_code
      ? [attribute.target_blueprint_code]
      : [],
  );
