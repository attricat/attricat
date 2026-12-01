import { useQuery, useQueryClient } from '@tanstack/react-query';
import { Box, CircularProgress, Typography } from '@mui/material';
import {
  lazy,
  Suspense,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from 'react';
import { useTranslation } from 'react-i18next';
import {
  AgentIcon,
  CommentIcon,
  ExportIcon,
  RecordControlIcon,
  RecordIcon,
  RuleIcon,
  SystemTagIcon,
} from '../../../components/systemIcons';
import { QueryErrorNotice } from '../../../components/QueryErrorNotice';
import { ApiErrorAlert } from '../../../components/ApiErrorAlert';
import { BlueprintLink } from '../../blueprints/BlueprintLink';
import { ExtensionActionMenuItems } from '../../extensions/ExtensionActions';
import { ExtensionUi } from '../../extensions/ExtensionUi';
import { hostIconComponent } from '../../extensions/hostIcons';
import {
  isExtensionRecordTabKey,
  recordTabContributions,
  recordTabKey,
  type RecordTabContext,
} from '../../extensions/recordTabs';
import { useContributionTitle } from '../../extensions/contributionTitle';
import { useExtensionRuntime } from '../../extensions/useExtensionRuntime';
import { useCan, useCanOn } from '../../auth/useCan';
import { type AttricatRecord, type Attribute } from '../api';
import {
  attributeCardinalities,
  recordPreviewTabs,
  type RecordPreviewTabKey,
} from '../constants';
import { attributeValueTypes } from '../valueTypes';
import { commentsSectionId } from '../../record-comments/constants';
import { RecordCommentsLink } from '../../record-comments/RecordCommentsLink';
import { useRecordCommentCount } from '../../record-comments/useRecordCommentCount';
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
import { RecordFindingsPanel } from '../../rules/RecordFindingsPanel';
import { DataQualityFindingsChip } from './DataQualityFindingsChip';
import { RecordExportStatusChip } from '../../extension-exports/RecordExportStatusChip';
import { RecordExportStatusPanel } from '../../extension-exports/RecordExportStatusPanel';
import { DeleteRecordDialog } from './DeleteRecordDialog';
import { DuplicateRecordDialog } from './DuplicateRecordDialog';
import { ReverseRecordDialog } from './ReverseRecordDialog';
import { reversalRelationship } from '../movements';
import { RecordAgentDrawer } from './RecordAgentDrawer';
import { RecordConversationsPanel } from '../../agents/RecordConversationsPanel';
import { useAgentsUnavailableReason } from '../../agents/useAgentsUnavailableReason';
import { RecordBlueprintHeaderActions } from './RecordBlueprintHeaderActions';
import { RecordHeading } from './RecordHeading';
import type { RecordInlineFieldsHandle } from './RecordInlineFields';
import { RecordPreviewContent } from './RecordPreviewContent';
import {
  FieldRevealContext,
  RevealFieldContext,
  useFieldReveal,
} from '../../views/fieldReveal';
import { refreshRecordTab } from '../refreshRecordTab';
import { RecordPreviewTabs } from './RecordPreviewTabs';
import { RecordPreviewToolbar } from './RecordPreviewToolbar';
import { RecordControlsPanel } from './RecordControlsPanel';
import { useHasRecordControls } from '../useHasRecordControls';
import { RecordSystemAnnotationsPanel } from './RecordSystemAnnotationsPanel';
import { visibleSystemTags } from '../systemTags';
import { SystemTagChips } from './SystemTagChips';
import { RelationshipPickerActionBar } from './RelationshipPickerActionBar';
import { useRecordPublications } from './useRecordPublications';
import { capabilities, accessTargetKinds } from '../../auth/capabilities';
import { currentBlueprintOptions } from '../queryOptions';
import {
  extensionOutlets,
  outletCapacities,
  supportedOutletContextVersion,
} from '../../extensions/constants';
import { usePaletteSurface } from '../../extensions/actionPaletteStore';
import { LoadingSpinner } from '../../../components/LoadingState';

const loadRecordCommentsPanel = () =>
  import('../../record-comments/RecordCommentsPanel');
const RecordCommentsPanel = lazy(() =>
  loadRecordCommentsPanel().then((module) => ({
    default: module.RecordCommentsPanel,
  })),
);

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
  const [deleteOpen, setDeleteOpen] = useState(false);
  const [duplicateOpen, setDuplicateOpen] = useState(false);
  const [reverseOpen, setReverseOpen] = useState(false);
  const [agentPanelOpen, setAgentPanelOpen] = useState(false);
  // The conversation in the agent panel, or `null` to start a new one.
  const [agentConversationId, setAgentConversationId] = useState<string | null>(
    null,
  );
  const inlineFieldsRef = useRef<RecordInlineFieldsHandle>(null);
  // Leads to a field from its save status, a connected field's diagnostics
  // or a data quality finding about it.
  const fieldsRef = useRef<HTMLDivElement>(null);
  const { request: revealRequest, reveal: revealFieldInForm } =
    useFieldReveal(fieldsRef);
  // A link to the comments opens their tab.
  const [tab, setTab] = useState<RecordPreviewTabKey>(() =>
    showComments && window.location.hash === `#${commentsSectionId}`
      ? recordPreviewTabs.comments
      : (requestedTab ?? recordPreviewTabs.data),
  );
  // A new request, such as an extension leading to its tab, opens that tab.
  const [shownRequest, setShownRequest] = useState(requestedTab);
  if (requestedTab !== shownRequest) {
    setShownRequest(requestedTab);
    setTab(requestedTab ?? recordPreviewTabs.data);
  }
  // Extension tabs mount their frame once first opened, then stay mounted
  // like every other tab.
  const [openedExtensionTabs, setOpenedExtensionTabs] = useState<
    ReadonlySet<RecordPreviewTabKey>
  >(() => new Set());
  if (isExtensionRecordTabKey(tab) && !openedExtensionTabs.has(tab))
    setOpenedExtensionTabs(new Set(openedExtensionTabs).add(tab));
  // Fields live in the Data tab, whichever tab leads to one.
  const revealField = useCallback(
    (code: string) => {
      setTab(recordPreviewTabs.data);
      revealFieldInForm(code);
    },
    [revealFieldInForm],
  );
  // Revealing a field, which can happen while rendering, opens Data without
  // going through openTab, so the address catches up here.
  useEffect(() => {
    if (
      tab === recordPreviewTabs.data &&
      requestedTab !== undefined &&
      requestedTab !== recordPreviewTabs.data
    )
      onTabChange?.(tab);
  }, [onTabChange, requestedTab, tab]);
  const tabPanelRef = useRef<HTMLDivElement>(null);
  // Counts requests to bring the selected tab into view once it renders.
  const [tabReveal, setTabReveal] = useState(0);
  useEffect(() => {
    if (tabReveal === 0) return;
    const panel = tabPanelRef.current;
    panel?.scrollIntoView({ behavior: 'smooth', block: 'start' });
    panel?.focus({ preventScroll: true });
  }, [tabReveal]);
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
  const commentCount = useRecordCommentCount(recordId, showComments);
  const agentsUnavailableReason = useAgentsUnavailableReason();
  const hasRecordControls = useHasRecordControls(recordId);
  const publications = useRecordPublications(recordId, contextId, canPublish);
  const { blueprint, recordForm, resolved, statusTransitions } =
    useRecordPreviewData(recordId, contextId);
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
  // The comments chunk downloads while the record loads.
  useEffect(() => {
    if (showComments) void loadRecordCommentsPanel();
  }, [showComments]);
  // A finding about other contexts opens the first of them, then its field
  // once the record's values there have loaded.
  const changeContextRef = useRef<(contextId: string) => void>(null);
  const [pendingReveal, setPendingReveal] = useState<{
    code: string;
    contextId: string;
    /** The context left; the switch can wait there for unsaved changes. */
    fromContextId: string | null;
  }>();
  const revealFindingField = (
    code: string,
    contextCodes: readonly string[],
  ) => {
    const shown = contexts.data?.find((context) => context.id === contextId);
    const target = contexts.data?.find((context) =>
      contextCodes.includes(context.code),
    );
    if (!target || !shown || contextCodes.includes(shown.code)) {
      revealField(code);
      return;
    }
    // Rejected changes stay pending and would be lost with the old context.
    (changeContextRef.current ?? selectContext)(target.id);
    setPendingReveal({ code, contextId: target.id, fromContextId: contextId });
  };
  // The reveal is dropped when another context is chosen first or its values
  // cannot be loaded.
  if (
    pendingReveal !== undefined &&
    (![pendingReveal.contextId, pendingReveal.fromContextId].includes(
      contextId,
    ) ||
      (pendingReveal.contextId === contextId &&
        resolved.isError &&
        !resolved.isFetching))
  )
    setPendingReveal(undefined);
  else if (
    pendingReveal?.contextId === contextId &&
    resolved.isSuccess &&
    !resolved.isFetching
  ) {
    setPendingReveal(undefined);
    revealField(pendingReveal.code);
  }
  const resolvedRecord = resolved.data?.record;
  const extensionScope = resolvedRecord && {
    blueprintId: resolvedRecord.blueprint_id,
    blueprintVersion: resolvedRecord.blueprint_version,
  };
  const extensionRuntime = useExtensionRuntime(extensionScope);
  const extensionTabContext: RecordTabContext | undefined = resolvedRecord && {
    context_version: supportedOutletContextVersion,
    record_id: recordId,
    context_id: selectedContextId,
    blueprint_id: resolvedRecord.blueprint_id,
    blueprint_version: resolvedRecord.blueprint_version,
  };
  const contributionTitle = useContributionTitle();
  // Tabs extensions add after the built-in ones; those beyond the bar's
  // capacity wait in its More menu.
  const extensionTabs = extensionTabContext
    ? recordTabContributions(
        extensionRuntime.data,
        blueprint.data?.blueprint.code,
      ).map((contribution, index) => {
        const key = recordTabKey(contribution.extension_id, contribution.id);
        return {
          key,
          icon: hostIconComponent(contribution.icon),
          label: contributionTitle(contribution),
          overflow: index >= outletCapacities.recordTabs,
          content: openedExtensionTabs.has(key) && (
            <ExtensionUi
              contribution={contribution}
              context={extensionTabContext}
              // A new release is a new frame or Worker mount.
              key={contribution.release_id}
            />
          ),
        };
      })
    : [];
  const headerTarget = blueprint.data
    ? {
        blueprintId: blueprint.data.blueprint.id,
        blueprintVersion: blueprint.data.blueprint.version,
        blueprintCode: blueprint.data.blueprint.code,
        contextId: selectedContextId ?? null,
        recordIds: [recordId],
        canWrite: recordForm.data?.can_write,
        recordTags: recordForm.data
          ? [recordForm.data.record.system_tags ?? []]
          : undefined,
      }
    : undefined;
  usePaletteSurface(
    'record-header',
    blueprint.data && headerTarget
      ? {
          outlet: extensionOutlets.recordHeaderAction,
          runtimeScope: {
            blueprintId: blueprint.data.blueprint.id,
            blueprintVersion: blueprint.data.blueprint.version,
          },
          target: headerTarget,
        }
      : undefined,
  );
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
  const actionError = publications.error;
  const contextCodes = useMemo(
    () =>
      new Map(
        (contexts.data ?? []).map((context) => [context.id, context.code]),
      ),
    [contexts.data],
  );
  const openAgent = (conversationId: string | null) => {
    setAgentConversationId(conversationId);
    setAgentPanelOpen(true);
  };
  const client = useQueryClient();
  // Opening a tab reloads what it shows.
  const openTab = (key: RecordPreviewTabKey) => {
    setTab(key);
    onTabChange?.(key);
    void refreshRecordTab(client, recordId, key);
  };
  const showTab = (key: RecordPreviewTabKey) => {
    openTab(key);
    setTabReveal((count) => count + 1);
  };
  const loaded = resolved.data && blueprint.data;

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
                    ? () => setDuplicateOpen(true)
                    : undefined
                }
                onReverse={canReverse ? () => setReverseOpen(true) : undefined}
                canDelete={canDeleteRecords && Boolean(resolved.data)}
                onDelete={() => setDeleteOpen(true)}
                canPublish={canPublish}
                publications={publications}
                extensionActions={
                  blueprint.data &&
                  resolved.data && (
                    <ExtensionActionMenuItems
                      outlet={extensionOutlets.recordHeaderAction}
                      runtimeScope={{
                        blueprintId: blueprint.data.blueprint.id,
                        blueprintVersion: blueprint.data.blueprint.version,
                      }}
                      target={headerTarget!}
                    />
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
                <Box>
                  {/* Names the kind of record; a full page names it in its
                    header's eyebrow instead. */}
                  {compact && (
                    <Typography
                      color="primary"
                      component="p"
                      variant="overline"
                    >
                      <BlueprintLink
                        blueprint={blueprint.data.blueprint}
                        style={{ textDecoration: 'none' }}
                      />
                    </Typography>
                  )}
                  <RecordHeading
                    attributes={blueprint.data.attributes}
                    compact={compact}
                    contextId={selectedContextId}
                    recordId={recordId}
                    values={resolved.data.values}
                    view={blueprint.data.blueprint.views.detail}
                  />
                  {visibleSystemTags(systemTags).length > 0 && (
                    <Box
                      aria-label={t('records.systemAnnotations.tags')}
                      role="group"
                      sx={{ mt: 1 }}
                    >
                      <SystemTagChips tags={systemTags} />
                    </Box>
                  )}
                </Box>
              )}
              <ApiErrorAlert error={actionError} sx={{ mt: 3 }} />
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
              {resolvedRecord && (
                <RecordPreviewTabs
                  onChange={openTab}
                  panelRef={tabPanelRef}
                  tabs={[
                    {
                      key: recordPreviewTabs.data,
                      icon: RecordIcon,
                      label: t('records.recordDataTab'),
                      content: resolved.data &&
                        blueprint.data &&
                        contexts.data && (
                          // A single relationship shows its record within the
                          // field, on the record page and in the Explorer panel.
                          <Box ref={fieldsRef}>
                            <KnownRecordLabelsContext value={knownLabels}>
                              <RelatedRecordPreviewContext.Provider
                                value={contextId ?? null}
                              >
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
                                  formRefreshing={
                                    !recordForm.isFetchedAfterMount
                                  }
                                  statusParentContextIds={statusParentContexts(
                                    contexts.data,
                                    contextId,
                                  )}
                                  statusTransitions={statusTransitions.data}
                                  inlineFieldsRef={inlineFieldsRef}
                                  onContextChange={selectContext}
                                  resolved={resolved.data}
                                  singleColumn={compact}
                                />
                              </RelatedRecordPreviewContext.Provider>
                            </KnownRecordLabelsContext>
                          </Box>
                        ),
                    },
                    ...(showComments
                      ? [
                          {
                            key: recordPreviewTabs.comments,
                            icon: CommentIcon,
                            label: t('comments.title'),
                            count: commentCount.data,
                            countLoading: commentCount.isLoading,
                            content: (
                              <Suspense
                                fallback={
                                  <CircularProgress
                                    aria-label={t('comments.loading')}
                                  />
                                }
                              >
                                <RecordCommentsPanel
                                  key={recordId}
                                  recordId={recordId}
                                />
                              </Suspense>
                            ),
                          },
                        ]
                      : []),
                    {
                      key: recordPreviewTabs.dataQuality,
                      icon: RuleIcon,
                      label: t('rules.recordFindings.title'),
                      content: (
                        <RecordFindingsPanel
                          attributes={blueprint.data?.attributes}
                          blueprintId={resolvedRecord.blueprint_id}
                          blueprintVersion={resolvedRecord.blueprint_version}
                          contextCodes={contexts.data?.map(
                            (context) => context.code,
                          )}
                          onRevealField={revealFindingField}
                          recordId={recordId}
                        />
                      ),
                    },
                    ...(canAskAgent
                      ? [
                          {
                            key: recordPreviewTabs.conversations,
                            icon: AgentIcon,
                            label: t('records.agentConversations.title'),
                            content: (
                              <RecordConversationsPanel
                                key={recordId}
                                contextCodes={contextCodes}
                                onOpen={openAgent}
                                onStart={() => openAgent(null)}
                                recordId={recordId}
                              />
                            ),
                          },
                        ]
                      : []),
                    ...(hasRecordControls
                      ? [
                          {
                            key: recordPreviewTabs.recordControl,
                            icon: RecordControlIcon,
                            label: t('records.recordControls.title'),
                            content: (
                              <RecordControlsPanel
                                attributes={blueprint.data?.attributes ?? []}
                                recordId={recordId}
                              />
                            ),
                          },
                        ]
                      : []),
                    {
                      key: recordPreviewTabs.systemAnnotations,
                      icon: SystemTagIcon,
                      label: t('records.systemAnnotations.title'),
                      content: (
                        <RecordSystemAnnotationsPanel
                          metadata={
                            recordForm.data?.record.system_metadata ?? {}
                          }
                          tags={systemTags}
                        />
                      ),
                    },
                    {
                      key: recordPreviewTabs.exports,
                      icon: ExportIcon,
                      label: t('extensionExports.recordTab'),
                      content: <RecordExportStatusPanel recordId={recordId} />,
                    },
                    ...extensionTabs,
                  ]}
                  value={tab}
                />
              )}
            </FieldRevealContext>
          </RevealFieldContext>
        ),
      })}
      {duplicateOpen && (
        <DuplicateRecordDialog
          blueprint={canCreateRecords ? blueprint.data?.blueprint : undefined}
          recordId={recordId}
          onClose={() => setDuplicateOpen(false)}
          onDuplicated={(copy) => {
            setDuplicateOpen(false);
            onDuplicated(copy);
          }}
        />
      )}
      {reverseOpen && blueprint.data && reversalAttribute && (
        <ReverseRecordDialog
          blueprintCode={blueprint.data.blueprint.code}
          recordId={recordId}
          reversalAttribute={reversalAttribute}
          onClose={() => setReverseOpen(false)}
          onReversed={(reversal) => {
            setReverseOpen(false);
            // Opens the new record, as a duplicate does.
            onDuplicated(reversal);
          }}
        />
      )}
      {deleteOpen && (
        <DeleteRecordDialog
          recordId={recordId}
          onClose={() => setDeleteOpen(false)}
          onDeleted={() => {
            setDeleteOpen(false);
            return onDeleted();
          }}
        />
      )}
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
