import {
  type Attribute,
  type BlueprintWithAttributes,
  type FormAttributeValue,
  type ViewDefinition,
} from './api';
import { statusLocks } from './status';
import type { FileMetadata } from '../files/schemas';
import { isHiddenByDefault } from './attributeVisibility';
import {
  attributeContextEditability,
  REUSABLE_ATTRIBUTE_NAMESPACE_SEPARATOR,
} from './constants';
import { attributeValueKinds, attributeValueTypes } from './valueTypes';
import {
  componentPlacedFields,
  viewPlacedFields,
} from '../views/viewFieldComponents';
import { recordHeadingComponentId } from '../views/components/blocks/RecordHeadingDefinition';
import { isLayoutView } from '../views/layoutView';

const inContext = (
  value: { context_id?: string | null },
  contextId: string | null,
) => (value.context_id ?? null) === contextId;

/** Whether an attribute can only be edited in the default context. */
export const isDefaultContextOnly = (
  attribute: Attribute,
  contextId: string | null,
  defaultContextId: string | null,
) =>
  contextId !== defaultContextId &&
  attribute.context_editable === attributeContextEditability.default;

/** Attributes the current user can change in the selected context. */
export const editableFormAttributes = (
  attributes: readonly Attribute[],
  {
    contextId,
    defaultContextId,
    usesFormLayout = false,
    requiredCodes = [],
  }: {
    contextId: string | null;
    defaultContextId: string | null;
    /**
     * Fields are laid out by default for forms, which leaves out attributes
     * hidden from forms, rather than by a view.
     */
    usesFormLayout?: boolean;
    /** Required attributes stay editable even when hidden from forms. */
    requiredCodes?: Iterable<string>;
  },
) => {
  const required = new Set(requiredCodes);
  return attributes.filter(
    (attribute) =>
      !attribute.readonly &&
      attribute.extension_type?.available !== false &&
      !isDefaultContextOnly(attribute, contextId, defaultContextId) &&
      (!usesFormLayout ||
        required.has(attribute.code) ||
        attribute.code.includes(REUSABLE_ATTRIBUTE_NAMESPACE_SEPARATOR) ||
        !isHiddenByDefault(attribute, 'form')),
  );
};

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
 * in advance, such as a default, keeps its field.
 */
export const enterableOnCreate = (
  attributes: readonly Attribute[],
  values: Readonly<Record<string, string>>,
  movementManaged: ReadonlySet<string>,
) =>
  attributes.filter(
    (attribute) =>
      !(
        attribute.readonly === true ||
        attribute.generated ||
        attribute.balance ||
        movementManaged.has(attribute.code)
      ) || (values[attribute.code] ?? '') !== '',
  );

/** Views that do not place fields and render the default layout instead. */
const usesDefaultLayout = (view: ViewDefinition | undefined) =>
  !isLayoutView(view);

/**
 * Required attributes the form layout does not render. A form shows them after
 * the layout so Save is never blocked by a field the user cannot see.
 */
export const unplacedRequiredAttributes = (
  attributes: readonly Attribute[],
  view: ViewDefinition | undefined,
  requiredCodes: readonly string[],
) => {
  // Without a detail view the form lays out fields not hidden from forms;
  // non-layout views render every field not hidden from details. See
  // RecordView.
  const fallbackScope = view ? 'detail' : 'form';
  const usesFallback = usesDefaultLayout(view);
  const placed = viewPlacedFields(view);
  return attributes.filter(
    (attribute) =>
      requiredCodes.includes(attribute.code) &&
      (usesFallback
        ? isHiddenByDefault(attribute, fallbackScope)
        : !placed.has(attribute.code)),
  );
};

/**
 * Editable attributes the detail view does not render, so an editor can
 * still offer them.
 */
export const unplacedEditableAttributes = (
  attributes: readonly Attribute[],
  view: ViewDefinition | undefined,
) => {
  const usesFallback = usesDefaultLayout(view);
  const placed = viewPlacedFields(view);
  return attributes.filter((attribute) =>
    usesFallback
      ? isHiddenByDefault(attribute, 'detail') &&
        !isHiddenByDefault(attribute, 'form')
      : !placed.has(attribute.code) && !isHiddenByDefault(attribute, 'form'),
  );
};

/**
 * Editable attributes the record heading displays. The heading shows values
 * only, so editors offer these fields first, in heading order.
 */
