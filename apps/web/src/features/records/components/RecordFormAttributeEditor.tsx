import { Box, Button, type SxProps, type Theme } from '@mui/material';
import { Undo2Icon } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { savedStatusState } from '../status';
import type {
  Attribute,
  ComponentReference,
  FormAttributeValue,
  StatusTransitionAccess,
} from '../api';
import {
  filesForAttribute,
  hasLocalFormValue,
  isDefaultContextOnly,
} from '../recordFormAttributes';
import { defaultContextCode } from '../../contexts/constants';
import type { ResolvedValue } from '../../views/components/ValueField';
import { attributeValueTypes } from '../valueTypes';
import { attributeContextFallbacks } from '../constants';
import { RecordAttributeEditor } from './RecordAttributeEditor';
import { fieldStatusAttribute } from './recordFieldRowLayout';
import { AttributeValue } from '../../views/components/values/AttributeValue';
import type { MigrationFieldReview } from '../migrationReview';
import { attributeHint } from '../attributeHints';
import { formatAttributeValue } from '../../views/components/values/formatAttributeValue';
import { useInstantFormat } from '../../../time/useInstantFormat';
import { fieldEditorProps } from './fieldEditorProps';

/**
 * A value that cannot be changed here is still content: show it in secondary
 * text rather than the faded disabled colour, and leave the reason in the
 * helper text.
 */
const protectedValueSx: SxProps<Theme> = {
  display: 'contents',
  '& .MuiInputBase-root.Mui-disabled, & .MuiFormLabel-root.Mui-disabled, & .MuiFormControlLabel-label.Mui-disabled, & .MuiToggleButton-root.Mui-disabled.Mui-selected':
    { color: 'text.secondary' },
  '& .MuiInputBase-input.Mui-disabled, & .MuiSelect-select.Mui-disabled': {
    WebkitTextFillColor: (theme) => theme.palette.text.secondary,
  },
  '& .MuiChip-root.Mui-disabled': { opacity: 1 },
};

type RecordFormAttributeEditorContext = {
  contextId: string | null;
  statusParentContextIds?: readonly string[];
  disabled?: boolean;
  defaultContextId: string | null;
  recordId?: string;
  existingValues: readonly FormAttributeValue[];
  statusSavedValues?: readonly FormAttributeValue[];
  /** Locked attribute codes mapped to the label of the status that locks them. */
  lockedAttributes?: Readonly<Record<string, string>>;
  /** Attributes the server sets on the record's movement. */
  movementManaged?: ReadonlySet<string>;
  statusTransitions?: readonly StatusTransitionAccess[];
  fieldErrors: Record<string, string>;
  migrationReviews?: Readonly<Record<string, MigrationFieldReview>>;
  resolvedValues: Readonly<Record<string, ResolvedValue>>;
  /** Where the form's suggested values came from, by attribute code. */
  suggestionNotes?: Readonly<Record<string, string>>;
  onRecordUpdated?: (updatedAt: string) => void;
};

export type RecordFormAttributeEditorProps =
  RecordFormAttributeEditorContext & {
    attribute: Attribute;
    component?: ComponentReference | null;
    required?: boolean;
    onChange: (value: string) => void;
    value: string;
  };

export const RecordFormAttributeEditor = ({
  onChange,
  ...props
}: RecordFormAttributeEditorProps) => (
  <FieldEditor {...fieldEditorProps(props)} onChange={onChange} />
);

