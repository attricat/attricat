import {
  Autocomplete,
  Box,
  FormControl,
  FormControlLabel,
  FormHelperText,
  FormLabel,
  InputAdornment,
  Radio,
  RadioGroup,
  TextField,
  ToggleButton,
  ToggleButtonGroup,
} from '@mui/material';
import { useContext, useId, type ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import { TagColorDot } from '../../tag-colors/TagColorDot';
import { StatusOptionChip } from '../../records/components/StatusOptionChip';
import type { ChoiceOption } from '../../records/choices';
import { CompactFieldsContext } from '../../records/components/compactFields';
import { booleanFieldValues } from '../../records/constants';
import { attributeLabel } from '../../records/recordDisplay';
import type { ValueEditorProps } from '../components/componentTypes';
import { FieldHint } from '../../../components/FieldHint';

/** Choices at most this many are radio buttons; longer lists are searched. */
const RADIO_CHOICE_LIMIT = 5;

/** The outline's padding before the legend, as in an outlined input's notch. */
const outlineInset = 8;
/** Space on each side of the legend text, as in an outlined input's notch. */
const legendGap = 5;

/**
 * Names a group of choice controls the way an outlined text field names its
 * input: the same outline, the label on its border at the same inset and
 * weight, the same required mark, error colour and helper text below.
 */
const ChoiceFieldFrame = ({
  label,
  disabled,
  required,
  error,
  helperText,
  children,
}: {
  label: string;
  disabled?: boolean;
  required?: boolean;
  error?: string;
  helperText?: string;
  children: (labelId: string) => ReactNode;
}) => {
  const labelId = useId();
  const helpId = useId();
  const help = error ?? (helperText && <FieldHint>{helperText}</FieldHint>);
  return (
    <FormControl
      disabled={disabled}
      error={Boolean(error)}
      fullWidth
      required={required}
    >
      <Box
        aria-describedby={help ? helpId : undefined}
        component="fieldset"
        disabled={disabled}
        sx={{
          border: 1,
          borderColor: error ? 'error.main' : 'divider',
          borderRadius: 1,
          m: 0,
          minWidth: 0,
          // Places the legend where an outlined input's notch puts its label.
          pb: 0.5,
          pt: 0,
          px: `${outlineInset}px`,
        }}
      >
        <FormLabel
          component="legend"
          id={labelId}
          sx={{
            fontWeight: 'fontWeightBold',
            px: `${legendGap}px`,
            '&:not(.Mui-focused, .Mui-error, .Mui-disabled)': {
              color: 'text.secondary',
            },
          }}
        >
          {label}
        </FormLabel>
        {/* Lines the controls up with the label and with a text field's value. */}
        <Box sx={{ pl: `${legendGap}px` }}>{children(labelId)}</Box>
      </Box>
      {help && <FormHelperText id={helpId}>{help}</FormHelperText>}
    </FormControl>
  );
};

/** Not set, yes or no, all visible at once. */
export const BooleanEditor = ({
  attribute,
  value,
  disabled,
  required,
  error,
  helperText,
  onChange,
}: ValueEditorProps) => {
  const { t } = useTranslation();
  return (
    <ChoiceFieldFrame
      disabled={disabled}
      error={error}
      helperText={helperText}
      label={attributeLabel(attribute)}
      required={required}
    >
      {(labelId) => (
        <ToggleButtonGroup
          aria-labelledby={labelId}
          disabled={disabled}
          exclusive
          onChange={(_, next: string | null) => {
            // Choosing the selected button again keeps it.
            if (!disabled && next !== null) onChange(next);
          }}
          size="small"
          value={value}
        >
          <ToggleButton value="">{t('records.notSet')}</ToggleButton>
          <ToggleButton value={booleanFieldValues.true}>
            {t('views.yes')}
          </ToggleButton>
          <ToggleButton value={booleanFieldValues.false}>
            {t('views.no')}
          </ToggleButton>
        </ToggleButtonGroup>
      )}
    </ChoiceFieldFrame>
  );
};

/**
 * An `enum` attribute's values, labelled where configured: radio buttons for a
 * short list, a searchable list for a long one or in a tight space. A stored value that is no
 * longer allowed stays visible as an error.
 */
export const ChoiceEditor = ({
  attribute,
  options,
  value,
  disabled,
  required,
  error,
  helperText,
  onChange,
}: ValueEditorProps & { options: readonly ChoiceOption[] }) => {
  const { t } = useTranslation();
  const compact = useContext(CompactFieldsContext);
  const selected = options.find((option) => option.code === value);
  const known = !value || Boolean(selected);
  const optionLabel = (option: ChoiceOption) =>
    option.color ? (
      <StatusOptionChip color={option.color} label={option.label} />
    ) : (
      option.label
    );
  const problem =
    error ?? (known ? undefined : t('records.choiceUnknown', { value }));
  const change = (next: string) => {
    if (!disabled) onChange(next);
  };
  if (compact || options.length > RADIO_CHOICE_LIMIT)
    return (
      <Autocomplete
        disabled={disabled}
        disableClearable={required}
        getOptionLabel={(code) =>
          options.find((option) => option.code === code)?.label ?? code
        }
        // A stored value that is no longer allowed is shown, not offered.
        getOptionDisabled={(code) => !known && code === value}
        onChange={(event, next: string | null, reason) => {
          // Emptying the text to search again is not a choice; on the record
          // page every choice saves at once. The clear button still clears.
          if (reason === 'clear' && event.type === 'change') return;
          change(next ?? '');
        }}
        options={[
          ...options.map((option) => option.code),
          ...(known ? [] : [value]),
        ]}
        renderOption={({ key, ...props }, code) => {
          const option = options.find((item) => item.code === code);
          return (
            <li key={key} {...props}>
              {option ? optionLabel(option) : code}
            </li>
          );
        }}
        renderInput={(params) => (
          <TextField
            {...params}
            slotProps={
              selected?.color
                ? {
                    ...params.slotProps,
                    input: {
                      ...params.slotProps.input,
                      startAdornment: (
                        <>
                          <InputAdornment position="start">
                            <TagColorDot color={selected.color} />
                          </InputAdornment>
                          {params.slotProps.input.startAdornment}
                        </>
                      ),
                    },
                  }
                : params.slotProps
            }
            error={Boolean(problem)}
            helperText={
              problem ?? (helperText && <FieldHint>{helperText}</FieldHint>)
            }
            label={attributeLabel(attribute)}
            required={required}
          />
        )}
        value={value || null}
      />
    );
  return (
    <ChoiceFieldFrame
      disabled={disabled}
      error={problem}
      helperText={helperText}
      label={attributeLabel(attribute)}
      required={required}
    >
      {(labelId) => (
        <RadioGroup
          aria-labelledby={labelId}
          onChange={(event) => change(event.target.value)}
          row
          value={value}
        >
          {!required && (
            <FormControlLabel
              control={<Radio />}
              label={t('records.notSet')}
              value=""
            />
          )}
          {options.map((option) => (
            <FormControlLabel
              control={<Radio />}
              key={option.code}
              label={optionLabel(option)}
              value={option.code}
            />
          ))}
        </RadioGroup>
      )}
    </ChoiceFieldFrame>
  );
};
