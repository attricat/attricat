import { useTranslation } from 'react-i18next';
import type {
  Attribute,
  BlueprintWithAttributes,
  FormAttributeValue,
} from '../api';
import { movementTargetFilledCodes } from '../movements';
import { attributeLabel } from '../recordDisplay';
import {
  formRecordSchema,
  recordFormValidationMessages,
  validateRecordForm,
  type FieldEditRules,
} from '../recordForm';
import {
  savedStatusState,
  statusConfiguration,
  statusTransitionDenial,
} from '../status';
import { useStatusTransitionDenialText } from '../useStatusTransitionDenialText';

// Creating and migrating a record have no saved status edges or parent
// contexts.
const noStatusParentContextIds: readonly string[] = [];
const noStatusTransitions: readonly [] = [];

/**
 * Checks a new or migrated record's fields: values, the record schema in the
 * default context, and status changes from the saved status.
 */
export const useRecordFormValidation = ({
  blueprint,
  contextId,
  defaultContextId,
  editableAttributes,
  fieldEditors,
  fileCounts,
  isNewRecord,
  requiredCodes,
  savedValues,
}: {
  blueprint: BlueprintWithAttributes | undefined;
  contextId: string | null;
  defaultContextId: string | null;
  editableAttributes: readonly Attribute[];
  fieldEditors: ReadonlyMap<string, FieldEditRules>;
  fileCounts: Readonly<Record<string, number>> | undefined;
  /** A migration fills what the target schema requires instead. */
  isNewRecord: boolean;
  requiredCodes: ReadonlySet<string>;
  savedValues: readonly FormAttributeValue[];
}) => {
  const { t } = useTranslation();
  const denialText = useStatusTransitionDenialText();
  return (fields: Record<string, string>) => {
    if (!blueprint) return { fieldErrors: {} };
    // The server fills these from the target the user picked.
    const filled = movementTargetFilledCodes(
      blueprint.blueprint.movements,
      fields,
    );
    const validation = validateRecordForm(
      editableAttributes,
      fields,
      // Schema-required fields read as required rather than as a schema
      // failure once they are cleared.
      [...requiredCodes].filter((code) => !filled.has(code)),
      contextId === defaultContextId
        ? formRecordSchema(
            blueprint.blueprint.record_schema,
            blueprint.attributes,
            filled,
          )
        : undefined,
      {
        ...recordFormValidationMessages(),
        // A new record only needs a value.
        ...(isNewRecord && { required: t('records.valueRequired') }),
        uneditableRequired: (attributeCode) =>
          t('records.uneditableRequiredValue', {
            attribute: attributeLabel(
              blueprint.attributes.find(
                (attribute) => attribute.code === attributeCode,
              ) ?? { code: attributeCode },
            ),
          }),
      },
      fieldEditors,
      fileCounts,
    );
    for (const attribute of editableAttributes) {
      const config = statusConfiguration(attribute);
      if (!config) continue;
      const saved = savedStatusState(
        attribute,
        savedValues,
        contextId,
        noStatusParentContextIds,
      );
      const denial = statusTransitionDenial(config, {
        attributeCode: attribute.code,
        baseline: saved.current,
        inherited: saved.inherited,
        selected: fields[attribute.code] ?? '',
        transitions: noStatusTransitions,
      });
      if (denial) validation.fieldErrors[attribute.code] = denialText(denial);
    }
    return validation;
  };
};
