import { Alert, Box, Typography } from '@mui/material';
import {
  useImperativeHandle,
  useMemo,
  useRef,
  useState,
  type Ref,
  type RefObject,
} from 'react';
import { useTranslation } from 'react-i18next';
import { DiscardChangesDialog } from '../../drafts/DiscardChangesDialog';
import type { AttributeContext } from '../../contexts/api';
import { extensionOutlets } from '../../extensions/constants';
import { ExtensionActionButtons } from '../../extensions/ExtensionActions';
import { FieldNotesProvider } from '../../extensions/fieldNotes';
import { RecordView } from '../../views/components/RecordView';
import { recordHeadingComponentId } from '../../views/components/blocks/RecordHeadingDefinition';
import type {
  RecordFormResponse,
  getBlueprintRevision,
  getResolvedRecordPreview,
  StatusTransitionAccess,
} from '../api';
import { FieldDiagnosticsContext } from '../fieldDiagnostics';
import { useBlueprintFieldDiagnostics } from '../useBlueprintFieldDiagnostics';
import { RecordContextPicker } from './RecordContextPicker';
import {
  RecordInlineFields,
  type RecordInlineFieldsHandle,
} from './RecordInlineFields';
import { usePaletteSurface } from '../../extensions/actionPaletteStore';
import { LoadingSpinner } from '../../../components/LoadingState';

type Props = {
  blueprint: Awaited<ReturnType<typeof getBlueprintRevision>>;
  contextId?: string;
  contexts: readonly AttributeContext[];
  defaultContextId: string | null;
  recordId: string;
  /** The editable form; values are shown read-only only if it fails to load. */
  form?: RecordFormResponse;
  /** No form has arrived yet; the fields wait for it instead of swapping. */
  formPending?: boolean;
  /** `form` is a cached copy that the opening refresh has not replaced yet. */
  formRefreshing?: boolean;
  inlineFieldsRef?: Ref<RecordInlineFieldsHandle>;
  statusParentContextIds: readonly string[];
  statusTransitions?: readonly StatusTransitionAccess[];
  onContextChange: (contextId: string) => void;
  /** Receives the switch that waits for unsaved changes, for other controls. */
  changeContextRef?: Ref<(contextId: string) => void>;
  resolved: Awaited<ReturnType<typeof getResolvedRecordPreview>>;
  /** Lays the view out in one column, as in a narrow panel. */
  singleColumn?: boolean;
  /**
   * Leaves out the fields, for a blueprint whose extension tab replaces its
   * Data tab; the context picker and record actions stay.
   */
  fieldsHidden?: boolean;
};

/** Resolved attribute values of a record for the selected context. */
export const RecordPreviewContent = ({
  blueprint,
  contextId,
  contexts,
  defaultContextId,
  recordId,
  form,
  formPending = false,
  formRefreshing = false,
  inlineFieldsRef,
  statusParentContextIds,
  statusTransitions,
  onContextChange,
  changeContextRef,
  resolved,
  singleColumn,
  fieldsHidden = false,
}: Props) => {
  const { t } = useTranslation();
  // Switching context would drop changes that are not saved yet, and
  // choosing another context is often what commits the last edit. The choice
  // waits for those changes to save rather than being lost to a disabled tab.
  const hasPendingChanges = useRef(false);
  const queuedContextId = useRef<string>(undefined);
  // A value that failed validation is never sent, so there is nothing to wait
  // for: the choice asks instead of going ahead or happening much later.
  const hasHeldDrafts = useRef(false);
  const [confirmingContextId, setConfirmingContextId] = useState<string>();
  const changeContext = (nextContextId: string) => {
    if (hasHeldDrafts.current) setConfirmingContextId(nextContextId);
    else if (hasPendingChanges.current) queuedContextId.current = nextContextId;
    else onContextChange(nextContextId);
  };
  useImperativeHandle(changeContextRef, () => changeContext);
  const pendingChanged = (pending: boolean) => {
    hasPendingChanges.current = pending;
    const queued = queuedContextId.current;
    if (pending || queued === undefined) return;
    queuedContextId.current = undefined;
    onContextChange(queued);
  };
  const shownContextId = contextId ?? defaultContextId ?? undefined;
  const diagnostics = useBlueprintFieldDiagnostics({
    attributes: blueprint.attributes,
    recordSchema: blueprint.blueprint.record_schema,
    definition: blueprint.blueprint.definition,
    revision: blueprint.blueprint,
    record: {
      id: recordId,
      contextCode: contexts.find((context) => context.id === shownContextId)
        ?.code,
      contextId: shownContextId,
    },
  });
  const runtimeScope = {
    blueprintId: blueprint.blueprint.id,
    blueprintVersion: blueprint.blueprint.version,
  };
  // Stable while the form is, so the field notes built on it are too.
  const recordTags = useMemo(
    () => (form ? [form.record.system_tags ?? []] : undefined),
    [form],
  );
  const recordActionTarget = {
    blueprintId: blueprint.blueprint.id,
    blueprintVersion: blueprint.blueprint.version,
    blueprintCode: blueprint.blueprint.code,
    contextId: contextId ?? null,
    recordIds: [recordId],
    canWrite: form?.can_write,
    recordTags,
  };
  usePaletteSurface('record-action', {
    outlet: extensionOutlets.recordAction,
    runtimeScope,
    target: recordActionTarget,
  });
  return (
    <>
      <DiscardChangesDialog
        description={t('records.unsavedFieldChangesDescription')}
        discardLabel={t('drafts.discardAndLeave')}
        onDiscard={() => {
          if (confirmingContextId !== undefined)
            onContextChange(confirmingContextId);
          setConfirmingContextId(undefined);
        }}
        onKeep={() => setConfirmingContextId(undefined)}
        open={confirmingContextId !== undefined}
        title={t('records.unsavedFieldChangesTitle')}
      />
      <FieldDiagnosticsContext value={diagnostics}>
        <FieldNotesProvider
          conditions={recordActionTarget}
          contextId={contextId ?? null}
          recordId={recordId}
          runtimeScope={runtimeScope}
        >
          <RecordContextPicker
            contexts={contexts}
            onChange={changeContext}
            value={contextId ?? ''}
          />
          {fieldsHidden ? null : (
            <RecordFields
              blueprint={blueprint}
              contextId={contextId}
              contexts={contexts}
              defaultContextId={defaultContextId}
              form={form}
              formPending={formPending}
              formRefreshing={formRefreshing}
              hasHeldDraftsRef={hasHeldDrafts}
              inlineFieldsRef={inlineFieldsRef}
              onPendingChange={pendingChanged}
              recordId={recordId}
              resolved={resolved}
              singleColumn={singleColumn}
              statusParentContextIds={statusParentContextIds}
              statusTransitions={statusTransitions}
            />
          )}
        </FieldNotesProvider>
      </FieldDiagnosticsContext>
      {/* Set apart from the fields above; collapses without contributions. */}
      <Box sx={{ mt: fieldsHidden ? 2 : 6, '&:empty': { display: 'none' } }}>
        <ExtensionActionButtons
          outlet={extensionOutlets.recordAction}
          runtimeScope={runtimeScope}
          target={recordActionTarget}
        />
      </Box>
    </>
  );
};

