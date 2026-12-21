import {
  ListItemText,
  MenuItem,
  Stack,
  TextField,
  Typography,
} from '@mui/material';
import { useId } from 'react';
import { useTranslation } from 'react-i18next';
import { EmptyValue } from '../../../components/EmptyValue';
import { FieldHint } from '../../../components/FieldHint';
import { StatusOptionChip } from '../../records/components/StatusOptionChip';
import type { StatusTransitionAccess } from '../../records/api';
import { attributeLabel } from '../../records/recordDisplay';
import {
  statusCodeLabel,
  statusDenialKinds,
  statusOptionLabel,
  statusTransitionDenial,
  type StatusConfiguration,
} from '../../records/status';
import { useStatusTransitionDenialText } from '../../records/useStatusTransitionDenialText';
import type { ValueEditorProps } from '../components/componentTypes';

/*
 * A status is not a view component: `x-attricat-status` in the attribute's
 * `value_schema` selects this editor and chip wherever the attribute appears.
 */

/**
 * Single select for a status attribute. Destinations the transition graph
 * forbids from the saved `baseline` are disabled; an empty selection inherits
 * `inheritedValue` (or clears the status when nothing is inherited). For a
 * saved record, `destinations` from the API also disables destinations whose
 * transition conditions are unmet and explains why.
 */
export const StatusEditor = ({
  attribute,
  config,
  value,
  baseline,
  inheritedValue,
  transitions = [],
  disabled,
  required,
  error,
  helperText,
  onChange,
}: ValueEditorProps & {
  config: StatusConfiguration;
  baseline: string | null;
  inheritedValue: string | null;
  /** Server-evaluated access to edges leaving the saved status. */
  transitions?: readonly StatusTransitionAccess[];
}) => {
  const { t } = useTranslation();
  const id = useId();
  const known =
    !value || config.options.some((option) => option.code === value);
  // Permission, role and separation-of-duties checks need the server; the
  // graph alone cannot say who may take an edge.
  const denialText = useStatusTransitionDenialText();
  const denial = (next: string) =>
    statusTransitionDenial(config, {
      attributeCode: attribute.code,
      baseline,
      inherited: inheritedValue,
      selected: next,
      transitions,
    });
  const allowed = (next: string) => !denial(next);
  const terminal =
    !config.options.some(
      (option) => option.code !== baseline && allowed(option.code),
    ) && !(inheritedValue !== baseline && allowed(''));
  return (
    <TextField
      id={id}
      fullWidth
      select
      label={attributeLabel(attribute)}
      value={value}
      disabled={disabled}
      required={required}
      slotProps={{ select: { readOnly: disabled } }}
      error={Boolean(error) || !known}
      helperText={
        error ??
        (!known ? (
          t('records.statusUnknown', { value })
        ) : (
          <FieldHint>
            {[
              helperText,
              terminal
                ? t('records.statusTerminal')
                : t('records.statusTransitions'),
            ]
              .filter(Boolean)
              .join(' ')}
          </FieldHint>
        ))
      }
      onChange={(event) => {
        if (!disabled && allowed(event.target.value))
          onChange(event.target.value);
      }}
    >
      <MenuItem value="" disabled={!allowed('')}>
        {inheritedValue
          ? t('records.statusInherit', {
              value: statusCodeLabel(config, inheritedValue) ?? inheritedValue,
            })
          : t('records.notSet')}
      </MenuItem>
      {!known && (
        <MenuItem value={value} disabled>
          {value}
        </MenuItem>
      )}
      {config.options.map((option) => {
        const label = statusOptionLabel(option);
        const display = <StatusOptionChip label={label} color={option.color} />;
        const denied = denial(option.code);
        const waived =
          !denied &&
          transitions.some(
            (edge) =>
              edge.attribute_code === attribute.code &&
              edge.to === option.code &&
              edge.waives_separation,
          );
        return (
          <MenuItem
            key={option.code}
            value={option.code}
            disabled={Boolean(denied)}
            // Dim only the option, so the reason it is blocked stays legible.
            sx={
              denied?.kind === statusDenialKinds.access
                ? { '&.Mui-disabled': { opacity: 1 } }
                : undefined
            }
          >
            {denied?.kind === statusDenialKinds.access ? (
              <ListItemText
                primary={label}
                secondary={denialText(denied)}
                slotProps={{
                  primary: { sx: { color: 'text.disabled' } },
                  secondary: { sx: { color: 'text.secondary' } },
                }}
              />
            ) : waived ? (
              <ListItemText
                primary={display}
                secondary={t('records.statusSeparationWaived')}
                slotProps={{ secondary: { sx: { color: 'text.secondary' } } }}
              />
            ) : (
              display
            )}
          </MenuItem>
        );
      })}
    </TextField>
  );
};

/** A status code as its labelled chip; unknown codes stay visible. */
export const StatusValue = ({
  config,
  value,
}: {
  config: StatusConfiguration;
  value: unknown;
}) => {
  const { t } = useTranslation();
  if (value === null || value === undefined) return <EmptyValue />;
  const option = config.options.find((item) => item.code === value);
  const label = statusCodeLabel(config, value) ?? String(value);
  return (
    <Stack spacing={0.5} sx={{ alignItems: 'flex-start' }}>
      <StatusOptionChip label={label} color={option?.color} />
      {!option && (
        <Typography color="textSecondary" variant="caption">
          {t('records.statusUnknown', { value: label })}
        </Typography>
      )}
    </Stack>
  );
};
