import { VIEW_EDIT_LAYOUT_SPACING } from '../../views/constants';
import { movementManagedCodes, movementTargetFilledCodes } from '../movements';
import { useForm, useStore } from '@tanstack/react-form';
import { Paper, Stack } from '@mui/material';
import type {
  Attribute,
  BlueprintWithAttributes,
  FormAttributeValue,
  ViewDefinition,
} from '../api';
import {
  missingRequiredAttributes,
  serializeAttributeValues,
  valuesForForm,
} from '../recordForm';
import { relationshipTargetsForForm } from '../relationshipFormValues';
import {
  changedFieldCodes,
  clearedFieldCodes,
  fieldErrorItems,
  hasQueuedFiles,
  visibleFieldErrors,
} from '../recordFormChanges';
import { firstInFieldOrder, recordFormStatus } from '../recordFormStatus';
import {
  recordFormLayout,
  withFillableReadonlyAttributes,
} from '../recordFormAttributes';
import {
  viewFieldEditComponents,
  viewFieldEditors,
} from '../../views/viewFieldComponents';
import { DraftRestoreDialog } from '../../drafts/DraftRestoreDialog';
import { useRecordFormDraft, type RecordFormDraft } from './useRecordFormDraft';
import type { StagedIncomingDraft } from '../../views/stagedIncoming';
import type { MigrationFieldReview } from '../migrationReview';
import {
  forwardRef,
  useEffect,
  useImperativeHandle,
  useMemo,
  useRef,
  useState,
  type KeyboardEvent,
  type ReactNode,
} from 'react';
import { useTranslation } from 'react-i18next';
import { attributeValueTypes } from '../valueTypes';
import { RecordBlueprintSelect } from './RecordBlueprintSelect';
import {
  RecordFormActions,
  RecordFormBlueprintChoice,
  RecordFormErrors,
  RecordFormStatusLink,
} from './RecordFormSections';
import { useServerFieldErrors } from './useServerFieldErrors';
import { useRecordFormValidation } from './useRecordFormValidation';
import { ChangeBlueprintDialog } from './ChangeBlueprintDialog';
import { RecordFormFields } from './RecordFormFields';
import { useFieldReveal } from '../../views/fieldReveal';
import { useFormErrorsFocus } from './useFormErrorsFocus';
import { settleNativeHosts } from '../../extensions/native/nativeRuntime';
import { useQueuedFileUploadsContext } from '../../files/queuedFileUploads';
import { useInitialFocus } from '../../../components/initialFocus';
import { type FormErrorSummaryItem } from '../../../components/FormErrorSummary';
import { UnsavedChangesGuard } from '../../drafts/UnsavedChangesGuard';
import { useBlueprintFieldDiagnostics } from '../useBlueprintFieldDiagnostics';
import { migrationReviewSelector, recordFormPadding } from '../constants';
import { useRecordFormSuggestions } from './useFormSuggestions';
import { useSuffixValues } from '../useSuffixValues';
import { layoutSuffixPaths } from '../../views/suffixes';

export type RecordFormHandle = {
  /** Removes the persisted draft after a confirmed save. */
  clearDraft: () => void;
};

// Creating and migrating a record have no saved status edges, parent
// contexts or resolved values to show.
const noStatusParentContextIds: readonly string[] = [];
const noStatusTransitions: readonly [] = [];
const noResolvedValues = {};
const noAttributes: readonly Attribute[] = [];
const noPendingConfirmations: readonly FormErrorSummaryItem[] = [];