/** The record's fields for the selected context, editable once its form loads. */
const RecordFields = ({
  blueprint,
  contextId,
  contexts,
  defaultContextId,
  form,
  formPending = false,
  formRefreshing = false,
  hasHeldDraftsRef,
  inlineFieldsRef,
  onPendingChange,
  recordId,
  resolved,
  singleColumn,
  statusParentContextIds,
  statusTransitions,
}: Pick<
  Props,
  | 'blueprint'
  | 'contextId'
  | 'contexts'
  | 'defaultContextId'
  | 'form'
  | 'formPending'
  | 'formRefreshing'
  | 'inlineFieldsRef'
  | 'recordId'
  | 'resolved'
  | 'singleColumn'
  | 'statusParentContextIds'
  | 'statusTransitions'
> & {
  hasHeldDraftsRef: RefObject<boolean>;
  onPendingChange: (pending: boolean) => void;
}) => {
  const { t } = useTranslation();
  return (
    <>
      {form && contextId && contextId !== defaultContextId && (
        // Says whose values the fields change, and where the rest come from.
        <Alert severity="info" sx={{ mt: 2 }}>
          {t('records.editingContext', {
            context:
              contexts.find((context) => context.id === contextId)?.code ??
              contextId,
          })}
        </Alert>
      )}
      {form ? (
        <RecordInlineFields
          key={`${recordId}:${contextId ?? ''}`}
          attributes={blueprint.attributes}
          contextId={contextId ?? null}
          defaultContextId={defaultContextId}
          recordId={recordId}
          form={form}
          ref={inlineFieldsRef}
          onHeldDraftsChange={(held) => {
            hasHeldDraftsRef.current = held;
          }}
          onPendingChange={onPendingChange}
          refreshing={formRefreshing}
          resolvedValues={resolved.values}
          reusableResolvedValues={resolved.reusable_values ?? {}}
          suffixValues={resolved.suffix_values}
          singleColumn={singleColumn}
          statusParentContextIds={statusParentContextIds}
          statusTransitions={statusTransitions}
          view={blueprint.blueprint.views.detail}
        />
      ) : formPending ? (
        <LoadingSpinner label={t('records.loadingFields')} sx={{ mt: 3 }} />
      ) : (
        <>
          <RecordView
            attributes={blueprint.attributes}
            fallbackVisibilityScope="detail"
            contextId={contextId}
            recordId={recordId}
            values={resolved.values}
            view={blueprint.blueprint.views.detail}
            singleColumn={singleColumn}
            skipComponentId={recordHeadingComponentId}
            suffixValues={resolved.suffix_values}
          />
          {(resolved.reusable_attributes?.length ?? 0) > 0 && (
            <Box component="section" sx={{ mt: 4 }}>
              <Typography component="h2" variant="h6">
                {t('records.additionalAttributes')}
              </Typography>
              <RecordView
                attributes={resolved.reusable_attributes}
                contextId={contextId}
                recordId={recordId}
                singleColumn={singleColumn}
                values={resolved.reusable_values ?? {}}
              />
            </Box>
          )}
        </>
      )}
    </>
  );
};
