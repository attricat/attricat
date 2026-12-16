import { useTranslation } from 'react-i18next';
import { signInHintsNamespace } from '../../../i18n/localeBackend';

/** The hints' own strings, which load only where hints are shown. */
export const useHintTranslation = () => useTranslation(signInHintsNamespace);
