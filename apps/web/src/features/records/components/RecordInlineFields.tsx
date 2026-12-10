import { RelationshipScopeContext } from './relationshipScope';
import { movementManagedCodes } from '../movements';
import { changeableInlineAttributes } from '../inlineFields';
import { Box } from '@mui/material';
import { useEffect, useImperativeHandle, type Ref } from 'react';
import { useTranslation } from 'react-i18next';
import { RetryButton } from '../../../components/RetryButton';
import { ApiErrorAlert } from '../../../components/ApiErrorAlert';
import { useBeforeUnloadWarning } from '../../drafts/useBeforeUnloadWarning';
import {
  EditableRecordLayout,
  EditableRecordSection,
} from '../../views/components/EditableRecordLayout';
import { attributeLabel } from '../recordDisplay';
import { RecordView } from '../../views/components/RecordView';
import type { ResolvedValue } from '../../views/components/ValueField';
import { resolveEditComponent } from '../../views/components/registry';
import {
  viewFieldEditComponents,
  viewFieldEditors,
} from '../../views/viewFieldComponents';
import {
  type Attribute,
  type ComponentReference,
  type EditorReference,
  type RecordFormResponse,
  type StatusTransitionAccess,
} from '../api';
import { valuesForForm } from '../recordForm';
import {
  recordSchemaRequiredAttributes,
  headingEditableAttributes,
  smartFillFormFields,
  unplacedEditableAttributes,
} from '../recordFormAttributes';
import { savedStatusLocks } from '../status';
import { FieldLocksContext, fieldLockReasons } from '../fieldLocks';
import { useCanOn } from '../../auth/useCan';
import { accessTargetKinds, capabilities } from '../../auth/capabilities';
import { useConflictChoice, useRecordFieldSaves } from '../useRecordFieldSaves';
import { useSuffixValues } from '../useSuffixValues';
import { layoutSuffixPaths, type SuffixValues } from '../../views/suffixes';
import { StatusLockNotice } from './StatusLockNotice';
import { ReusableAttributeAttachControl } from './ReusableAttributeAttachControl';
import { UnsavedFieldChangesGuard } from './UnsavedFieldChangesGuard';
import { useLatestCallback } from '../../../components/useLatestCallback';
import { RecordInlineField } from './RecordInlineField';
import { useHeldDrafts } from '../useHeldDrafts';
import { useInlineSaveErrors } from '../useInlineSaveErrors';
import { InlineSaveStatus } from './InlineSaveStatus';
import { RecordSaveConflict } from './RecordSaveConflict';

type Props = {
  recordId: string;
  form: RecordFormResponse;
  attributes: readonly Attribute[];
  contextId: string | null;
  defaultContextId: string | null;
  statusParentContextIds: readonly string[];
  statusTransitions?: readonly StatusTransitionAccess[];
  resolvedValues: Record<string, ResolvedValue>;
  reusableResolvedValues: Record<string, ResolvedValue>;
  /** The saved record's suffix values in this context. */
  suffixValues?: SuffixValues;
  view: RecordFormResponse['blueprint']['blueprint']['views']['detail'];
  /** Reports whether changes are waiting to be saved in this context. */
  onPendingChange?: (pending: boolean) => void;
  /** Reports whether a field keeps a value that cannot be saved as it is. */
  onHeldDraftsChange?: (held: boolean) => void;
  /** Lays the view out in one column, as in a narrow panel. */
  singleColumn?: boolean;
  /**
   * The form is a cached copy still being refreshed: its controls show but
   * accept no input, so it never becomes the baseline of a save.
   */
  refreshing?: boolean;
};

export type RecordInlineFieldsHandle = {
  /** Current field values, including changes that are not saved yet. */
  getDraftValues: () => Record<string, string>;
  /** Saves Smart Fill suggestions for editable fields as one change. */
  applySmartFillValues: (values: Record<string, string>) => void;
};

/**
 * The record's detail view with every field the user may change rendered as
 * an always-editable control. Each committed field saves on its own.
 */
