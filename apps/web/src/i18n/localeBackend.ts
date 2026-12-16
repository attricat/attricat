import type { BackendModule } from 'i18next';

/** Strings of the hints beside the sign-in form. */
export const signInHintsNamespace = 'signInHints';

const locales = {
  en: () => import('./locales/en.json'),
  pl: () => import('./locales/pl.json'),
};

const signInHintsLocales = {
  en: () => import('./locales/signInHints.en.json'),
  pl: () => import('./locales/signInHints.pl.json'),
} satisfies Record<keyof typeof locales, unknown>;

/** Locale chunks are fetched only when i18next needs that language
 * and namespace. */
export const localeBackend: BackendModule = {
  type: 'backend',
  init: () => undefined,
  read: (language, namespace, callback) => {
    const load = (
      namespace === signInHintsNamespace ? signInHintsLocales : locales
    )[language as keyof typeof locales];
    if (!load) {
      callback(new Error(`Unsupported language: ${language}`), false);
      return;
    }
    void load().then(
      ({ default: messages }) => callback(null, messages),
      (error: unknown) =>
        callback(
          error instanceof Error ? error : new Error(String(error)),
          false,
        ),
    );
  },
};
