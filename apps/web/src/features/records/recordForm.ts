import { z } from 'zod';
import i18n from '../../i18n';
import type {
  Attribute,
  JsonSchema,
  NewAttributeValue,
  FormAttributeValue,
  RelationshipTargets,
} from './api';
import {
  scalarValueForField,
  typedScalarValueForField,
  valueForField,
} from './attributeValues';
import {
  jsonSchemaErrorMessage,
  jsonSchemaValidationErrors,
} from './jsonSchema';
import { attributeValueKinds, attributeValueTypes } from './valueTypes';
import { RELATIONSHIP_ID_JOINER, RELATIONSHIP_ID_SEPARATOR } from './constants';
import { attributeLabel } from './recordDisplay';

const ajvRequiredKeyword = 'required';

type RecordFormValidation = {
  fieldErrors: Record<string, string>;
  formError?: string;
};

export const valuesForForm = (
  attributes: readonly Attribute[],
  values: FormAttributeValue[],
  contextId: string | null = null,
): Record<string, string> => {
  return Object.fromEntries(
    attributes.map((attribute) => {
      const matching = values.filter(
        (value) =>
          value.attribute_code === attribute.code &&
          (value.context_id ?? null) === contextId,
      );
      if (attribute.value_type === attributeValueTypes.relationship) {
        return [
          attribute.code,
          matching
            .filter(
              (
                value,
              ): value is Extract<
                NewAttributeValue,
                { kind: typeof attributeValueKinds.relationship }
              > => value.kind === attributeValueKinds.relationship,
            )
            .map((value) => value.target_record_id)
            .join(RELATIONSHIP_ID_JOINER),
        ];
      }
      const scalar = matching.find(
        (
          value,
        ): value is Extract<
          NewAttributeValue,
          { kind: typeof attributeValueKinds.scalar }
        > => value.kind === attributeValueKinds.scalar,
      );
      return [attribute.code, valueForField(scalar?.value)];
    }),
  );
};

/** Form behavior contributed by a field's configured edit component. */
export type FieldEditRules = {
  validateValue?: (value: string) => string | undefined;
  preservesWhitespace?: boolean;
};

export const serializeAttributeValues = (
  attributes: readonly Attribute[],
  fields: Record<string, string>,
  contextId: string | null = null,
  fieldRules: ReadonlyMap<string, FieldEditRules> = new Map(),
): NewAttributeValue[] => {
  return attributes.flatMap<NewAttributeValue>(
    (attribute): NewAttributeValue[] => {
      if (attribute.value_type === attributeValueTypes.relationship) return [];
      const scalar = scalarValueForField(
        attribute,
        fields[attribute.code] ?? '',
        fieldRules.get(attribute.code)?.preservesWhitespace,
      );
      return scalar ? [{ ...scalar, context_id: contextId }] : [];
    },
  );
};

type RecordFormValidationMessages = {
  invalidRelationship: string;
  invalidValue: string;
  required: string;
  schema: string;
  /** A required attribute the form cannot set, such as a readonly one. */
  uneditableRequired: (attributeCode: string) => string;
};

/** Resolves validation messages in the active language at validation time. */
export const recordFormValidationMessages =
  (): RecordFormValidationMessages => ({
    invalidRelationship: i18n.t('records.invalidRelationshipValue'),
    invalidValue: i18n.t('records.invalidAttributeValue'),
    required: i18n.t('records.requiredAttributeValue'),
    schema: i18n.t('records.schemaValidationFailed'),
    uneditableRequired: (attributeCode) =>
      i18n.t('records.uneditableRequiredValue', {
        attribute: attributeCode.replaceAll('_', ' '),
      }),
  });

/**
 * Messages for entering a new value in place, as in a table row: a missing
 * value reads as required, as the server rejects it, and with `attributes`
 * an uneditable required attribute is named by its label.
 */
export const entryValidationMessages = (
  attributes?: readonly Attribute[],
): RecordFormValidationMessages => ({
  ...recordFormValidationMessages(),
  required: i18n.t('records.valueRequired'),
  ...(attributes && {
    uneditableRequired: (code: string) =>
      i18n.t('records.uneditableRequiredValue', {
        attribute: attributeLabel(
          attributes.find((attribute) => attribute.code === code) ?? { code },
        ),
      }),
  }),
});

/**
 * How many files each file attribute will hold, by code, for a form that
 * submits files with its values (such as files queued while creating a
 * record). Without it, file attributes save apart and are not checked.
 */
type FormFileCounts = Readonly<Record<string, number>>;

