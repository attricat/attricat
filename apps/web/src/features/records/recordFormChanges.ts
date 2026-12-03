import type { Attribute } from './api';
import { attributeLabel } from './recordDisplay';
import { attributeValueTypes } from './valueTypes';

type FormFields = Readonly<Record<string, string>>;
/** Files queued for the new record, by attribute code. */
type QueuedFileCounts = Readonly<Record<string, number>>;

const hasQueuedFile = (
  fileCounts: QueuedFileCounts | undefined,
  code: string,
) => (fileCounts?.[code] ?? 0) > 0;

/** Whether any file waits to be uploaded with the record. */
export const hasQueuedFiles = (fileCounts: QueuedFileCounts | undefined) =>
  Object.values(fileCounts ?? {}).some((count) => count > 0);

/** Codes of the fields whose value differs from the one the form started with. */
export const changedFieldCodes = (
  attributes: readonly Attribute[],
  initialFields: FormFields,
  fields: FormFields,
  fileCounts: QueuedFileCounts | undefined,
) =>
  new Set(
    attributes
      .filter(({ code, value_type: valueType }) =>
        valueType === attributeValueTypes.file
          ? hasQueuedFile(fileCounts, code)
          : (fields[code] ?? '') !== (initialFields[code] ?? ''),
      )
      .map(({ code }) => code),
  );

/**
 * Codes of the attributes the user emptied, which the submitted values can't
 * say by leaving them out. Relationships and files are submitted whole.
 */
export const clearedFieldCodes = (
  attributes: readonly Attribute[],
  initialFields: FormFields,
  fields: FormFields,
) =>
  attributes
    .filter(
      ({ code, value_type: valueType }) =>
        valueType !== attributeValueTypes.relationship &&
        valueType !== attributeValueTypes.file &&
        initialFields[code]?.trim() &&
        !fields[code]?.trim(),
    )
    .map(({ code }) => code);

/**
 * The field errors to show: the server's, then the form's own for fields the
 * user changed, or every field once a save was attempted.
 */
export const visibleFieldErrors = ({
  fieldErrors,
  fileCounts,
  serverFieldErrors,
  submitAttempted,
  touchedCodes,
}: {
  fieldErrors: FormFields;
  fileCounts: QueuedFileCounts | undefined;
  serverFieldErrors: FormFields;
  submitAttempted: boolean;
  touchedCodes: ReadonlySet<string>;
}): Record<string, string> => {
  const shown = Object.entries(fieldErrors).filter(
    ([code]) => submitAttempted || touchedCodes.has(code),
  );
  return Object.fromEntries(
    Object.entries({
      ...serverFieldErrors,
      ...Object.fromEntries(shown),
    }).filter(
      // Queuing a file fills a required file field without a field change.
      ([code]) => !hasQueuedFile(fileCounts, code),
    ),
  );
};

/** The fields with an error, in the order the form shows them. */
export const fieldErrorItems = (
  attributes: readonly Attribute[],
  fieldOrder: readonly string[],
  fieldErrors: FormFields,
) => {
  const byCode = new Map(
    attributes.map((attribute) => [attribute.code, attribute]),
  );
  return fieldOrder.flatMap((code) => {
    const message = fieldErrors[code];
    const attribute = byCode.get(code);
    return message && attribute
      ? [{ id: code, label: attributeLabel(attribute), message }]
      : [];
  });
};
