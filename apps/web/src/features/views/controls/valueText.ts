import { formatNumber } from '../../../numbers/numberFormat';

/**
 * A single value as plain text: numbers in the regional format, objects as
 * their JSON.
 */
export const valueText = (value: unknown) =>
  typeof value === 'number'
    ? formatNumber(value)
    : typeof value === 'object'
      ? JSON.stringify(value)
      : String(value);