/** Required editable attributes that have no value yet. */
export const missingRequiredAttributes = (
  attributes: readonly Attribute[],
  fields: Record<string, string>,
  requiredCodes: ReadonlySet<string>,
  fileCounts?: FormFileCounts,
): Attribute[] =>
  attributes.filter((attribute) => {
    if (!requiredCodes.has(attribute.code) || attribute.readonly === true)
      return false;
    const value = fields[attribute.code] ?? '';
    if (attribute.value_type === attributeValueTypes.file)
      return fileCounts !== undefined && !(fileCounts[attribute.code] > 0);
    if (attribute.value_type === attributeValueTypes.relationship)
      return relationshipIdsForField(value).length === 0;
    return !value.trim();
  });

/**
 * The record schema a form checks before saving. The server assigns
 * generated attributes when it creates the record, so a form never has their
 * values and their top-level requirement is left to the server. So is that
 * of the `filled` attributes, which the server fills from a target the
 * user picked.
 */
export const formRecordSchema = (
  recordSchema: JsonSchema | null | undefined,
  attributes: readonly Attribute[],
  filled: ReadonlySet<string> = new Set(),
): JsonSchema | null | undefined => {
  if (
    typeof recordSchema !== 'object' ||
    recordSchema === null ||
    !Array.isArray(recordSchema.required)
  )
    return recordSchema;
  const generated = new Set([
    ...attributes
      .filter((attribute) => attribute.generated)
      .map((attribute) => attribute.code),
    ...filled,
  ]);
  if (generated.size === 0) return recordSchema;
  return {
    ...recordSchema,
    required: recordSchema.required.filter(
      (code: unknown) => typeof code !== 'string' || !generated.has(code),
    ),
  };
};

/**
 * The error of one field checked on its own, as an inline editor checks a
 * value before saving it.
 */
export const validateInlineField = (
  attribute: Attribute,
  value: string,
  requiredAttributes: readonly string[],
  rules?: FieldEditRules,
): string | undefined =>
  validateRecordForm(
    [attribute],
    { [attribute.code]: value },
    requiredAttributes,
    undefined,
    entryValidationMessages(),
    rules ? new Map([[attribute.code, rules]]) : undefined,
  ).fieldErrors[attribute.code];

export const validateRecordForm = (
  attributes: readonly Attribute[],
  fields: Record<string, string>,
  requiredAttributes: readonly string[] = [],
  recordSchema?: JsonSchema | null,
  messages: RecordFormValidationMessages = recordFormValidationMessages(),
  fieldRules: ReadonlyMap<string, FieldEditRules> = new Map(),
  fileCounts?: FormFileCounts,
): RecordFormValidation => {
  const fieldErrors: Record<string, string> = {};
  const document: Record<string, unknown> = {};
  // File values are validated by the server; the form only knows how many.
  const fileCodes = new Set<string>();

  for (const attribute of attributes) {
    const value = fields[attribute.code] ?? '';
    const required = requiredAttributes.includes(attribute.code);
    if (attribute.value_type === attributeValueTypes.file) {
      fileCodes.add(attribute.code);
      if (!fileCounts) continue;
      const count = fileCounts[attribute.code] ?? 0;
      if (required && count === 0)
        fieldErrors[attribute.code] = messages.required;
      else if (count > 0)
        document[attribute.code] = Array.from({ length: count }, () => ({}));
      continue;
    }
    if (attribute.value_type === attributeValueTypes.relationship) {
      const targetRecordIds = relationshipIdsForField(value);
      if (required && targetRecordIds.length === 0) {
        fieldErrors[attribute.code] = messages.required;
      } else if (!relationshipIdsAreValid(targetRecordIds)) {
        fieldErrors[attribute.code] = messages.invalidRelationship;
      } else if (targetRecordIds.length > 0) {
        document[attribute.code] = targetRecordIds;
      }
      continue;
    }

    if (required && !value.trim()) {
      fieldErrors[attribute.code] = messages.required;
      continue;
    }
    const rules = fieldRules.get(attribute.code);
    const configuredError = rules?.validateValue?.(value);
    if (configuredError) {
      fieldErrors[attribute.code] = configuredError;
      continue;
    }
    const scalar = typedScalarValueForField(
      attribute,
      value,
      rules?.preservesWhitespace,
    );
    if (value.trim() && !scalar) {
      fieldErrors[attribute.code] = messages.invalidValue;
    } else if (scalar) {
      const errors = jsonSchemaValidationErrors(
        scalar.value,
        attribute.value_schema,
      );
      if (errors === undefined || errors.length > 0)
        fieldErrors[attribute.code] =
          (errors && jsonSchemaErrorMessage(errors)) ?? messages.schema;
      document[attribute.code] = scalar.value;
    }
  }

  if (Object.keys(fieldErrors).length > 0) return { fieldErrors };
  const schemaErrors = jsonSchemaValidationErrors(document, recordSchema);
  if (schemaErrors === undefined)
    return {
      fieldErrors,
      formError: messages.schema,
    };
  const formError = schemaErrors
    .filter(
      (error) =>
        // Without counts, such as when upgrading a record, the record's
        // existing files can satisfy a required file attribute.
        (error.keyword === ajvRequiredKeyword && fileCounts !== undefined) ||
        !fileCodes.has(attributeCodeForSchemaError(error) ?? ''),
    )
    .map((error) => {
      const attributeCode = attributeCodeForSchemaError(error);
      if (
        attributeCode &&
        attributes.some((attribute) => attribute.code === attributeCode)
      ) {
        fieldErrors[attributeCode] ??=
          error.keyword === ajvRequiredKeyword
            ? messages.required
            : (jsonSchemaErrorMessage([error]) ?? messages.schema);
        return undefined;
      }
      if (attributeCode && error.keyword === ajvRequiredKeyword)
        return messages.uneditableRequired(attributeCode);
      return messages.schema;
    })
    .find(Boolean);
  return formError ? { fieldErrors, formError } : { fieldErrors };
};

