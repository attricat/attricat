import { formatNumber } from '../../numbers/numberFormat';
import { csvSeparators, type CsvSeparator } from './constants';

/** A number with a fraction, to see which decimal mark a format uses. */
const FRACTION_PROBE = 1.5;

/**
 * The separator spreadsheets in `locale` expect: where a comma marks
 * decimals, as in Polish, they split CSV columns on semicolons.
 */
export const csvSeparatorFor = (locale: string): CsvSeparator =>
  formatNumber(FRACTION_PROBE, { locale }).includes(',')
    ? csvSeparators.semicolon
    : csvSeparators.comma;
