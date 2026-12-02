import type { Attribute, BlueprintWithAttributes } from '../../records/api';
import { movementTargetFilledCodes } from '../../records/movements';
import { defaultFromDependents } from '../../records/formSuggestions';
import {
  entryValidationMessages,
  formRecordSchema,
  serializeAttributeValues,
  validateRecordForm,
} from '../../records/recordForm';
import {
  relationshipTargetsForForm,
  relationshipValueInputs,
} from '../../records/relationshipFormValues';
import {
  editableFormAttributes,
  recordSchemaRequiredAttributes,
} from '../../records/recordFormAttributes';
import {
  viewFieldEditComponents,
  viewFieldEditors,
} from '../viewFieldComponents';

/**
 * What a new record typed into an incoming relationship table's cells edits,
 * requires and submits. `field` is the relationship linking it to the page's
 * record, which is set by the table rather than typed into a cell.
 */
export const incomingRowModel = ({
  blueprint,
  columns,
  contextId,
  field,
}: {
  blueprint: BlueprintWithAttributes;
  columns: readonly Attribute[];
  contextId: string | null;
  field: string;
}) => {
  const attributes = blueprint.attributes;
  const editable = editableFormAttributes(attributes, {
    contextId,
    defaultContextId: contextId,
  }).filter((attribute) => attribute.code !== field);
  const cells = new Map(
    editable
      .filter((attribute) =>
        columns.some((column) => column.code === attribute.code),
      )
      .map((attribute) => [attribute.code, attribute]),
  );
  const link = attributes.find((attribute) => attribute.code === field);
  const editComponents = viewFieldEditComponents(
    blueprint.blueprint.views.detail,
  );
  const fieldRules = viewFieldEditors(editComponents, editable);
  const requiredAttributes = recordSchemaRequiredAttributes(
    blueprint.blueprint.record_schema,
  ).filter(
    (code) =>
      !attributes.find((attribute) => attribute.code === code)?.generated,
  );
  /** Fields the server fills from the movement target picked in `values`. */
  const filledByTarget = (values: Record<string, string>) =>
    movementTargetFilledCodes(blueprint.blueprint.movements, values);
  // Copied by `default_from` from the page's record when the link is set.
  const linkDefaults = defaultFromDependents(attributes, field).map(
    (attribute) => attribute.code,
  );
  /**
   * Checks the cells and the link, as the record form checks its fields.
   * While the page's record is unsaved, values copied from it are left to
   * the server, which fills them when the row is created with it.
   */
  const validate = (
    values: Record<string, string>,
    { linkUnsaved = false }: { linkUnsaved?: boolean } = {},
  ) => {
    const filled = new Set([
      ...filledByTarget(values),
      ...(linkUnsaved
        ? linkDefaults.filter((code) => !values[code]?.trim())
        : []),
    ]);
    return validateRecordForm(
      link ? [...cells.values(), link] : [...cells.values()],
      values,
      requiredAttributes.filter((code) => !filled.has(code)),
      formRecordSchema(blueprint.blueprint.record_schema, attributes, filled),
      entryValidationMessages(attributes),
      fieldRules,
    );
  };
  /**
   * The new record's values: its cells, plus the fields `alsoSubmitted`
   * names, and the link to the page's record taken from `values`.
   */
  const recordValues = (
    values: Record<string, string>,
    alsoSubmitted: (code: string) => boolean,
  ) => {
    if (!link) throw new Error('the linking relationship is missing');
    const submitted = editable.filter(
      (attribute) => cells.has(attribute.code) || alsoSubmitted(attribute.code),
    );
    return [
      ...serializeAttributeValues(submitted, values, contextId, fieldRules),
      ...relationshipValueInputs(
        relationshipTargetsForForm([...submitted, link], values),
        contextId,
      ),
    ];
  };
  return {
    cells,
    editComponents,
    filledByTarget,
    link,
    recordValues,
    requiredAttributes,
    validate,
  };
};

export type IncomingRowModel = ReturnType<typeof incomingRowModel>;
