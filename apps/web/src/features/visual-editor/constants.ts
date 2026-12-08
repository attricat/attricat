import {
  attributesKey,
  codeKey,
  discriminatorKey,
  fieldKey,
  fieldsKey,
  fromKey,
  includesKey,
  nameKey,
  targetBlueprintKey,
  targetBlueprintsKey,
  valueTypeKey,
  viewsKey,
} from '../definition-editor/constants';
import { attributeValueTypes } from '../records/valueTypes';
import { namedViews, viewBlockTypes } from '../views/schemas';

/**
 * What a field holds, in the words of the visual editor. Each kind is a
 * `value_type`, sometimes with a `value_schema` annotation that refines it.
 */
export const fieldKinds = {
  text: 'text',
  choice: 'choice',
  number: 'number',
  integer: 'integer',
  boolean: 'boolean',
  date: 'date',
  datetime: 'datetime',
  time: 'time',
  link: 'link',
  file: 'file',
  person: 'person',
  /** A string with `x-attricat-status`; edited in YAML. */
  status: 'status',
  ownedRecords: 'owned_records',
  /** An attribute selected from an included mixin with `from`. */
  included: 'included',
  /** A value type the visual editor does not know. */
  other: 'other',
} as const;
export type FieldKind = (typeof fieldKinds)[keyof typeof fieldKinds];

/** Kinds offered when adding a field or changing what it holds. */
export const pickableFieldKinds = [
  fieldKinds.text,
  fieldKinds.choice,
  fieldKinds.number,
  fieldKinds.integer,
  fieldKinds.boolean,
  fieldKinds.date,
  fieldKinds.datetime,
  fieldKinds.time,
  fieldKinds.link,
  fieldKinds.file,
  fieldKinds.person,
] as const satisfies readonly FieldKind[];
export type PickableFieldKind = (typeof pickableFieldKinds)[number];

/**
 * Kinds offered for a reusable attribute. A file needs a `file_policy`,
 * which is set up in YAML.
 */
export const reusablePickableFieldKinds = pickableFieldKinds.filter(
  (kind) => kind !== fieldKinds.file,
);

/**
 * Where an attribute is: its position in a blueprint's `attributes`, or
 * the whole document of a reusable attribute.
 */
export const standaloneAttribute = 'standalone';
export type AttributeLocation = number | typeof standaloneAttribute;

/** The value type that stores each kind the visual editor can create. */
export const fieldKindValueTypes = {
  [fieldKinds.text]: attributeValueTypes.string,
  [fieldKinds.choice]: attributeValueTypes.string,
  [fieldKinds.person]: attributeValueTypes.string,
  [fieldKinds.number]: attributeValueTypes.number,
  [fieldKinds.integer]: attributeValueTypes.integer,
  [fieldKinds.boolean]: attributeValueTypes.boolean,
  [fieldKinds.date]: attributeValueTypes.date,
  [fieldKinds.datetime]: attributeValueTypes.datetime,
  [fieldKinds.time]: attributeValueTypes.time,
  [fieldKinds.link]: attributeValueTypes.relationship,
  [fieldKinds.file]: attributeValueTypes.file,
} as const satisfies Record<PickableFieldKind, string>;

/**
 * Kinds whose value can name a record: in its picker label, page title or
 * page heading.
 */
export const labelFieldKinds: ReadonlySet<FieldKind> = new Set([
  fieldKinds.text,
  fieldKinds.choice,
  fieldKinds.number,
  fieldKinds.integer,
  fieldKinds.date,
  fieldKinds.datetime,
  fieldKinds.time,
  fieldKinds.status,
  fieldKinds.included,
]);

/** Kinds whose fields can start with a default value. */
export const defaultableFieldKinds: ReadonlySet<FieldKind> = new Set([
  fieldKinds.text,
  fieldKinds.choice,
  fieldKinds.number,
  fieldKinds.integer,
  fieldKinds.boolean,
  fieldKinds.date,
  fieldKinds.datetime,
  fieldKinds.time,
]);

/**
 * Definition keys the visual editor reads and writes, named once with the
 * YAML editor's where it has them.
 */