const attributeCodeForSchemaError = (error: {
  instancePath: string;
  keyword: string;
  params: Record<string, unknown>;
}): string | undefined => {
  if (
    error.keyword === ajvRequiredKeyword &&
    typeof error.params.missingProperty === 'string'
  )
    return error.params.missingProperty;
  const [segment] = error.instancePath.split('/').filter(Boolean);
  return segment?.replaceAll('~1', '/').replaceAll('~0', '~');
};

// Kept apart from the form code, so the Explorer can use it without loading
// form validation.
export { allowedTargetBlueprints } from './relationshipTargets';

export const relationshipIdsForField = (value: string): string[] =>
  value
    .split(RELATIONSHIP_ID_SEPARATOR)
    .map((targetRecordId) => targetRecordId.trim())
    .filter(Boolean);

const relationshipIdsAreValid = (ids: string[]): boolean =>
  z.array(z.uuid()).safeParse(ids).success;

/** The value writes that link to a form's relationship targets in `contextId`. */
export const relationshipValueInputs = (
  relationships: readonly Pick<
    RelationshipTargets,
    'attribute_code' | 'target_record_ids'
  >[],
  contextId: string | null,
) =>
  relationships.flatMap((relationship) =>
    relationship.target_record_ids.map((target_record_id) => ({
      kind: attributeValueKinds.relationship,
      attribute_code: relationship.attribute_code,
      context_id: contextId,
      target_record_id,
    })),
  );

export const relationshipTargetsForForm = (
  attributes: readonly Attribute[],
  fields: Record<string, string>,
  contextId: string | null = null,
): RelationshipTargets[] => {
  return attributes
    .filter(
      (attribute) => attribute.value_type === attributeValueTypes.relationship,
    )
    .flatMap((attribute) => {
      const targetRecordIds = relationshipIdsForField(
        fields[attribute.code] ?? '',
      );
      const result = z.array(z.uuid()).safeParse(targetRecordIds);
      return result.success
        ? [
            {
              attribute_code: attribute.code,
              context_id: contextId,
              target_record_ids: result.data,
            },
          ]
        : [];
    });
};

/** The first of `codes` in the order the form shows its fields. */
export const firstInFieldOrder = (
  fieldOrder: readonly string[],
  codes: Iterable<string>,
) => {
  const wanted = new Set(codes);
  return fieldOrder.find((code) => wanted.has(code));
};

/** What the action bar reports as still blocking a save, most urgent first. */
export const recordFormStatusKinds = {
  errors: 'errors',
  required: 'required',
  confirm: 'confirm',
} as const;
export type RecordFormStatusKind =
  (typeof recordFormStatusKinds)[keyof typeof recordFormStatusKinds];

/**
 * The action bar's status: errors once a save was attempted, then required
 * fields left, then changes to confirm. `target` is the field or confirmation
 * to go to.
 */
export const recordFormStatus = ({
  errorIds,
  fieldOrder,
  missingRequiredCodes,
  pendingConfirmationIds,
  submitAttempted,
}: {
  /** Confirmations and field errors, in the order the summary lists them. */
  errorIds: readonly string[];
  fieldOrder: readonly string[];
  missingRequiredCodes: readonly string[];
  pendingConfirmationIds: readonly string[];
  submitAttempted: boolean;
}):
  | { kind: RecordFormStatusKind; count: number; target: string | undefined }
  | undefined => {
  if (submitAttempted && errorIds.length > 0)
    return {
      kind: recordFormStatusKinds.errors,
      count: errorIds.length,
      target: errorIds[0],
    };
  if (missingRequiredCodes.length > 0)
    return {
      kind: recordFormStatusKinds.required,
      count: missingRequiredCodes.length,
      target: firstInFieldOrder(fieldOrder, missingRequiredCodes),
    };
  if (pendingConfirmationIds.length > 0)
    return {
      kind: recordFormStatusKinds.confirm,
      count: pendingConfirmationIds.length,
      target: pendingConfirmationIds[0],
    };
  return undefined;
};
