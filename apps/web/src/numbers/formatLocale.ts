import { activeLanguage } from '../i18n';
import { create } from 'zustand';

/**
 * The regional formats the profile offers. A format is a BCP 47 locale whose
 * conventions decide how numbers read: `1,234.5`, `1 234,5` or `1.234,5`.
 * An account may hold another locale, set through the API; it formats too.
 */
export const formatLocales = [
  'en-US',
  'en-GB',
  'en-IN',
  'pl-PL',
  'cs-CZ',
  'da-DK',
  'de-DE',
  'de-CH',
  'es-ES',
  'fi-FI',
  'fr-FR',
  'hu-HU',
  'it-IT',
  'lt-LT',
  'nb-NO',
  'nl-NL',
  'pt-BR',
  'pt-PT',
  'ro-RO',
  'sk-SK',
  'sv-SE',
  'uk-UA',
] as const;

const knownFormatLocales = new Map<string, boolean>();

/** Whether this browser can format with `locale`; asked once per locale. */
export const isFormatLocale = (locale: string) => {
  let known = knownFormatLocales.get(locale);
  if (known === undefined) {
    try {
      known = Intl.NumberFormat.supportedLocalesOf(locale).length > 0;
    } catch {
      known = false;
    }
    knownFormatLocales.set(locale, known);
  }
  return known;
};

type FormatLocaleStore = {
  /** The signed-in account's format, or `null` to follow the language. */
  preference: string | null;
  setPreference: (locale: string | null) => void;
};

/**
 * The account's preferred format, mirrored from the session so code outside
 * React formats with it too. Change it by saving the account preference.
 */
export const useFormatLocalePreference = create<FormatLocaleStore>((set) => ({
  preference: null,
  setPreference: (preference) => set({ preference }),
}));

/** The preferred format when the browser knows it, else the language. */
export const resolveFormatLocale = (
  preferred: string | null | undefined,
  language: string,
) => (preferred && isFormatLocale(preferred) ? preferred : language);

/** The locale numbers are formatted in now, for code outside React. */
export const activeFormatLocale = () =>
  resolveFormatLocale(
    useFormatLocalePreference.getState().preference,
    activeLanguage(),
  );
