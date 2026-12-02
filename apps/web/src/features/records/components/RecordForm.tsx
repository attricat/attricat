import { VIEW_EDIT_LAYOUT_SPACING } from '../../views/constants';
import { movementManagedCodes, movementTargetFilledCodes } from '../movements';
import { RelationshipScopeContext } from './relationshipScope';
import { useForm, useStore } from '@tanstack/react-form';
import {
  Alert,
  Box,
  Button,
  Link,
  Paper,
  Skeleton,
  Stack,
  Typography,
} from '@mui/material';
import { PencilIcon } from 'lucide-react';
import { lexiconText } from '../../lexicon/lexicon';
import type {
  Attribute,
  BlueprintWithAttributes,
  ComponentReference,
  EditorReference,
  FormAttributeValue,
  ViewDefinition,
} from '../api';
import { attributeLabel } from '../recordDisplay';
import {
  formRecordSchema,
  recordFormValidationMessages,
  missingRequiredAttributes,
  relationshipTargetsForForm,
  serializeAttributeValues,
  validateRecordForm,
  valuesForForm,
  firstInFieldOrder,
  recordFormStatus,
  recordFormStatusKinds,
  type RecordFormStatusKind,
} from '../recordForm';
import {
  recordFormLayout,
  enterableOnCreate,
  withFillableReadonlyAttributes,
} from '../recordFormAttributes';
import {
  viewFieldEditComponents,
  viewFieldEditors,
} from '../../views/viewFieldComponents';
import { resolveEditComponent } from '../../views/components/registry';
import { EditableRecordLayout } from '../../views/components/EditableRecordLayout';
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
  savedStatusState,
  statusConfiguration,
  statusTransitionDenial,
} from '../status';
import { useStatusTransitionDenialText } from '../useStatusTransitionDenialText';
import { useServerFieldErrors } from './useServerFieldErrors';
import { ApiErrorAlert } from '../../../components/ApiErrorAlert';
import { RouterLink } from '../../../components/RouterLink';
import { conflictingRecordId } from '../uniqueKeyConflict';
import { RecordFormAttributeEditor } from './RecordFormAttributeEditor';
import { NewRecordAttributeEditor } from '../../extensions/native/NewRecordAttributeEditor';
import { settleNativeHosts } from '../../extensions/native/nativeRuntime';
import { useQueuedFileUploadsContext } from '../../files/queuedFileUploads';
import { useInitialFocus } from '../../../components/initialFocus';
import { FormActionBar } from '../../../components/FormActionBar';
import {
  FormErrorSummary,
  type FormErrorSummaryItem,
} from '../../../components/FormErrorSummary';
import { UnsavedChangesGuard } from '../../drafts/UnsavedChangesGuard';
import {
  FieldRevealContext,
  RevealFieldContext,
  useFieldReveal,
} from '../../views/fieldReveal';
import { FieldDiagnosticsContext } from '../fieldDiagnostics';
import { useBlueprintFieldDiagnostics } from '../useBlueprintFieldDiagnostics';
import { migrationReviewSelector } from '../constants';
import { fieldSkeletons } from '../constants';
import { DiscardChangesDialog } from '../../drafts/DiscardChangesDialog';
import {
  useDefaultFromSuggestions,
  useFormAssistSuggestions,
  useFormSuggestions,
  useSuggestionNotes,
} from './useFormSuggestions';
import { useSuffixValues } from '../useSuffixValues';
import { layoutSuffixPaths } from '../../views/suffixes';

export type RecordFormHandle = {
  /** Removes the persisted draft after a confirmed save. */
  clearDraft: () => void;
};

/** Padding of the form's surface, which the action bar spans. */
const formPadding = 3;
const submitShortcut = 'Control+Enter Meta+Enter';

// Creating and migrating a record have no saved status edges, parent
// contexts or resolved values to show.
const noStatusParentContextIds: readonly string[] = [];
const noStatusTransitions: readonly [] = [];
const noResolvedValues = {};
const noAttributes: readonly Attribute[] = [];
const noPendingConfirmations: readonly FormErrorSummaryItem[] = [];

// Errors stand out once a save was attempted; what is merely left to do stays
// neutral.
const statusColors = {
  [recordFormStatusKinds.errors]: 'error',
  [recordFormStatusKinds.required]: 'text.secondary',
  [recordFormStatusKinds.confirm]: 'text.secondary',
} as const satisfies Record<RecordFormStatusKind, string>;
const statusLabelKeys = {
  [recordFormStatusKinds.errors]: 'records.fieldsNeedAttention',
  [recordFormStatusKinds.required]: 'records.requiredFieldsLeft',
  [recordFormStatusKinds.confirm]: 'records.changesToConfirm',
} as const satisfies Record<RecordFormStatusKind, string>;

