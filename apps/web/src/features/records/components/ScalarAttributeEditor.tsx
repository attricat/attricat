import { Box, InputAdornment, TextField } from '@mui/material';
import { useContext, type ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import type {
  Attribute,
  ComponentReference,
  StatusTransitionAccess,
} from '../api';
import { resolveValueEditor } from '../../views/components/registry';
import type { ValueEditorProps } from '../../views/components/componentTypes';
import { StatusEditor } from '../../views/controls/statusControl';
import {
  BooleanEditor,
  ChoiceEditor,
} from '../../views/controls/choiceControls';
import { choiceEditorOptions } from '../choices';
import { attributeLabel } from '../recordDisplay';
import { attributeValueTypes, isNumericValueType } from '../valueTypes';
import { JSON_EDITOR_MIN_ROWS, scalarValuePlaceholders } from '../constants';
import { statusConfiguration } from '../status';
import { principalConfiguration } from '../../principals/principal';
import { PrincipalEditor } from '../../principals/PrincipalEditor';
import { attributeMaxLength } from '../attributeHints';
import { FieldHint } from '../../../components/FieldHint';
import { CompactFieldsContext } from './compactFields';
import { ValueSuffixContext } from '../../views/suffixes';

/**
 * The widest a number, date or time input grows: its value is short, and a
 * full-width outline leaves it lost at one end of an empty box.
 */
const SHORT_VALUE_FIELD_MAX_WIDTH = 320;

const shortValueTypes: ReadonlySet<string> = new Set([
  attributeValueTypes.number,
  attributeValueTypes.integer,
  attributeValueTypes.date,
  attributeValueTypes.datetime,
  attributeValueTypes.time,
]);

const isJson = (text: string) => {
  try {
    JSON.parse(text);
    return true;
  } catch {
    return false;
  }
};

const numeric = (attribute: Attribute) =>
  isNumericValueType(attribute.value_type);

/** Helper text with a count of the characters used against the limit. */
const CountedHelperText = ({
  text,
  length,
  max,
}: {
  text?: ReactNode;
  length: number;
  max: number;
}) => (
  <Box
    component="span"
    sx={{ display: 'flex', gap: 2, justifyContent: 'space-between' }}
  >
    <span>{text}</span>
    <Box
      component="span"
      sx={{ flexShrink: 0, color: length > max ? 'error.main' : undefined }}
    >
      {`${length} / ${max}`}
    </Box>
  </Box>
);

/** The built-in input for a scalar value type. */
const BuiltInEditor = (props: ValueEditorProps) =>
  props.attribute.value_type === attributeValueTypes.boolean ? (
    <BooleanEditor {...props} />
  ) : (
    <TextValueEditor {...props} />
  );

/** A typed text input, for every scalar type but yes or no. */
const TextValueEditor = ({
  attribute,
  value,
  disabled,
  required,
  error,
  helperText,
  onChange,
}: ValueEditorProps) => {
  const { t } = useTranslation();
  // A table cell sizes its own inputs.
  const compact = useContext(CompactFieldsContext);
  // The view's unit for a number, such as `kg`, sits at the input's end.
  const viewSuffix = useContext(ValueSuffixContext);
  const suffix = numeric(attribute) ? viewSuffix : undefined;
  const short = !compact && shortValueTypes.has(attribute.value_type);
  const json = attribute.value_type === attributeValueTypes.json;
  const date = attribute.value_type === attributeValueTypes.date;
  const maxLength = attributeMaxLength(attribute);
  // JSON is checked as it is typed; saving still reports invalid JSON.
  const jsonNote =
    json && value.trim()
      ? isJson(value)
        ? t('records.jsonValid')
        : t('records.jsonNotValidYet')
      : undefined;
  const hint = [helperText, jsonNote].filter(Boolean).join(' ');
  const text = error ?? (hint && <FieldHint>{hint}</FieldHint>);
  return (
    <TextField
      fullWidth
      disabled={disabled}
      required={required}
      error={Boolean(error)}
      helperText={
        maxLength === undefined ? (
          text
        ) : (
          // JSON Schema counts code points, not UTF-16 units.
          <CountedHelperText
            length={[...value].length}
            max={maxLength}
            text={text}
          />
        )
      }
      label={attributeLabel(attribute)}
      value={value}
      onChange={(event) => onChange(event.target.value)}
      multiline={json}
      minRows={json ? JSON_EDITOR_MIN_ROWS : undefined}
      placeholder={scalarValuePlaceholders[attribute.value_type]}
      slotProps={{
        // Native date inputs show date segments even while empty.
        inputLabel: date ? { shrink: true } : undefined,
        htmlInput: { inputMode: numeric(attribute) ? 'decimal' : undefined },
        input: suffix
          ? {
              endAdornment: (
                <InputAdornment position="end">{suffix}</InputAdornment>
              ),
            }
          : undefined,
      }}
      sx={short ? { maxWidth: SHORT_VALUE_FIELD_MAX_WIDTH } : undefined}
      type={date ? 'date' : numeric(attribute) ? 'number' : undefined}
    />
  );
};

/**
 * Editor for one scalar attribute value, shared by the record form and the
 * blueprint preview sandbox. A status or user-or-team annotation takes
 * precedence, then the view's configured edit component, then a select for an
 * `enum` of choices, then the built-in input for the type.
 */
export const ScalarAttributeEditor = ({
  component,
  statusBaseline = null,
  inheritedStatus = null,
  statusTransitions,
  ...props
}: ValueEditorProps & {
  component?: ComponentReference | null;
  /** Saved status that transitions start from; `null` for a new value. */
  statusBaseline?: string | null;
  inheritedStatus?: string | null;
  /** The caller's access to each declared edge, when the server provided it. */
  statusTransitions?: readonly StatusTransitionAccess[];
}) => {
  const status = statusConfiguration(props.attribute);
  if (status)
    return (
      <StatusEditor
        {...props}
        config={status}
        baseline={statusBaseline}
        inheritedValue={inheritedStatus}
        transitions={statusTransitions}
      />
    );
  const principal = principalConfiguration(props.attribute);
  if (principal) return <PrincipalEditor {...props} config={principal} />;
  const configured = resolveValueEditor(component, props.attribute);
  if (configured?.valueEditor) return <configured.valueEditor {...props} />;
  const choices = choiceEditorOptions(props.attribute, component);
  if (choices) return <ChoiceEditor {...props} options={choices} />;
  return <BuiltInEditor {...props} />;
};
