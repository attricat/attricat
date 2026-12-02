/**
 * What a person can enter on a record's form, apart from its layout. Kept
 * free of view imports so code that only needs this, such as the checks of
 * which blueprints offer a create form, stays outside the view registry.
 */
import type {
  Attribute,
  BlueprintWithAttributes,
  FormAttributeValue,
} from './api';
import { attributeValueTypes } from './valueTypes';

/** Attribute codes listed in a record schema's top-level `required`. */
export const recordSchemaRequiredAttributes = (schema: unknown): string[] =>
  typeof schema === 'object' &&
  schema !== null &&
  'required' in schema &&
  Array.isArray(schema.required)
    ? schema.required.filter((code): code is string => typeof code === 'string')
    : [];

/**
 * The blueprint as a create or migration form edits it. `readonly` keeps
 * people from changing a value, not from giving its first one: a record
 * schema can require a readonly attribute that nothing generates, so it stays
 * editable until the record holds a value for it.
 */
export const withFillableReadonlyAttributes = (
  blueprint: BlueprintWithAttributes,
  savedValues: readonly FormAttributeValue[],
): BlueprintWithAttributes => {
  const required = new Set(
    recordSchemaRequiredAttributes(blueprint.blueprint.record_schema),
  );
  const saved = new Set(savedValues.map((value) => value.attribute_code));
  const fillable = (attribute: Attribute) =>
    attribute.readonly === true &&
    !attribute.generated &&
    required.has(attribute.code) &&
    !saved.has(attribute.code);
  if (!blueprint.attributes.some(fillable)) return blueprint;
  return {
    ...blueprint,
    attributes: blueprint.attributes.map((attribute) =>
      fillable(attribute) ? { ...attribute, readonly: false } : attribute,
    ),
  };
};

/**
 * The attributes a new record's form shows: it leaves out those nothing can
 * be entered in and that hold no value yet, such as a number the server
 * generates on save, a balance, or a value a movement sets. A value given
 * in advance, such as a default, keeps its field, and so do owned records,
 * whose rows are entered with the new record.
 */
export const enterableOnCreate = (
  attributes: readonly Attribute[],
  values: Readonly<Record<string, string>>,
  movementManaged: ReadonlySet<string>,
) =>
  attributes.filter(
    (attribute) =>
      // Owned records, such as an order's lines, are read-only as a value
      // but entered on the create form as their table.
      attribute.value_type === attributeValueTypes.ownedRecords ||
      !(
        attribute.readonly === true ||
        attribute.generated ||
        attribute.balance ||
        movementManaged.has(attribute.code)
      ) ||
      (values[attribute.code] ?? '') !== '',
  );
