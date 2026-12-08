import { formatNumber } from '../../numbers/numberFormat';

/**
 * Formats the limits that hints and validation messages name, in the
 * person's regional format. Four-digit numbers stay ungrouped, so a year
 * limit reads 1990 rather than 1,990.
 */
export const limitNumberFormat = () => ({
  format: (value: number) => formatNumber(value),
});