/** Renders one attribute editor with its context-aware helper text. */
export const FieldEditor = ({
  attribute,
  component,
  required,
  statusParentContextIds = [],
  disabled = false,
  contextId,
  defaultContextId,
  recordId,
  existingValues,
  statusSavedValues = existingValues,
  lockedBy,
  setByMovement,
  statusTransitions = [],
  error,
  migrationReview,
  onChange,
  onRecordUpdated,
  resolvedValue,
  suggestionNote,
  value,
}: ReturnType<typeof fieldEditorProps> &
  Pick<RecordFormAttributeEditorProps, 'onChange'>) => {
  const { t } = useTranslation();
  const { format: formatInstant } = useInstantFormat();
  // The context a shown value comes from; a value without one is not inherited.
  const sourceContext = resolvedValue?.source_context;
  const hasLocalValue = hasLocalFormValue(
    existingValues,
    attribute.code,
    contextId,
  );
  const inherited =
    !hasLocalValue &&
    sourceContext !== undefined &&
    sourceContext.id !== contextId;
  const defaultOnly = isDefaultContextOnly(
    attribute,
    contextId,
    defaultContextId,
  );
  const readonly = attribute.readonly === true;
  const protectedValue = readonly || defaultOnly || lockedBy !== undefined;
  // Clearing a scalar's own value in a context lets it inherit again; an
  // empty relationship or file list would replace the inherited one instead.
  const canInherit =
    !disabled &&
    !protectedValue &&
    contextId !== defaultContextId &&
    attribute.context_fallback !== attributeContextFallbacks.none &&
    attribute.value_type !== attributeValueTypes.relationship &&
    attribute.value_type !== attributeValueTypes.file &&
    hasLocalValue;
  const savedStatus = savedStatusState(
    attribute,
    statusSavedValues,
    contextId,
    statusParentContextIds,
  );

  const inheritedHelperText = () => {
    if (!inherited) return undefined;
    const context = sourceContext.code;
    const fromDefault = context === defaultContextCode;
    const inheritedRaw = resolvedValue.value;
    // Links, files and an empty inherited value only name the source.
    if (
      attribute.value_type === attributeValueTypes.relationship ||
      attribute.value_type === attributeValueTypes.file ||
      inheritedRaw === null ||
      inheritedRaw === undefined
    )
      return fromDefault
        ? t('records.inheritedFromDefaultContext')
        : t('records.inheritedFromContext', { context });
    const value =
      attribute.value_type === attributeValueTypes.datetime &&
      typeof inheritedRaw === 'string'
        ? formatInstant(inheritedRaw)
        : formatAttributeValue(attribute, inheritedRaw);
    return fromDefault
      ? t('records.inheritedValueFromDefaultContext', { value })
      : t('records.inheritedValue', { context, value });
  };
  // Why the field cannot be changed here, or where its value comes from,
  // then what it holds and accepts.
  const status = readonly
    ? attribute.balance
      ? t('records.balanceManagedByMovements')
      : (attribute.generated || setByMovement) && recordId === undefined
        ? t('records.assignedWhenSaved')
        : setByMovement
          ? t('records.setByMovement')
          : t('records.managedBySystem')
    : lockedBy !== undefined
      ? t('records.lockedByStatus', { status: lockedBy })
      : defaultOnly
        ? t('records.managedInDefault')
        : (suggestionNote ?? inheritedHelperText());
  const helperText =
    [status, attributeHint(attribute, t)].filter(Boolean).join(' ') ||
    undefined;

  return (
    <>
      {inherited &&
        (attribute.value_type === attributeValueTypes.file ||
          attribute.value_type === attributeValueTypes.relationship) && (
          <AttributeValue attribute={attribute} value={resolvedValue.value} />
        )}
      <Box
        // A status, unlike a hint, shows while the field is not in use.
        {...{ [fieldStatusAttribute]: status ? true : undefined }}
        sx={protectedValue ? protectedValueSx : { display: 'contents' }}
      >
        <RecordAttributeEditor
          attribute={attribute}
          component={component}
          // The server assigns a generated value on save, so the user has
          // nothing to fill even when the record schema requires it.
          required={required && !attribute.generated}
          contextId={contextId}
          disabled={disabled || protectedValue}
          reviewDisabled={disabled}
          statusBaseline={savedStatus.current}
          inheritedStatus={savedStatus.inherited}
          statusTransitions={statusTransitions.filter(
            (edge) => edge.attribute_code === attribute.code,
          )}
          recordId={recordId}
          files={filesForAttribute(existingValues, attribute.code, contextId)}
          error={error}
          helperText={helperText}
          migrationReview={migrationReview}
          onChange={onChange}
          onRecordUpdated={onRecordUpdated}
          value={value}
        />
      </Box>
      {canInherit && (
        <Box>
          <Button
            onClick={() => onChange('')}
            size="small"
            startIcon={<Undo2Icon />}
          >
            {t('records.useInheritedValue')}
          </Button>
        </Box>
      )}
    </>
  );
};
