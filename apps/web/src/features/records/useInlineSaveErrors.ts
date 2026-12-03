import { useTranslation } from 'react-i18next';
import { checkViolationError } from '../../api/checkViolations';
import { useViolationText } from '../../components/useViolationText';
import { violationFieldErrors } from './checkViolations';
import { schemaMismatchField } from './recordFieldSaves';
import type { useRecordFieldSaves } from './useRecordFieldSaves';

/** Sorts a failed inline save into errors by field and one for the record. */
export const useInlineSaveErrors = (
  {
    conflict,
    error,
    pending,
  }: Pick<
    ReturnType<typeof useRecordFieldSaves>,
    'conflict' | 'error' | 'pending'
  >,
  editableCodes: string[],
) => {
  const { t } = useTranslation();
  const violationText = useViolationText();
  const violations = checkViolationError(error);
  const placedViolations = violations
    ? violationFieldErrors(violations.violations, editableCodes, violationText)
    : undefined;
  const schemaField = schemaMismatchField(error, editableCodes);
  const serverErrors: Record<string, string> = {
    ...placedViolations?.fieldErrors,
    ...(schemaField && {
      [schemaField.code]: {
        missing: t('records.valueRequired'),
        forbidden: t('records.valueNotAllowed'),
        invalid: t('records.schemaValidationFailed'),
      }[schemaField.reason],
    }),
  };
  // A change only reads as not saved once a save failed; marking fields
  // while a save is in flight would shift the layout under the pointer.
  const fieldErrors: Readonly<Record<string, string>> = error
    ? Object.fromEntries(
        Object.keys(pending).map((code) => [
          code,
          serverErrors[code] ?? t('records.changeNotSaved'),
        ]),
      )
    : {};
  const unplacedViolations = placedViolations?.unplaced;
  // Errors no field can show, and violations of fields not on the page.
  const generalError =
    error &&
    !conflict &&
    (Object.keys(serverErrors).length === 0 ||
      (unplacedViolations?.length ?? 0) > 0)
      ? error
      : undefined;
  return { fieldErrors, generalError, unplacedViolations };
};