export const definitionKeys = {
  attributes: attributesKey,
  cardinality: 'cardinality',
  code: codeKey,
  columns: 'columns',
  defaultValue: 'default_value',
  description: 'description',
  dropdownOption: 'dropdown_option',
  facetable: 'facetable',
  field: fieldKey,
  fields: fieldsKey,
  filePolicy: 'file_policy',
  formatVersion: 'format_version',
  from: fromKey,
  includes: includesKey,
  kind: 'kind',
  name: nameKey,
  readonly: 'readonly',
  recordSchema: 'record_schema',
  searchable: 'searchable',
  table: 'table',
  targetBlueprint: targetBlueprintKey,
  targetBlueprintCode: 'target_blueprint_code',
  targetBlueprints: targetBlueprintsKey,
  targetCardinality: 'target_cardinality',
  type: discriminatorKey,
  valueSchema: 'value_schema',
  valueType: valueTypeKey,
  views: viewsKey,
} as const;

/** Top-level keys the visual editor shows and edits itself. */
export const visualBlueprintKeys: ReadonlySet<string> = new Set([
  definitionKeys.formatVersion,
  definitionKeys.code,
  definitionKeys.name,
  definitionKeys.description,
  definitionKeys.kind,
  definitionKeys.attributes,
  definitionKeys.recordSchema,
  definitionKeys.views,
]);

/** Attribute keys the visual editor shows and edits itself. */
export const visualAttributeKeys: ReadonlySet<string> = new Set([
  definitionKeys.code,
  definitionKeys.name,
  definitionKeys.description,
  definitionKeys.valueType,
  definitionKeys.valueSchema,
  definitionKeys.defaultValue,
  definitionKeys.readonly,
  definitionKeys.targetBlueprint,
  definitionKeys.targetBlueprints,
  definitionKeys.cardinality,
  definitionKeys.from,
]);

/** Reusable attribute keys the visual editor shows and edits itself. */
export const visualReusableAttributeKeys: ReadonlySet<string> = new Set([
  definitionKeys.code,
  definitionKeys.name,
  definitionKeys.valueType,
  definitionKeys.valueSchema,
  definitionKeys.defaultValue,
  definitionKeys.readonly,
  definitionKeys.targetBlueprintCode,
  definitionKeys.cardinality,
  definitionKeys.searchable,
  definitionKeys.facetable,
]);

/** JSON Schema keywords the visual editor edits. */
export const schemaKeywords = {
  enum: 'enum',
  format: 'format',
  maxLength: 'maxLength',
  maximum: 'maximum',
  minLength: 'minLength',
  minimum: 'minimum',
  properties: 'properties',
  required: 'required',
  type: 'type',
} as const;

/** JSON Schema types of the schemas the visual editor writes. */
export const jsonSchemaTypes = {
  integer: 'integer',
  number: 'number',
  object: 'object',
  string: 'string',
} as const;

/** The `x-attricat-principal` annotation version the editor writes. */
export const principalAnnotationVersion = 1;

/** Text formats a text field can require, as JSON Schema `format`s. */
export const textFormats = {
  email: 'email',
  uri: 'uri',
} as const;
export type TextFormat = (typeof textFormats)[keyof typeof textFormats];

/** The view block type that lists one attribute. */
export const fieldBlockType = 'field';

/**
 * The views the visual editor's Views tab edits, in the order it lists them
 * and writes new ones into `views`.
 */
export const visualViewNames = [
  viewBlockTypes.dropdownOption,
  viewBlockTypes.pageTitle,
  namedViews.detail,
  viewBlockTypes.table,
  viewBlockTypes.explorer,
  namedViews.quickCreate,
  namedViews.linkedCreate,
] as const;
export type VisualViewName = (typeof visualViewNames)[number];

/** Whether view `name` is one the Views tab edits. */
export const isVisualViewName = (name: string): name is VisualViewName =>
  (visualViewNames as readonly string[]).includes(name);

/** Keys of views the visual editor reads and writes. */
export const viewKeys = {
  actions: 'actions',
  browseBy: 'browse_by',
  columns: 'columns',
  componentId: 'id',
  componentVersion: 'version',
  field: fieldKey,
  fields: fieldsKey,
  label: 'label',
  link: 'link',
  listed: 'listed',
  renderer: 'renderer',
  separator: 'separator',
  sourceBlueprint: 'source_blueprint',
  type: discriminatorKey,
} as const;

/** The most actions `views.linked_create` may declare, as the API enforces. */
export const maxLinkedCreateActions = 8;

/**
 * Rows an incoming relationship table can show on a page; the API's default
 * limit is the largest.
 */
export const incomingPageSizes = [10, 25, 50] as const;
/** The page size a new incoming relationship list starts with. */
export const defaultIncomingPageSize = incomingPageSizes[0];

/** What a new field or choice is called before it has a label. */
export const fallbackCode = 'field';
/** The longest code the visual editor derives from a label. */
export const maxDerivedCodeLength = 64;