type RecordFormProps = {
  expectedUpdatedAt?: string;
  blueprint?: BlueprintWithAttributes;
  draft?: RecordFormDraft;
  initialValues?: ReturnType<typeof valuesForForm>;
  contextId?: string | null;
  defaultContextId?: string | null;
  existingValues?: FormAttributeValue[];
  isLoadingBlueprint?: boolean;
  /** The entered values are being saved. */
  isSubmitting?: boolean;
  showAllAttributes?: boolean;
  /** Lays out every editable field instead of the blueprint's detail view. */
  layout?: ViewDefinition;
  migrationReviews?: Readonly<Record<string, MigrationFieldReview>>;
  /**
   * Choices made outside the fields that must be confirmed before submitting.
   * Each `id` matches a `data-field-code` element in `children` to go to.
   */
  pendingConfirmations?: readonly FormErrorSummaryItem[];
  /** Shown above the fields, inside the form. */
  children?: ReactNode;
  requiredAttributes?: readonly string[];
  /** Load or save failure; check violations are placed on their fields. */
  error?: Error | null;
  onLoadBlueprint?: (code: string, version?: number) => void;
  lockedBlueprint?: boolean;
  onCancel: () => void;
  /** Lets the user go back to choosing a blueprint. */
  onChangeBlueprint?: () => void;
  /** Offers a second submit that keeps the form open for the next record. */
  addAnotherLabel?: string;
  /** Extra buttons placed before Cancel in the action bar. */
  extraActions?: ReactNode;
  /** Asks before an in-app navigation drops entered values; needs a router. */
  guardUnsavedChanges?: boolean;
  /**
   * Records entered to link to the new record, kept in its draft and
   * restored with it.
   */
  relatedDraft?: {
    value: StagedIncomingDraft;
    restore: (value: StagedIncomingDraft) => void;
  };
  onSubmit: (input: {
    expected_updated_at?: string;
    values: ReturnType<typeof serializeAttributeValues>;
    relationships: ReturnType<typeof relationshipTargetsForForm>;
    /** Attributes the user emptied, which `values` can't say by leaving out. */
    clearedAttributes: string[];
    addAnother: boolean;
  }) => void;
  submitLabel: string;
};

/**
 * Enters a new record's values, or the values of a record being migrated to
 * another blueprint version. Existing records are edited inline instead.
 */
