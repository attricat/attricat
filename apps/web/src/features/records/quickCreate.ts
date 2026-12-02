import type { Attribute, BlueprintWithAttributes, ViewDefinition } from './api';
import type { RecordSearchFilter } from './schemas';
import type { RelationshipTargetFilter } from './components/relationshipScope';
import { attributeFilterOperators, RELATIONSHIP_ID_JOINER } from './constants';
import { relationshipPathSeparator } from '../explorer/constants';
import { attributeValueTypes } from './valueTypes';
import { recordSchemaRequiredAttributes } from './recordFormAttributes';
import { namedViews, viewBlockTypes } from '../views/schemas';

/** Whether the quick form may place an attribute: one a person enters. */
const enterable = (attribute: Attribute) =>
  !attribute.readonly &&
  !attribute.generated &&
  !attribute.balance &&
  attribute.value_type !== attributeValueTypes.ownedRecords;

const fieldListOf = (view: unknown): string[] =>
  typeof view === 'object' &&
  view !== null &&
  'fields' in view &&
  Array.isArray(view.fields)
    ? view.fields.filter((field): field is string => typeof field === 'string')
    : [];

/** The local attributes a `dropdown_option` label reads, in order. */
export const labelAttributeCodes = (blueprint: BlueprintWithAttributes) =>
  fieldListOf(blueprint.blueprint.views[viewBlockTypes.dropdownOption]).filter(
    (field) => !field.includes(relationshipPathSeparator),
  );

/**
 * The fields a quick-create form shows: the `quick_create` view's fields,
 * then every required attribute it leaves out, so the form can always be
 * saved. Without the view, the required attributes; without those, the
 * label's local fields. Empty means the form shows the full detail layout.
 * Fields the caller fills in itself (`fixed`) are left out.
 */
export const quickCreateFieldCodes = (
  blueprint: BlueprintWithAttributes,
  fixed: ReadonlySet<string> = new Set(),
): string[] => {
  const byCode = new Map(
    blueprint.attributes.map((attribute) => [attribute.code, attribute]),
  );
  const keep = (codes: readonly string[]) =>
    codes.filter((code) => {
      const attribute = byCode.get(code);
      return (
        attribute !== undefined && enterable(attribute) && !fixed.has(code)
      );
    });
  const required = recordSchemaRequiredAttributes(
    blueprint.blueprint.record_schema,
  );
  const listed = fieldListOf(blueprint.blueprint.views[namedViews.quickCreate]);
  const chosen = [...new Set(keep([...listed, ...required]))];
  if (chosen.length > 0 || listed.length > 0) return chosen;
  return [...new Set(keep(labelAttributeCodes(blueprint)))];
};

/** A layout placing `codes` one after another. */
export const quickCreateLayout = (
  codes: readonly string[],
): ViewDefinition => ({
  type: viewBlockTypes.stack,
  children: codes.map((field) => ({ type: viewBlockTypes.field, field })),
});

/**
 * The values a record created for a relationship picker starts with: the
 * picker's typed query in the label's first text field, the values its
 * `picker_filter` requires exactly, and the records its `target_scope`
 * limits a relationship to.
 */
export const quickCreateInitialValues = ({
  blueprint,
  query,
  targetFilters,
  targetValueFilters,
}: {
  blueprint: BlueprintWithAttributes;
  query?: string;
  targetFilters?: readonly RelationshipTargetFilter[];
  targetValueFilters?: readonly RecordSearchFilter[];
}): { values: Record<string, string>; fixed: Set<string> } => {
  const byCode = new Map(
    blueprint.attributes.map((attribute) => [attribute.code, attribute]),
  );
  const values: Record<string, string> = {};
  const fixed = new Set<string>();
  for (const filter of targetValueFilters ?? []) {
    const attribute = byCode.get(filter.field);
    if (
      filter.operator !== attributeFilterOperators.eq ||
      !attribute ||
      !enterable(attribute)
    )
      continue;
    values[filter.field] = String(filter.value);
    fixed.add(filter.field);
  }
  for (const filter of targetFilters ?? []) {
    const attribute = byCode.get(filter.field);
    if (
      attribute?.value_type !== attributeValueTypes.relationship ||
      filter.selected_target_ids.length === 0
    )
      continue;
    values[filter.field] = filter.selected_target_ids.join(
      RELATIONSHIP_ID_JOINER,
    );
    fixed.add(filter.field);
  }
  const text = query?.trim();
  const labelField = labelAttributeCodes(blueprint).find((code) => {
    const attribute = byCode.get(code);
    return (
      attribute?.value_type === attributeValueTypes.string &&
      enterable(attribute) &&
      !fixed.has(code)
    );
  });
  if (text && labelField) values[labelField] = text;
  return { values, fixed };
};