export const RecordInlineFields = ({
  ref,
  recordId,
  form,
  attributes,
  contextId,
  defaultContextId,
  statusParentContextIds,
  statusTransitions = [],
  resolvedValues,
  reusableResolvedValues,
  suffixValues: savedSuffixValues,
  view,
  onPendingChange,
  onHeldDraftsChange,
  singleColumn,
  refreshing = false,
}: Props & { ref?: Ref<RecordInlineFieldsHandle> }) => {
  const { t, i18n } = useTranslation();
  const canUnlock = useCanOn(
    capabilities.recordsUnlock,
    accessTargetKinds.record,
    recordId,
  );
  const allAttributes = [...attributes, ...form.reusable_attributes];
  const existingValues = [...form.values, ...form.reusable_values];
  const { changeable, editable, locks, movementInputs, referenceLocked } =
    changeableInlineAttributes(form, allAttributes, {
      contextId,
      defaultContextId,
      statusParentContextIds,
    });
  const statusLockList = savedStatusLocks(
    allAttributes,
    existingValues,
    contextId,
    statusParentContextIds,
  );
  // Each locked field says why beside its label; a reader sees no locks,
  // since nothing on the page is theirs to change.
  const fieldLocks = form.can_write
    ? fieldLockReasons(
        {
          movementInputs,
          savedCodes: new Set(
            existingValues.map((value) => value.attribute_code),
          ),
          referenceLocked,
          statusLocks: statusLockList,
          transitions: statusTransitions,
          canUnlock,
        },
        t,
        i18n.language,
      )
    : new Map<string, string>();
  const movements = form.blueprint.blueprint.movements;
  const movementManaged = movementManagedCodes(movements);
  const changeableCodes = changeable.map((attribute) => attribute.code);
  const editComponents = viewFieldEditComponents(view);
  const fieldRules = viewFieldEditors(editComponents, changeable);
  // The record schema only applies to values in the default context.
  const requiredAttributes =
    contextId === defaultContextId
      ? recordSchemaRequiredAttributes(form.blueprint.blueprint.record_schema)
      : [];
  const latestFields = valuesForForm(allAttributes, existingValues, contextId);
  const heldDrafts = useHeldDrafts(changeableCodes, onHeldDraftsChange);
  const saves = useRecordFieldSaves({
    recordId,
    contextId,
    attributes: changeable,
    savedFields: latestFields,
    updatedAt: form.record.updated_at,
    fieldRules,
    onPendingChange,
  });
  // A changed relationship shows its new target's units before it is saved.
  const suffixValues = useSuffixValues({
    blueprint: form.blueprint.blueprint,
    paths: layoutSuffixPaths(view),
    contextId,
    saved: savedSuffixValues,
    savedFields: latestFields,
    fields: saves.fields,
  });
  const hasPending = Object.keys(saves.pending).length > 0;
  const undoFields = saves.lastSaveFields.map((code) => {
    const attribute = allAttributes.find((item) => item.code === code);
    return attribute ? attributeLabel(attribute) : code;
  });
  // Pending changes left after a failed or conflicting save; leaving the
  // record drops them. Changes still being saved finish on their own.
  const unsaved = hasPending && !saves.saving;
  useImperativeHandle(ref, () => ({
    getDraftValues: () => ({ ...saves.fields }),
    applySmartFillValues: (values) => {
      const fields = smartFillFormFields(changeable, values);
      if (Object.keys(fields).length === 0) return;
      // A field hidden in another view tab can't replace its own held value.
      heldDrafts.forget(Object.keys(fields));
      saves.commitMany(fields);
    },
  }));
  // Leaving would drop changes that are not saved yet.
  useBeforeUnloadWarning(hasPending || saves.saving || heldDrafts.hasDrafts);
  // Changes dropped with these fields, for example on opening another
  // record, no longer wait to be saved.
  const reportPending = useLatestCallback((pending: boolean) =>
    onPendingChange?.(pending),
  );
  useEffect(() => () => reportPending(false), [reportPending]);

  const { fieldErrors, generalError, unplacedViolations } = useInlineSaveErrors(
    saves,
    changeableCodes,
  );
  const conflictChoice = useConflictChoice(
    recordId,
    contextId,
    saves.resolveConflict,
  );

  const renderEditor = (
    attribute: Attribute,
    component?: ComponentReference | null,
    editorReference?: EditorReference | null,
  ) => {
    if (!changeableCodes.includes(attribute.code)) return null;
    return (
      <RecordInlineField
        attribute={attribute}
        component={component}
        contextId={contextId}
        defaultContextId={defaultContextId}
        editComponent={
          resolveEditComponent(component) ?? editComponents.get(attribute.code)
        }
        editorReference={editorReference}
        existingValues={existingValues}
        fieldErrors={fieldErrors}
        heldDraft={heldDrafts.drafts[attribute.code]}
        lockedAttributes={locks}
        movementManaged={movementManaged}
        onHeldDraftChange={(draft) => heldDrafts.hold(attribute.code, draft)}
        recordId={recordId}
        requiredAttributes={requiredAttributes}
        resolvedValues={resolvedValues}
        rules={fieldRules.get(attribute.code)}
        saves={saves}
        statusParentContextIds={statusParentContextIds}
        statusTransitions={statusTransitions}
        undoFields={undoFields}
      />
    );
  };
  const viewProps = {
    contextId: contextId ?? undefined,
    fieldRows: true,
    recordId,
    // Tabs and accordions point to a field whose change was not saved.
    invalidFields: new Set([...Object.keys(fieldErrors), ...heldDrafts.codes]),
    renderEditor,
    singleColumn,
    suffixValues,
  };
  const ofBlueprint = (items: readonly Attribute[]) =>
    items.filter((item) =>
      attributes.some((attribute) => attribute.code === item.code),
    );

  return (
    <>
      {(unsaved || heldDrafts.hasDrafts) && <UnsavedFieldChangesGuard />}
      {saves.conflict && (
        <RecordSaveConflict
          attributes={changeable}
          choice={conflictChoice}
          errorSx={{ mb: 2 }}
          latest={latestFields}
          saves={saves}
        />
      )}
      {generalError && (
        <ApiErrorAlert
          action={unsaved && <RetryButton onRetry={saves.retry} />}
          error={generalError}
          violations={unplacedViolations}
          sx={{ mb: 2 }}
        />
      )}
      {/* Disabling a fieldset blocks every control in it without restyling
          them, so the fields keep their place when the refresh completes. */}
      <Box
        aria-busy={refreshing}
        component="fieldset"
        disabled={refreshing}
        sx={{ border: 0, m: 0, minWidth: 0, p: 0 }}
      >
        {form.can_write && (
          <StatusLockNotice
            locks={statusLockList}
            contextId={contextId}
            recordId={recordId}
            transitions={statusTransitions}
            updatedAt={form.record.updated_at}
          />
        )}
        <InlineSaveStatus
          pendingCodes={Object.keys(saves.pending)}
          savedAny={saves.savedAny}
          saving={saves.saving}
        />
        <FieldLocksContext value={fieldLocks}>
          <RelationshipScopeContext value={saves.fields}>
            <Box>
              <EditableRecordLayout
                {...viewProps}
                attributes={attributes}
                fallbackVisibilityScope="detail"
                headingAttributes={headingEditableAttributes(
                  ofBlueprint(changeable),
                  view,
                )}
                // A lock turns a field the view leaves out into a value; it
                // does not take it off the page.
                otherAttributes={unplacedEditableAttributes(
                  ofBlueprint(editable),
                  view,
                )}
                values={resolvedValues}
                view={view}
              />
              {form.reusable_attributes.length > 0 && (
                <EditableRecordSection
                  headingLevel="h2"
                  title={t('records.additionalAttributes')}
                >
                  <RecordView
                    {...viewProps}
                    attributes={form.reusable_attributes}
                    values={reusableResolvedValues}
                  />
                </EditableRecordSection>
              )}
            </Box>
          </RelationshipScopeContext>
        </FieldLocksContext>
        {form.can_write && (
          <Box sx={{ mt: 3 }}>
            {/* Attaching changes the record; wait for field saves first. */}
            <ReusableAttributeAttachControl
              disabled={hasPending}
              recordId={recordId}
            />
          </Box>
        )}
      </Box>
    </>
  );
};