export const RecordForm = forwardRef<RecordFormHandle, RecordFormProps>(
  (
    {
      blueprint: givenBlueprint,
      expectedUpdatedAt,
      draft: draftOptions,
      initialValues = {},
      contextId = null,
      defaultContextId = null,
      existingValues = [],
      isLoadingBlueprint = false,
      isSubmitting = false,
      showAllAttributes: showAllProp = false,
      layout,
      migrationReviews = {},
      pendingConfirmations = noPendingConfirmations,
      children,
      requiredAttributes = [],
      error,
      onLoadBlueprint,
      lockedBlueprint = false,
      onCancel,
      onChangeBlueprint,
      addAnotherLabel,
      extraActions,
      guardUnsavedChanges = false,
      relatedDraft,
      onSubmit,
      submitLabel,
    },
    ref,
  ) => {
    const { t } = useTranslation();
    // A versioned editing session keeps values and its concurrency token from
    // the same snapshot. Refetches must not silently rebase unsaved edits.
    const [baseline] = useState({
      fields: initialValues,
      values: existingValues,
      version: expectedUpdatedAt,
    });
    const blueprint = useMemo(
      () =>
        givenBlueprint &&
        withFillableReadonlyAttributes(givenBlueprint, baseline.values),
      [givenBlueprint, baseline.values],
    );
    const initialFields =
      expectedUpdatedAt === undefined ? initialValues : baseline.fields;
    const savedValues = baseline.values;
    const [fieldErrors, setFieldErrors] = useState<Record<string, string>>({});
    // Fields the user has changed; others show their errors only once a save
    // is attempted, as the action bar does.
    const [touchedCodes, setTouchedCodes] = useState<ReadonlySet<string>>(
      () => new Set(),
    );
    const markTouched = (codes: readonly string[]) =>
      setTouchedCodes((current) =>
        codes.every((code) => current.has(code))
          ? current
          : new Set([...current, ...codes]),
      );
    const [formError, setFormError] = useState<string>();
    // Records are entered with the detail layout; each display component
    // edits with its paired edit component.
    const detailView = blueprint?.blueprint.views.detail;
    // A given layout places every field itself, like showing them all.
    const showAllAttributes = showAllProp || layout !== undefined;
    const shownView = layout ?? (showAllAttributes ? undefined : detailView);
    const fieldComponents = viewFieldEditComponents(detailView);
    const {
      editableAttributes,
      fieldOrder,
      headingFields,
      lockedAttributes,
      otherAttributes,
      requiredCodes,
      submittedAttributes,
    } = recordFormLayout({
      blueprint,
      contextId,
      defaultContextId,
      requiredAttributes,
      savedValues,
      showAllAttributes,
      shownView,
    });
    const fieldEditors = viewFieldEditors(fieldComponents, editableAttributes);
    // Files queued while creating a record are submitted with it, so they
    // count toward required file attributes.
    const queuedFiles = useQueuedFileUploadsContext()?.pending;
    const fileCounts = useMemo(
      () =>
        queuedFiles &&
        Object.fromEntries(
          Object.entries(queuedFiles).map(([code, items]) => [
            code,
            items.length,
          ]),
        ),
      [queuedFiles],
    );
    const {
      fieldErrors: serverFieldErrors,
      markEdited,
      unplaced: unplacedViolations,
    } = useServerFieldErrors(
      error,
      editableAttributes.map((attribute) => attribute.code),
    );
    // The blueprint picker comes first; once a blueprint loads, its first
    // field, or in a migration the first field to review. A failed save
    // leaves focus where it is.
    const formRef = useInitialFocus<HTMLFormElement>(
      isLoadingBlueprint
        ? null
        : blueprint
          ? `${blueprint.blueprint.id}:${blueprint.blueprint.version}`
          : lockedBlueprint
            ? null
            : '',
      migrationReviewSelector,
    );
    // Opens the tab or accordion holding a field and focuses it.
    const { request: revealRequest, reveal: revealField } =
      useFieldReveal(formRef);
    // The record is not saved yet, so its fields have no findings or values.
    const diagnostics = useBlueprintFieldDiagnostics({
      attributes: blueprint?.attributes ?? noAttributes,
      recordSchema: blueprint?.blueprint.record_schema,
      definition: blueprint?.blueprint.definition,
      revision: blueprint?.blueprint,
    });
    const { errorsRef, focusErrors } = useFormErrorsFocus();
    const validateRecordFields = useRecordFormValidation({
      blueprint,
      contextId,
      defaultContextId,
      editableAttributes,
      fieldEditors,
      fileCounts,
      isNewRecord: expectedUpdatedAt === undefined,
      requiredCodes,
      savedValues,
    });
    const validateFields = (fields: Record<string, string>) => {
      const validation = validateRecordFields(fields);
      if (!blueprint) return validation;
      setFieldErrors(validation.fieldErrors);
      setFormError(validation.formError);
      return validation;
    };
    // The submit button that was used, read when the form submits.
    const addAnother = useRef(false);
    const settling = useRef(false);
    const busy = isLoadingBlueprint || isSubmitting;
    const [submitAttempted, setSubmitAttempted] = useState(false);
    const [confirmingBlueprintChange, setConfirmingBlueprintChange] =
      useState(false);
    const form = useForm({
      defaultValues: {
        blueprintCode: blueprint?.blueprint.code ?? '',
        fields: initialFields,
      },
      onSubmit: ({ value }) => {
        if (busy) return;
        if (!blueprint) {
          onLoadBlueprint?.(value.blueprintCode);
          return;
        }
        setSubmitAttempted(true);
        const validation = validateFields(value.fields);
        if (
          pendingConfirmations.length > 0 ||
          Object.keys(validation.fieldErrors).length > 0 ||
          validation.formError
        ) {
          // Confirmations are shown above the fields, so they come first.
          const first =
            pendingConfirmations[0]?.id ??
            firstInFieldOrder(fieldOrder, Object.keys(validation.fieldErrors));
          if (first) revealField(first);
          else focusErrors();
          return;
        }
        onSubmit({
          addAnother: addAnother.current,
          ...(baseline.version
            ? { expected_updated_at: baseline.version }
            : {}),
          values: serializeAttributeValues(
            submittedAttributes,
            value.fields,
            contextId,
            fieldEditors,
          ),
          relationships: relationshipTargetsForForm(
            submittedAttributes,
            value.fields,
            contextId,
          ),
          clearedAttributes: clearedFieldCodes(
            submittedAttributes,
            initialFields,
            value.fields,
          ),
        });
      },
    });

    const fields = useStore(form.store, (state) => state.values.fields);
    const getFields = () => form.state.values.fields;
    const {
      suggestions,
      suggestDefaults,
      assistFieldChanged,
      suggestionNotes,
    } = useRecordFormSuggestions({
      blueprint,
      contextId,
      // A migration moves saved values; only a new record takes defaults
      // and assists.
      enabled: expectedUpdatedAt === undefined,
      getFields,
      setFields: (nextFields) => {
        validateFields(nextFields);
        form.setFieldValue('fields', nextFields);
      },
    });
    // Units of number fields, read from the relationships chosen so far.
    const suffixValues = useSuffixValues({
      blueprint: blueprint?.blueprint,
      paths: layoutSuffixPaths(detailView),
      contextId,
      fields,
    });
    // A form can start with a relationship chosen, such as one created from
    // a relationship picker; its defaults show once the blueprint loads.
    const startingDefaultsFor = useRef<string>(undefined);
    useEffect(() => {
      const revision =
        blueprint && `${blueprint.blueprint.id}:${blueprint.blueprint.version}`;
      if (!blueprint || startingDefaultsFor.current === revision) return;
      startingDefaultsFor.current = revision;
      for (const attribute of blueprint.attributes) {
        const value = form.state.values.fields[attribute.code];
        if (
          attribute.value_type === attributeValueTypes.relationship &&
          value
        ) {
          suggestDefaults(attribute, value);
          // An assist watching it runs as if the user had chosen it.
          assistFieldChanged(attribute.code);
        }
      }
    });
    const {
      changed: formChanged,
      draft,
      restore: restoredDraft,
    } = useRecordFormDraft({
      editableAttributes,
      fields,
      initialFields,
      options: draftOptions,
      ready: Boolean(blueprint),
      related: relatedDraft?.value,
    });

    const restoreDraft = () => {
      const restored = restoredDraft();
      if (!restored) return;
      relatedDraft?.restore(restored.related);
      const restoredFields = restored.fields;
      const nextFields = { ...form.state.values.fields, ...restoredFields };
      markTouched(Object.keys(restoredFields));
      validateFields(nextFields);
      form.setFieldValue('fields', nextFields);
    };

    useImperativeHandle(ref, () => ({ clearDraft: draft.clear }));

    // Required unless the server fills it from the target the user picked.
    const filledByTarget = movementTargetFilledCodes(
      blueprint?.blueprint.movements,
      fields,
    );
    const requiredNow = new Set(
      [...requiredCodes].filter((code) => !filledByTarget.has(code)),
    );
    const missingRequired = missingRequiredAttributes(
      submittedAttributes,
      fields,
      requiredNow,
      fileCounts,
    );
    const allFieldErrors = visibleFieldErrors({
      fieldErrors,
      fileCounts,
      serverFieldErrors,
      submitAttempted,
      touchedCodes,
    });
    const errorItems = [
      ...pendingConfirmations,
      ...fieldErrorItems(editableAttributes, fieldOrder, allFieldErrors),
    ];
    // A save the server rejected goes to its first misplaced field, or to the
    // errors above the form. An error present on mount, such as a failed
    // blueprint load, is only shown.
    const handledError = useRef(error);
    useEffect(() => {
      if (!error || error === handledError.current) return;
      handledError.current = error;
      const first = firstInFieldOrder(
        fieldOrder,
        Object.keys(serverFieldErrors),
      );
      if (first) revealField(first);
      else focusErrors();
    });

    const filesQueued = hasQueuedFiles(fileCounts);
    const changedCodes = changedFieldCodes(
      editableAttributes,
      initialFields,
      fields,
      fileCounts,
    );
    const editorContext = {
      statusParentContextIds: noStatusParentContextIds,
      disabled: busy,
      contextId,
      defaultContextId,
      existingValues,
      statusSavedValues: savedValues,
      lockedAttributes,
      movementManaged: movementManagedCodes(blueprint?.blueprint.movements),
      statusTransitions: noStatusTransitions,
      fieldErrors: allFieldErrors,
      migrationReviews,
      resolvedValues: noResolvedValues,
      suggestionNotes,
    };
    const submit = async (another: boolean) => {
      if (settling.current) return;
      settling.current = true;
      addAnother.current = another;
      // Typing reaches the form through a Worker round trip.
      await settleNativeHosts();
      settling.current = false;
      void form.handleSubmit();
    };
    // The action bar names what still blocks saving and goes to the first of it.
    const formStatus =
      isLoadingBlueprint || !blueprint
        ? undefined
        : recordFormStatus({
            errorIds: errorItems.map((item) => item.id),
            fieldOrder,
            missingRequiredCodes: missingRequired.map(
              (attribute) => attribute.code,
            ),
            pendingConfirmationIds: pendingConfirmations.map(
              (confirmation) => confirmation.id,
            ),
            submitAttempted,
          });
    const status = formStatus && (
      <RecordFormStatusLink onReveal={revealField} status={formStatus} />
    );

    return (
      <Paper
        component="form"
        noValidate
        ref={formRef}
        onKeyDown={(event: KeyboardEvent<HTMLFormElement>) => {
          if (event.key !== 'Enter' || !(event.ctrlKey || event.metaKey))
            return;
          // Keys bubble from the form's dialogs through their portals.
          if (!event.currentTarget.contains(event.target as Node)) return;
          event.preventDefault();
          if (!busy) void submit(false);
        }}
        onSubmit={(event) => {
          event.preventDefault();
          void submit(false);
        }}
        sx={{ mt: 4, p: recordFormPadding }}
      >
        <ChangeBlueprintDialog
          onChange={() => onChangeBlueprint?.()}
          onDiscard={() => {
            setConfirmingBlueprintChange(false);
            draft.clear();
          }}
          onKeep={() => setConfirmingBlueprintChange(false)}
          open={confirmingBlueprintChange}
        />
        <DraftRestoreDialog
          draft={draft.pending}
          onDiscard={draft.discard}
          onRestore={restoreDraft}
        />
        {guardUnsavedChanges && !busy && (formChanged || filesQueued) && (
          <UnsavedChangesGuard
            description={t('records.unsavedFormDescription')}
            onDiscard={draft.clear}
            title={t('records.unsavedFormTitle')}
          />
        )}
        <Stack spacing={VIEW_EDIT_LAYOUT_SPACING}>
          <RecordFormErrors
            error={error}
            errorItems={errorItems}
            formError={formError}
            onSelect={revealField}
            ref={errorsRef}
            submitAttempted={submitAttempted}
            violations={unplacedViolations}
          />
          {children}
          <RecordFormBlueprintChoice
            blueprint={blueprint}
            busy={busy}
            isLoading={isLoadingBlueprint}
            onChange={
              onChangeBlueprint && !lockedBlueprint
                ? () =>
                    formChanged || filesQueued
                      ? setConfirmingBlueprintChange(true)
                      : onChangeBlueprint()
                : undefined
            }
            picker={
              !lockedBlueprint && (
                <form.Field name="blueprintCode">
                  {(field) => (
                    <RecordBlueprintSelect
                      onChange={field.handleChange}
                      value={field.state.value}
                    />
                  )}
                </form.Field>
              )
            }
          />
          {blueprint && (
            <form.Field name="fields">
              {(field) => {
                const handleFieldChange = (
                  attribute: Attribute,
                  nextValue: string,
                ) => {
                  const nextFields = {
                    ...field.state.value,
                    [attribute.code]: nextValue,
                  };
                  markEdited(attribute.code);
                  markTouched([attribute.code]);
                  validateFields(nextFields);
                  field.handleChange(nextFields);
                  if (attribute.value_type === attributeValueTypes.relationship)
                    suggestDefaults(attribute, nextValue);
                  else suggestions.markEdited(attribute.code);
                  assistFieldChanged(attribute.code);
                };
                return (
                  <RecordFormFields
                    blueprint={blueprint}
                    changedCodes={changedCodes}
                    diagnostics={diagnostics}
                    editorContext={editorContext}
                    fieldComponents={fieldComponents}
                    headingAttributes={headingFields}
                    isNewRecord={expectedUpdatedAt === undefined}
                    onFieldChange={handleFieldChange}
                    onReveal={revealField}
                    otherAttributes={otherAttributes}
                    requiredCodes={requiredNow}
                    revealRequest={revealRequest}
                    showAllAttributes={showAllAttributes}
                    suffixValues={suffixValues}
                    values={field.state.value}
                    view={shownView}
                  />
                );
              }}
            </form.Field>
          )}
        </Stack>
        <RecordFormActions
          addAnotherLabel={blueprint ? addAnotherLabel : undefined}
          busy={busy}
          changedCount={changedCodes.size}
          extraActions={extraActions}
          isLoadingBlueprint={isLoadingBlueprint}
          isSubmitting={isSubmitting}
          onAddAnother={() => void submit(true)}
          onCancel={onCancel}
          status={status}
          submitLabel={submitLabel}
        />
      </Paper>
    );
  },
);
