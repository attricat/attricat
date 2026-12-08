import { useMemo } from 'react';
import { activeLanguage } from '../../i18n';
import { useActiveLanguage } from '../../i18n/useActiveLanguage';
import { activeFormatLocale } from '../../numbers/formatLocale';
import { activeTimeZone } from '../../time/activeTimeZone';
import { useFormatLocale } from '../../numbers/useNumberFormat';
import { useTimeZone } from '../../time/useInstantFormat';

/**
 * How the viewer reads the app, given to every contribution without a
 * capability so its own text, numbers and timestamps match Attricat's. Each
 * member is the value in effect, never an unset preference.
 */
export type ExtensionLocale = {
  /** The interface language, such as `en` or `pl`. */
  language: string;
  /** BCP 47 locale whose conventions format numbers, such as `pl-PL`. */
  format_locale: string;
  /** IANA time zone instants are shown in, such as `Europe/Warsaw`. */
  time_zone: string;
};

export const useExtensionLocale = (): ExtensionLocale => {
  const language = useActiveLanguage();
  const formatLocale = useFormatLocale();
  const timeZone = useTimeZone();
  return useMemo(
    () => ({
      language,
      format_locale: formatLocale,
      time_zone: timeZone,
    }),
    [formatLocale, language, timeZone],
  );
};

/** The same values for code outside React, such as a request body. */
export const activeExtensionLocale = (): ExtensionLocale => ({
  language: activeLanguage(),
  format_locale: activeFormatLocale(),
  time_zone: activeTimeZone(),
});