export const headingEditableAttributes = (
  attributes: readonly Attribute[],
  view: ViewDefinition | undefined,
) =>
  componentPlacedFields(view, recordHeadingComponentId).flatMap((code) =>
    attributes.filter((attribute) => attribute.code === code),
  );

/** Keeps only smart fill suggestions for editable scalar attributes. */
export const smartFillFormFields = (
  editableAttributes: readonly Attribute[],
  values: Record<string, string>,
): Record<string, string> => {
  const editableCodes = new Set(
    editableAttributes
      .filter(
        (attribute) =>
          attribute.value_type !== attributeValueTypes.relationship &&
          attribute.value_type !== attributeValueTypes.file,
      )
      .map((attribute) => attribute.code),
  );
  return Object.fromEntries(
    Object.entries(values).filter(([code]) => editableCodes.has(code)),
  );
};

export const hasLocalFormValue = (
  existingValues: readonly FormAttributeValue[],
  attributeCode: string,
  contextId: string | null,
) =>
  existingValues.some(
    (item) =>
      item.attribute_code === attributeCode && inContext(item, contextId),
  );

export const filesForAttribute = (
  existingValues: readonly FormAttributeValue[],
  attributeCode: string,
  contextId: string | null,
): FileMetadata[] =>
  existingValues.find(
    (
      item,
    ): item is Extract<
      FormAttributeValue,
      { kind: typeof attributeValueKinds.file }
    > =>
      item.kind === attributeValueKinds.file &&
      item.attribute_code === attributeCode &&
      inContext(item, contextId),
  )?.files ?? [];

/**
 * Which fields a record form edits, which it submits, and the order it shows
 * them in. `showAllAttributes` lists every field instead of the detail view's
 * layout; `shownView` is the layout the form renders.
 */
export const recordFormLayout = ({
  blueprint,
  contextId,
  defaultContextId,
  requiredAttributes,
  savedValues,
  showAllAttributes,
  shownView,
}: {
  blueprint: BlueprintWithAttributes | undefined;
  contextId: string | null;
  defaultContextId: string | null;
  requiredAttributes: readonly string[];
  savedValues: readonly FormAttributeValue[];
  showAllAttributes: boolean;
  shownView: ViewDefinition | undefined;
}) => {
  const detailView = blueprint?.blueprint.views.detail;
  // Required by the caller or, in the default context, by the record schema.
  const requiredCodes = new Set([
    ...requiredAttributes,
    ...(blueprint && contextId === defaultContextId
      ? recordSchemaRequiredAttributes(blueprint.blueprint.record_schema)
      : []),
  ]);
  const editableAttributes = editableFormAttributes(
    blueprint?.attributes ?? [],
    {
      contextId,
      defaultContextId,
      requiredCodes,
      usesFormLayout: Boolean(blueprint && !showAllAttributes && !detailView),
    },
  );
  const lockedAttributes = statusLocks(
    blueprint?.attributes ?? [],
    savedValues,
    contextId,
    [],
  );
  // Locked values are never resubmitted; the server rejects any change.
  const submittedAttributes = editableAttributes.filter(
    (attribute) => lockedAttributes[attribute.code] === undefined,
  );
  // The heading only displays values, so its fields are edited first.
  const headingFields =
    detailView && !showAllAttributes
      ? headingEditableAttributes(editableAttributes, detailView)
      : [];
  // Editable fields the layout leaves out.
  const otherAttributes =
    blueprint && !showAllAttributes
      ? [
          ...new Set([
            ...(detailView
              ? unplacedEditableAttributes(editableAttributes, detailView)
              : []),
            ...unplacedRequiredAttributes(editableAttributes, detailView, [
              ...requiredCodes,
            ]),
          ]),
        ]
      : [];
  // Fields in the order the form shows them, to go to the first error.
  const fieldOrder = [
    ...new Set([
      ...headingFields.map((attribute) => attribute.code),
      ...viewPlacedFields(shownView),
      ...otherAttributes.map((attribute) => attribute.code),
      ...editableAttributes.map((attribute) => attribute.code),
    ]),
  ];
  return {
    editableAttributes,
    fieldOrder,
    headingFields,
    lockedAttributes,
    otherAttributes,
    requiredCodes,
    submittedAttributes,
  };
};
