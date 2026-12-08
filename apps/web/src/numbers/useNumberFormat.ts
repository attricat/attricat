import { useCallback, useMemo } from 'react';
import { useTranslation } from 'react-i18next';
import { resolveFormatLocale, useFormatLocalePreference } from './formatLocale';
import { formatNumber, type NumberFormatOptions } from './numberFormat';

/** The locale numbers are formatted in: the account's format, else the language. */
export const useFormatLocale = () => {
  const { i18n } = useTranslation();
  const preferred = useFormatLocalePreference((state) => state.preference);
  return resolveFormatLocale(preferred, i18n.resolvedLanguage ?? i18n.language);
};

/**
 * Number formatting bound to the person's regional format, re-rendering the
 * component when the format or the language changes.
 */
export const useNumberFormat = () => {
  const locale = useFormatLocale();
  const format = useCallback(
    (value: number, options?: Omit<NumberFormatOptions, 'locale'>) =>
      formatNumber(value, { ...options, locale }),
    [locale],
  );
  return useMemo(() => ({ format, locale }), [format, locale]);
};