/**
 * A field the user changed carries an `action.changed` bar at its leading
 * edge, outside the control; the action bar counts them, so color is never
 * the only sign.
 */
const changedFieldSx = {
  position: 'relative',
  '&[data-changed]::before': {
    bgcolor: 'action.changed',
    borderRadius: 0.5,
    bottom: 6,
    content: '""',
    left: -12,
    position: 'absolute',
    top: 6,
    width: 3,
  },
} as const;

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
    const denialText = useStatusTransitionDenialText();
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
    const errorsRef = useRef<HTMLDivElement>(null);
    // Set when the errors should take focus once they first render.
    const errorFocusPending = useRef(false);
    const focusErrors = () => {
      if (!errorsRef.current) {
        errorFocusPending.current = true;
        return;
      }
      errorsRef.current.focus({ preventScroll: true });
      errorsRef.current.scrollIntoView?.({ block: 'nearest' });
    };
    useEffect(() => {
      if (!errorFocusPending.current || !errorsRef.current) return;
      errorFocusPending.current = false;
      focusErrors();
    });
    const validateFields = (fields: Record<string, string>) => {
      if (!blueprint) return { fieldErrors: {} };
      // The server fills these from the target the user picked.
      const filled = movementTargetFilledCodes(
        blueprint.blueprint.movements,
        fields,
      );
      const validation = validateRecordForm(
        editableAttributes,
        fields,
        // Schema-required fields read as required rather than as a schema
        // failure once they are cleared.
        [...requiredCodes].filter((code) => !filled.has(code)),
        contextId === defaultContextId
          ? formRecordSchema(
              blueprint.blueprint.record_schema,
              blueprint.attributes,
              filled,
            )
          : undefined,
        {
          ...recordFormValidationMessages(),
          // A migration fills what the target schema requires; a new record
          // only needs a value.
          ...(expectedUpdatedAt === undefined && {
            required: t('records.valueRequired'),
          }),
          uneditableRequired: (attributeCode) =>
            t('records.uneditableRequiredValue', {
              attribute: attributeLabel(
                blueprint.attributes.find(
                  (attribute) => attribute.code === attributeCode,
                ) ?? { code: attributeCode },
              ),
            }),
        },
        fieldEditors,
        fileCounts,
      );
      for (const attribute of editableAttributes) {
        const config = statusConfiguration(attribute);
        if (!config) continue;
        const saved = savedStatusState(
          attribute,
          savedValues,
          contextId,
          noStatusParentContextIds,
        );
        const denial = statusTransitionDenial(config, {
          attributeCode: attribute.code,
          baseline: saved.current,
          inherited: saved.inherited,
          selected: fields[attribute.code] ?? '',
          transitions: noStatusTransitions,
        });
        if (denial) validation.fieldErrors[attribute.code] = denialText(denial);
      }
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
    const changeConfirmed = useRef(false);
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
          clearedAttributes: submittedAttributes
            .filter(
              ({ code, value_type: valueType }) =>
                valueType !== attributeValueTypes.relationship &&
                valueType !== attributeValueTypes.file &&
                initialFields[code]?.trim() &&
                !value.fields[code]?.trim(),
            )
            .map(({ code }) => code),
        });
      },
    });

    const fields = useStore(form.store, (state) => state.values.fields);
    const getFields = () => form.state.values.fields;
    const suggestions = useFormSuggestions({
      getFields,
      setFields: (nextFields) => {
        validateFields(nextFields);
        form.setFieldValue('fields', nextFields);
      },
    });
    // A migration moves saved values; only a new record takes defaults.
    const suggestDefaults = useDefaultFromSuggestions({
      blueprint,
      contextId,
      enabled: expectedUpdatedAt === undefined,
      getFields,
      offer: suggestions.offer,
    });
    // Extension assists apply after the defaults and may replace them.
    const assistFieldChanged = useFormAssistSuggestions({
      blueprint,
      contextId,
      enabled: expectedUpdatedAt === undefined,
      getFields,
      suggestions,
    });
    const suggestionNotes = useSuggestionNotes(suggestions.suggestions);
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
    const shownFieldErrors = Object.fromEntries(
      Object.entries(fieldErrors).filter(
        ([code]) => submitAttempted || touchedCodes.has(code),
      ),
    );
    const allFieldErrors = Object.fromEntries(
      Object.entries({ ...serverFieldErrors, ...shownFieldErrors }).filter(
        // Queuing a file fills a required file field without a field change.
        ([code]) => !((fileCounts?.[code] ?? 0) > 0),
      ),
    );
    const attributesByCode = new Map(
      editableAttributes.map((attribute) => [attribute.code, attribute]),
    );
    const errorItems = [
      ...pendingConfirmations,
      ...fieldOrder.flatMap((code) => {
        const message = allFieldErrors[code];
        const attribute = attributesByCode.get(code);
        return message && attribute
          ? [{ id: code, label: attributeLabel(attribute), message }]
          : [];
      }),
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

    const hasQueuedFiles = Object.values(fileCounts ?? {}).some(
      (count) => count > 0,
    );
    // Fields whose value differs from the one the form started with.
    const changedCodes = new Set(
      editableAttributes
        .filter((attribute) =>
          attribute.value_type === attributeValueTypes.file
            ? (fileCounts?.[attribute.code] ?? 0) > 0
            : (fields[attribute.code] ?? '') !==
              (initialFields[attribute.code] ?? ''),
        )
        .map((attribute) => attribute.code),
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
    const statusTarget = formStatus && {
      color: statusColors[formStatus.kind],
      label: t(statusLabelKeys[formStatus.kind], { count: formStatus.count }),
      target: () => {
        if (formStatus.target) revealField(formStatus.target);
      },
    };
    const status = statusTarget && (
      <Link
        color={statusTarget.color}
        component="button"
        onClick={statusTarget.target}
        type="button"
        variant="body2"
      >
        {statusTarget.label}
      </Link>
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
        sx={{ mt: 4, p: formPadding }}
      >
        <DiscardChangesDialog
          // Changing removes the button that opened it; focus moves to the
          // blueprint picker instead.
          disableRestoreFocus
          description={t('records.changeBlueprintDescription')}
          discardLabel={t('records.changeBlueprintConfirm')}
          onDiscard={() => {
            changeConfirmed.current = true;
            setConfirmingBlueprintChange(false);
            draft.clear();
          }}
          // The page is hidden from assistive technology until the dialog has
          // closed, so the picker can only take focus then.
          onExited={() => {
            if (!changeConfirmed.current) return;
            changeConfirmed.current = false;
            onChangeBlueprint?.();
          }}
          onKeep={() => setConfirmingBlueprintChange(false)}
          open={confirmingBlueprintChange}
          title={t('records.changeBlueprintTitle')}
        />
        <DraftRestoreDialog
          draft={draft.pending}
          onDiscard={draft.discard}
          onRestore={restoreDraft}
        />
        {guardUnsavedChanges && !busy && (formChanged || hasQueuedFiles) && (
          <UnsavedChangesGuard
            description={t('records.unsavedFormDescription')}
            onDiscard={draft.clear}
            title={t('records.unsavedFormTitle')}
          />
        )}
        <Stack spacing={VIEW_EDIT_LAYOUT_SPACING}>
          {(error ||
            formError ||
            (submitAttempted && errorItems.length > 0)) && (
            <Stack
              ref={errorsRef}
              spacing={2}
              sx={{ outline: 'none' }}
              tabIndex={-1}
            >
              {submitAttempted && errorItems.length > 0 && (
                <FormErrorSummary
                  errors={errorItems}
                  onSelect={revealField}
                  title={t('records.fieldsNeedAttention', {
                    count: errorItems.length,
                  })}
                />
              )}
              {error && (
                <ApiErrorAlert error={error} violations={unplacedViolations} />
              )}
              {conflictingRecordId(error) && (
                // A new tab keeps this form and its values.
                <RouterLink
                  params={{ recordId: conflictingRecordId(error) ?? '' }}
                  rel="noopener"
                  target="_blank"
                  to="/records/$recordId"
                >
                  {t('records.openConflictingRecord')}
                </RouterLink>
              )}
              {formError && <Alert severity="error">{formError}</Alert>}
            </Stack>
          )}
          {children}
          {!blueprint && !lockedBlueprint && (
            <form.Field name="blueprintCode">
              {(field) => (
                <RecordBlueprintSelect
                  onChange={field.handleChange}
                  value={field.state.value}
                />
              )}
            </form.Field>
          )}
          {blueprint && onChangeBlueprint && !lockedBlueprint && (
            <Box sx={{ alignItems: 'center', display: 'flex', gap: 1 }}>
              <Typography>
                {t('records.blueprintChosen', {
                  blueprint: lexiconText(blueprint.blueprint.name),
                })}
              </Typography>
              <Button
                disabled={busy}
                onClick={() =>
                  formChanged || hasQueuedFiles
                    ? setConfirmingBlueprintChange(true)
                    : onChangeBlueprint()
                }
                size="small"
                startIcon={<PencilIcon />}
              >
                {t('records.changeBlueprint')}
              </Button>
            </Box>
          )}
          {!blueprint && isLoadingBlueprint && (
            // Holds the form's place while its fields load.
            <Stack aria-busy spacing={VIEW_EDIT_LAYOUT_SPACING}>
              {fieldSkeletons.map((key) => (
                <Skeleton height={40} key={key} variant="rounded" />
              ))}
            </Stack>
          )}
          {blueprint && (
            <form.Field name="fields">
              {(field) => {
                const handleFieldChange =
                  (attribute: Attribute) => (nextValue: string) => {
                    const nextFields = {
                      ...field.state.value,
                      [attribute.code]: nextValue,
                    };
                    markEdited(attribute.code);
                    markTouched([attribute.code]);
                    validateFields(nextFields);
                    field.handleChange(nextFields);
                    if (
                      attribute.value_type === attributeValueTypes.relationship
                    )
                      suggestDefaults(attribute, nextValue);
                    else suggestions.markEdited(attribute.code);
                    assistFieldChanged(attribute.code);
                  };
                const renderEditor = (
                  attribute: Attribute,
                  component?: ComponentReference | null,
                  editorReference?: EditorReference | null,
                ) => {
                  const defaultControl = (
                    <RecordFormAttributeEditor
                      {...editorContext}
                      attribute={attribute}
                      component={
                        resolveEditComponent(component) ??
                        fieldComponents.get(attribute.code)
                      }
                      required={requiredNow.has(attribute.code)}
                      onChange={handleFieldChange(attribute)}
                      value={field.state.value[attribute.code] ?? ''}
                    />
                  );
                  return (
                    // Marks where the field is, to focus it from an error, and
                    // that the user changed it.
                    <Box
                      data-changed={
                        changedCodes.has(attribute.code) || undefined
                      }
                      data-field-code={attribute.code}
                      sx={changedFieldSx}
                    >
                      {editorReference &&
                      lockedAttributes[attribute.code] === undefined ? (
                        <NewRecordAttributeEditor
                          attribute={attribute}
                          contextId={contextId}
                          error={allFieldErrors[attribute.code]}
                          fallback={defaultControl}
                          onChange={handleFieldChange(attribute)}
                          readOnly={busy}
                          reference={editorReference}
                          required={requiredNow.has(attribute.code)}
                          value={field.state.value[attribute.code] ?? ''}
                        />
                      ) : (
                        defaultControl
                      )}
                    </Box>
                  );
                };
                // A new record's form leaves out fields nothing can be
                // entered in yet, such as a number generated on save.
                const shown = (attributes: readonly Attribute[]) =>
                  expectedUpdatedAt === undefined
                    ? enterableOnCreate(
                        attributes,
                        field.state.value,
                        editorContext.movementManaged,
                      )
                    : attributes;
                return (
                  // A relationship with a target scope filters its picker
                  // by another field of this form.
                  <RelationshipScopeContext value={field.state.value}>
                    <FieldDiagnosticsContext value={diagnostics}>
                      <RevealFieldContext value={revealField}>
                        <FieldRevealContext value={revealRequest}>
                          <EditableRecordLayout
                            attributes={shown(blueprint.attributes)}
                            fallbackVisibilityScope={
                              showAllAttributes
                                ? undefined
                                : detailView
                                  ? 'detail'
                                  : 'form'
                            }
                            headingAttributes={shown(headingFields)}
                            invalidFields={new Set(Object.keys(allFieldErrors))}
                            otherAttributes={shown(otherAttributes)}
                            renderEditor={renderEditor}
                            suffixValues={suffixValues}
                            values={noResolvedValues}
                            view={shownView}
                          />
                        </FieldRevealContext>
                      </RevealFieldContext>
                    </FieldDiagnosticsContext>
                  </RelationshipScopeContext>
                );
              }}
            </form.Field>
          )}
        </Stack>
        <FormActionBar inset={formPadding} status={status}>
          {changedCodes.size > 0 && (
            <Typography
              color="textSecondary"
              sx={{ alignSelf: 'center' }}
              variant="body2"
            >
              {t('records.fieldsChanged', { count: changedCodes.size })}
            </Typography>
          )}
          {extraActions}
          <Button disabled={busy} onClick={onCancel}>
            {t('common.cancel')}
          </Button>
          {blueprint && addAnotherLabel && (
            <Button
              disabled={busy}
              onClick={() => void submit(true)}
              variant="outlined"
            >
              {addAnotherLabel}
            </Button>
          )}
          <Button
            aria-keyshortcuts={submitShortcut}
            disabled={busy}
            type="submit"
            variant="contained"
          >
            {isLoadingBlueprint
              ? t('records.loadingBlueprint')
              : isSubmitting
                ? t('records.saving')
                : submitLabel}
          </Button>
        </FormActionBar>
      </Paper>
    );
  },
);
