import { Typography } from '@mui/material';
import type { ReactNode } from 'react';
import {
  maximumCellPrecision,
  maximumCellUnitLength,
} from '../extensions/constants';
import type { CellDeclaration } from '../extensions/schemas';
import { useNumberFormat } from '../../numbers/useNumberFormat';

type Setting = { prop: string } | number | string | undefined;

/** A display setting's literal, or the column's value for the prop it names. */
const resolveSetting = (setting: Setting, props: Record<string, unknown>) =>
  typeof setting === 'object' ? props[setting.prop] : setting;

const precisionOf = (value: unknown) =>
  typeof value === 'number' &&
  Number.isInteger(value) &&
  value >= 0 &&
  value <= maximumCellPrecision
    ? value
    : undefined;

const unitOf = (value: unknown) =>
  typeof value === 'string' &&
  value.trim() !== '' &&
  value.length <= maximumCellUnitLength
    ? value
    : undefined;

/**
 * A table cell an extension declares. The host draws each value as the
 * declaration says, so no extension code runs per cell; a value the display
 * cannot show keeps the host's own rendering.
 */
export const DeclaredCell = ({
  cell,
  fallback,
  props,
  value,
}: {
  cell: CellDeclaration;
  fallback: ReactNode;
  /** The props the table column passes. */
  props: Record<string, unknown>;
  value: unknown;
}) => {
  const number = useNumberFormat();
  const { display } = cell;
  const precision = precisionOf(resolveSetting(display.precision, props));
  const unit = unitOf(resolveSetting(display.unit, props));
  // A relationship path to several records has a value for each.
  const values = Array.isArray(value) ? value : [value];
  if (
    values.length === 0 ||
    !values.every((item) => typeof item === 'number' && Number.isFinite(item))
  )
    return fallback;
  const text = (values as number[])
    .map((item) => number.format(item, { precision }))
    .join(', ');
  return (
    <Typography
      noWrap
      sx={{ fontVariantNumeric: 'tabular-nums', textAlign: 'right' }}
      variant="body2"
    >
      {unit ? `${text} ${unit}` : text}
    </Typography>
  );
};
