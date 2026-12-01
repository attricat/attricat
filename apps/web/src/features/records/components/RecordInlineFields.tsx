import { useMutation, useQueryClient } from '@tanstack/react-query';
import { MovementAppliedNotice } from './MovementAppliedNotice';
import { ReferencedLockNotice } from './ReferencedLockNotice';
import { RelationshipScopeContext } from './relationshipScope';
import { movementManagedCodes } from '../movements';
import {
  changeableInlineAttributes,
  commitsImmediately,
} from '../inlineFields';
import { Box, Button, Stack } from '@mui/material';
import { useEffect, useImperativeHandle, useState, type Ref } from 'react';
import { useTranslation } from 'react-i18next';
import { RotateCcwIcon } from 'lucide-react';
import { checkViolationError } from '../../../api/checkViolations';
import { ApiErrorAlert } from '../../../components/ApiErrorAlert';
import { useViolationText } from '../../../components/useViolationText';
import { useBeforeUnloadWarning } from '../../drafts/useBeforeUnloadWarning';
import {
  EditableRecordLayout,
  EditableRecordSection,
} from '../../views/components/EditableRecordLayout';
import { attributeLabel } from '../recordDisplay';
import { FieldSaveStatus } from './FieldSaveStatus';
import { RecordView } from '../../views/components/RecordView';
import type { ResolvedValue } from '../../views/components/ValueField';
import {
  resolveEditComponent,
  resolveViewComponent,
} from '../../views/components/registry';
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
import { violationFieldErrors } from '../checkViolations';
import {
  entryValidationMessages,
  validateRecordForm,
  valuesForForm,
} from '../recordForm';
import {
  recordSchemaRequiredAttributes,
  headingEditableAttributes,
  smartFillFormFields,
  unplacedEditableAttributes,
} from '../recordFormAttributes';
import { schemaMismatchField } from '../recordFieldSaves';
import { recordFormOptions } from '../queryOptions';
import { savedStatusLocks } from '../status';
import { useRecordFieldSaves } from '../useRecordFieldSaves';
import { useSuffixValues } from '../useSuffixValues';
import { layoutSuffixPaths, type SuffixValues } from '../../views/suffixes';
import { RecordFormAttributeEditor } from './RecordFormAttributeEditor';
import { StatusLockNotice } from './StatusLockNotice';
import { FieldValueAtRest } from './FieldValueAtRest';
import { InlineFieldEditor } from './InlineFieldEditor';
import { ReusableAttributeAttachControl } from './ReusableAttributeAttachControl';
import { UnsavedFieldChangesGuard } from './UnsavedFieldChangesGuard';
import { useLatestCallback } from '../../../components/useLatestCallback';
import { InlineSaveStatus } from './InlineSaveStatus';
import { SaveConflictAlert } from './SaveConflictAlert';
import type { ConflictResolution } from '../constants';
import { resolveAttributeEditor } from '../../extensions/native/attributeEditors';
import { ExtensionAttributeEditor } from '../../extensions/native/ExtensionAttributeEditor';
import { nativeHostKey } from '../../extensions/native/nativeRuntime';
import { useExtensionRuntime } from '../../extensions/useExtensionRuntime';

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
  const { t } = useTranslation();
  const client = useQueryClient();
  const extensionRuntime = useExtensionRuntime();
  const violationText = useViolationText();
  const allAttributes = [...attributes, ...form.reusable_attributes];
  const existingValues = [...form.values, ...form.reusable_values];
  const { changeable, locks, movementInputs, referenceLocked } =
    changeableInlineAttributes(form, allAttributes, {
      contextId,
      defaultContextId,
      statusParentContextIds,
    });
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
  // Values that failed validation and stay with their field, by attribute.
  const [allHeldDrafts, setHeldDrafts] = useState<
    Readonly<Record<string, string>>
  >({});
  // A field that stops being editable, say locked by a status, can't show one.
  const heldDraftCodes = Object.keys(allHeldDrafts).filter((code) =>
    changeableCodes.includes(code),
  );
  const hasHeldDrafts = heldDraftCodes.length > 0;
  const reportHeldDrafts = useLatestCallback((held: boolean) =>
    onHeldDraftsChange?.(held),
  );
  useEffect(() => {
    reportHeldDrafts(hasHeldDrafts);
    return () => reportHeldDrafts(false);
  }, [hasHeldDrafts, reportHeldDrafts]);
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
      setHeldDrafts((held) =>
        Object.fromEntries(
          Object.entries(held).filter(([code]) => !(code in fields)),
        ),
      );
      saves.commitMany(fields);
    },
  }));
  // Leaving would drop changes that are not saved yet.
  useBeforeUnloadWarning(hasPending || saves.saving || hasHeldDrafts);
  // Changes dropped with these fields, for example on opening another
  // record, no longer wait to be saved.
  const reportPending = useLatestCallback((pending: boolean) =>
    onPendingChange?.(pending),
  );
  useEffect(() => () => reportPending(false), [reportPending]);

  const violations = checkViolationError(saves.error);
  const placedViolations = violations
    ? violationFieldErrors(
        violations.violations,
        changeableCodes,
        violationText,
      )
    : undefined;
  const schemaField = schemaMismatchField(saves.error, changeableCodes);
  const serverErrors: Record<string, string> = {
    ...placedViolations?.fieldErrors,
    ...(schemaField && {
      [schemaField.code]: {
        missing: t('records.valueRequired'),
        forbidden: t('records.valueNotAllowed'),
        invalid: t('records.schemaValidationFailed'),
      }[schemaField.reason],
    }),
  };
  // A change only reads as not saved once a save failed; marking fields
  // while a save is in flight would shift the layout under the pointer.
  const fieldErrors = saves.error
    ? Object.fromEntries(
        Object.keys(saves.pending).map((code) => [
          code,
          serverErrors[code] ?? t('records.changeNotSaved'),
        ]),
      )
    : {};
  // Errors no field can show, and violations of fields not on the page.
  const generalError =
    saves.error &&
    !saves.conflict &&
    (Object.keys(serverErrors).length === 0 ||
      (placedViolations?.unplaced.length ?? 0) > 0)
      ? saves.error
      : undefined;

  const resolveConflict = async (resolution: ConflictResolution) => {
    const latest = await client.fetchQuery({
      ...recordFormOptions(recordId),
      staleTime: 0,
    });
    saves.resolveConflict(resolution, {
      savedFields: valuesForForm(
        [...latest.blueprint.attributes, ...latest.reusable_attributes],
        [...latest.values, ...latest.reusable_values],
        contextId,
      ),
      updatedAt: latest.record.updated_at,
    });
  };
  const conflictChoice = useMutation({
    meta: { toast: false },
    mutationFn: resolveConflict,
  });

  const renderEditor = (
    attribute: Attribute,
    component?: ComponentReference | null,
    editorReference?: EditorReference | null,
  ) => {
    if (!changeableCodes.includes(attribute.code)) return null;
    const required = requiredAttributes.includes(attribute.code);
    const editComponent =
      resolveEditComponent(component) ?? editComponents.get(attribute.code);
    const extensionEditor = resolveAttributeEditor(
      extensionRuntime.data,
      editorReference,
      attribute,
    );
    const rules = fieldRules.get(attribute.code);
    const display = resolveViewComponent(component);
    const KeptDisplay = display?.showsWhileEditing
      ? display.valueRenderer
      : undefined;
    // A field whose save failed keeps its editor open to show the error.
    const AtRestDisplay =
      resolveViewComponent(editComponent)?.editsOnRequest &&
      fieldErrors[attribute.code] === undefined
        ? display?.valueRenderer
        : undefined;
    const editor = (
      <InlineFieldEditor
        // View tabs reuse positions, and a draft must not move to another field.
        key={attribute.code}
        heldDraft={allHeldDrafts[attribute.code]}
        immediate={commitsImmediately(attribute, editComponent)}
        onCommit={(value) => saves.commit(attribute.code, value)}
        onHeldDraftChange={(draft) =>
          setHeldDrafts((held) => {
            const next = { ...held };
            if (draft === undefined) delete next[attribute.code];
            else next[attribute.code] = draft;
            return next;
          })
        }
        onRevert={() => saves.revert(attribute.code)}
        renderAtRest={
          AtRestDisplay &&
          (({ value, onEdit }) => (
            <FieldValueAtRest
              attribute={attribute}
              onEdit={onEdit}
              required={required}
            >
              <AtRestDisplay
                attribute={attribute}
                component={component}
                contextId={contextId ?? undefined}
                recordId={recordId}
                value={value}
              />
            </FieldValueAtRest>
          ))
        }
        validate={(value) =>
          validateRecordForm(
            [attribute],
            { [attribute.code]: value },
            requiredAttributes,
            undefined,
            entryValidationMessages(),
            rules ? new Map([[attribute.code, rules]]) : undefined,
          ).fieldErrors[attribute.code]
        }
        value={saves.fields[attribute.code] ?? ''}
      >
        {({ value, error, onChange, onCommit }) => {
          const defaultControl = (
            <RecordFormAttributeEditor
              attribute={attribute}
              component={editComponent}
              contextId={contextId}
              defaultContextId={defaultContextId}
              recordId={recordId}
              existingValues={existingValues}
              fieldErrors={error ? { [attribute.code]: error } : fieldErrors}
              lockedAttributes={locks}
              movementManaged={movementManaged}
              onChange={onChange}
              onRecordUpdated={saves.noteRecordUpdated}
              required={required}
              resolvedValues={resolvedValues}
              statusParentContextIds={statusParentContextIds}
              statusTransitions={statusTransitions}
              value={value}
            />
          );
          // An extension's editor replaces the default control only while
          // it is enabled, granted and healthy.
          return extensionEditor && editorReference ? (
            <ExtensionAttributeEditor
              attribute={attribute}
              contextId={contextId}
              contribution={extensionEditor}
              error={error ?? fieldErrors[attribute.code]}
              fallback={defaultControl}
              key={nativeHostKey(extensionEditor)}
              onChange={onChange}
              onCommit={onCommit}
              recordId={recordId}
              reference={editorReference}
              required={required}
              value={value}
            />
          ) : (
            defaultControl
          );
        }}
      </InlineFieldEditor>
    );
    const status = (
      <FieldSaveStatus
        onHold={saves.holdLastSave}
        onUndo={saves.undoLastSave}
        state={saves.fieldState(attribute.code)}
        undoFields={undoFields}
      />
    );
    return KeptDisplay ? (
      // Leaves room for the editor's label, which rises above its outline.
      <Stack spacing={4} useFlexGap>
        {/* Sits closer to the field above than the layout's gap so it
            reads as part of its own editor. */}
        <Box sx={{ mt: -4 }}>
          <KeptDisplay
            attribute={attribute}
            component={component}
            contextId={contextId ?? undefined}
            recordId={recordId}
            value={resolvedValues[attribute.code]?.value}
          />
        </Box>
        {/* Marks where the field is, to lead to it from the status. */}
        <Box data-field-code={attribute.code} sx={{ position: 'relative' }}>
          {editor}
          {status}
        </Box>
      </Stack>
    ) : (
      <Box data-field-code={attribute.code} sx={{ position: 'relative' }}>
        {editor}
        {status}
      </Box>
    );
  };
  const viewProps = {
    contextId: contextId ?? undefined,
    recordId,
    // Tabs and accordions point to a field whose change was not saved.
    invalidFields: new Set([...Object.keys(fieldErrors), ...heldDraftCodes]),
    renderEditor,
    singleColumn,
    suffixValues,
  };
  const blueprintChangeable = changeable.filter((attribute) =>
    attributes.some((placed) => placed.code === attribute.code),
  );

  return (
    <>
      {(unsaved || hasHeldDrafts) && <UnsavedFieldChangesGuard />}
      {saves.conflict && (
        <SaveConflictAlert
          attributes={changeable.filter(
            (attribute) => attribute.code in saves.pending,
          )}
          disabled={conflictChoice.isPending}
          latest={latestFields}
          onResolve={(resolution) => conflictChoice.mutate(resolution)}
          pending={saves.pending}
        />
      )}
      {saves.conflict && (
        <ApiErrorAlert error={conflictChoice.error} sx={{ mb: 2 }} />
      )}
      {generalError && (
        <ApiErrorAlert
          action={
            unsaved && (
              <Button
                color="inherit"
                onClick={saves.retry}
                size="small"
                startIcon={<RotateCcwIcon />}
              >
                {t('errors.retry')}
              </Button>
            )
          }
          error={generalError}
          violations={placedViolations?.unplaced}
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
            attributes={allAttributes}
            locks={savedStatusLocks(
              allAttributes,
              existingValues,
              contextId,
              statusParentContextIds,
            )}
            contextId={contextId}
            recordId={recordId}
            transitions={statusTransitions}
            updatedAt={form.record.updated_at}
          />
        )}
        {form.can_write && (
          <MovementAppliedNotice
            attributes={attributes}
            inputs={movementInputs}
            saved={new Set(existingValues.map((value) => value.attribute_code))}
          />
        )}
        {form.can_write && (
          <ReferencedLockNotice
            attributes={attributes}
            locked={referenceLocked}
          />
        )}
        <InlineSaveStatus
          pendingCodes={Object.keys(saves.pending)}
          savedAny={saves.savedAny}
          saving={saves.saving}
        />
        <RelationshipScopeContext value={saves.fields}>
          <Box>
            <EditableRecordLayout
              {...viewProps}
              attributes={attributes}
              fallbackVisibilityScope="detail"
              headingAttributes={headingEditableAttributes(
                blueprintChangeable,
                view,
              )}
              otherAttributes={unplacedEditableAttributes(
                blueprintChangeable,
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
