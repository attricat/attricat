import { parseStrictYaml } from '../../components/yamlSyntax';
import { STATUS_SCHEMA_KEY } from '../records/status';
import { ENUM_LABELS_SCHEMA_KEY } from '../records/enumLabels';
import { attributeValueTypes } from '../records/valueTypes';
import { PRINCIPAL_SCHEMA_KEY } from '../principals/constants';
import {
  definitionKeys as keys,
  fieldKinds,
  schemaKeywords,
  textFormats,
  visualAttributeKeys,
  visualBlueprintKeys,
  visualReusableAttributeKeys,
  type FieldKind,
  type TextFormat,
} from './constants';
import { readEmbeddedSchema, type JsonObject } from './embeddedSchema';

export type ChoiceOption = { code: string; label: string };

/** One attribute as the visual editor shows it. */
export type VisualAttribute = {
  /** Its position in `attributes`. */
  index: number;
  code: string;
  name?: string;
  description?: string;
  kind: FieldKind;
  valueType?: string;
  /** The mixin attribute it selects, as `alias.code`. */
  from?: string;
  required: boolean;
  readonly: boolean;
  defaultValue?: string | number | boolean;
  minLength?: number;
  maxLength?: number;
  minimum?: number;
  maximum?: number;
  format?: TextFormat;
  choices?: ChoiceOption[];
  /** Blueprint codes a link may point to; empty for any blueprint. */
  targets: string[];
  cardinality?: string;
  principalKinds?: string[];
  statusOptions?: ChoiceOption[];
  /** Keys the visual editor leaves to YAML, such as `tags`. */
  advancedKeys: string[];
  /** Whether `value_schema` says more than the visual editor shows. */
  customValidation: boolean;
};

/** A reusable attribute definition as the visual editor shows it. */
export type VisualReusableAttribute = VisualAttribute & {
  searchable: boolean;
  facetable: boolean;
};

/** A blueprint definition as the visual editor shows it. */
export type VisualBlueprint = {
  code: string;
  name: string;
  description?: string;
  kind: string;
  attributes: VisualAttribute[];
  /** The fields that name a record in pickers; absent without the view. */
  dropdownFields?: string[];
  /** Fields shown as table columns; absent without a table view. */
  tableColumns?: string[];
  /** Top-level keys the visual editor leaves to YAML. */
  advancedSections: string[];
  /** Whether `record_schema` could be read, so required fields can change. */
  recordSchemaReadable: boolean;
};

/** Why the visual editor cannot show a definition. */
export type DefinitionParseError =
  { error: 'syntax'; line: number; message: string } | { error: 'shape' };

export type BlueprintParseResult =
  { blueprint: VisualBlueprint } | DefinitionParseError;

export type ReusableAttributeParseResult =
  { attribute: VisualReusableAttribute } | DefinitionParseError;

const isObject = (value: unknown): value is JsonObject =>
  typeof value === 'object' && value !== null && !Array.isArray(value);

const text = (value: unknown) =>
  typeof value === 'string' ? value : undefined;
const finite = (value: unknown) =>
  typeof value === 'number' && Number.isFinite(value) ? value : undefined;
const strings = (value: unknown) =>
  Array.isArray(value)
    ? value.filter((item): item is string => typeof item === 'string')
    : [];

/** Schema keywords each kind shows; any other makes it custom validation. */
const shownKeywords: Partial<Record<FieldKind, readonly string[]>> = {
  [fieldKinds.text]: [
    schemaKeywords.type,
    schemaKeywords.minLength,
    schemaKeywords.maxLength,
    schemaKeywords.format,
  ],
  [fieldKinds.choice]: [
    schemaKeywords.type,
    schemaKeywords.enum,
    ENUM_LABELS_SCHEMA_KEY,
  ],
  [fieldKinds.number]: [
    schemaKeywords.type,
    schemaKeywords.minimum,
    schemaKeywords.maximum,
  ],
  [fieldKinds.integer]: [
    schemaKeywords.type,
    schemaKeywords.minimum,
    schemaKeywords.maximum,
  ],
  [fieldKinds.person]: [schemaKeywords.type, PRINCIPAL_SCHEMA_KEY],
  [fieldKinds.status]: [
    schemaKeywords.type,
    schemaKeywords.enum,
    STATUS_SCHEMA_KEY,
  ],
};

const simpleKinds: Record<string, FieldKind> = {
  [attributeValueTypes.number]: fieldKinds.number,
  [attributeValueTypes.integer]: fieldKinds.integer,
  [attributeValueTypes.boolean]: fieldKinds.boolean,
  [attributeValueTypes.date]: fieldKinds.date,
  [attributeValueTypes.datetime]: fieldKinds.datetime,
  [attributeValueTypes.time]: fieldKinds.time,
  [attributeValueTypes.relationship]: fieldKinds.link,
  [attributeValueTypes.file]: fieldKinds.file,
  [attributeValueTypes.ownedRecords]: fieldKinds.ownedRecords,
};

const kindOf = (
  attribute: JsonObject,
  schema: JsonObject | null | undefined,
): FieldKind => {
  if (attribute[keys.from] !== undefined) return fieldKinds.included;
  const valueType = attribute[keys.valueType];
  if (valueType === attributeValueTypes.string) {
    if (schema && STATUS_SCHEMA_KEY in schema) return fieldKinds.status;
    if (schema && PRINCIPAL_SCHEMA_KEY in schema) return fieldKinds.person;
    if (schema && Array.isArray(schema[schemaKeywords.enum]))
      return fieldKinds.choice;
    return fieldKinds.text;
  }
  return (
    (typeof valueType === 'string' && simpleKinds[valueType]) ||
    fieldKinds.other
  );
};

const choiceOptions = (schema: JsonObject): ChoiceOption[] => {
  const labels = isObject(schema[ENUM_LABELS_SCHEMA_KEY])
    ? schema[ENUM_LABELS_SCHEMA_KEY]
    : {};
  return strings(schema[schemaKeywords.enum]).map((code) => ({
    code,
    label: text(labels[code]) ?? '',
  }));
};

const statusOptions = (schema: JsonObject): ChoiceOption[] => {
  const status = schema[STATUS_SCHEMA_KEY];
  const options =
    isObject(status) && Array.isArray(status.options) ? status.options : [];
  return options.filter(isObject).map((option) => ({
    code: text(option.code) ?? '',
    label: text(option.label) ?? '',
  }));
};

const knownFormats: ReadonlySet<string> = new Set(Object.values(textFormats));

const visualAttribute = (
  attribute: JsonObject,
  index: number,
  required: ReadonlySet<string>,
  standalone = false,
): VisualAttribute => {
  const knownKeys = standalone
    ? visualReusableAttributeKeys
    : visualAttributeKeys;
  const schemaValue = attribute[keys.valueSchema];
  const schema = readEmbeddedSchema(schemaValue);
  const kind = kindOf(attribute, schema);
  const shown = shownKeywords[kind] ?? [];
  const format = text(schema?.[schemaKeywords.format]);
  const principal = schema?.[PRINCIPAL_SCHEMA_KEY];
  const code = text(attribute[keys.code]) ?? '';
  const defaultValue = attribute[keys.defaultValue];
  const singleTarget = text(
    attribute[standalone ? keys.targetBlueprintCode : keys.targetBlueprint],
  );
  return {
    advancedKeys: Object.keys(attribute).filter((key) => !knownKeys.has(key)),
    cardinality: text(attribute[keys.cardinality]),
    choices:
      kind === fieldKinds.choice && schema ? choiceOptions(schema) : undefined,
    code,
    customValidation:
      schema === undefined ||
      (schema !== null &&
        (Object.keys(schema).some((keyword) => !shown.includes(keyword)) ||
          (format !== undefined && !knownFormats.has(format)))),
    defaultValue:
      typeof defaultValue === 'string' ||
      typeof defaultValue === 'number' ||
      typeof defaultValue === 'boolean'
        ? defaultValue
        : undefined,
    description: text(attribute[keys.description]),
    format:
      format !== undefined && knownFormats.has(format)
        ? (format as TextFormat)
        : undefined,
    from: text(attribute[keys.from]),
    index,
    kind,
    maxLength: finite(schema?.[schemaKeywords.maxLength]),
    maximum: finite(schema?.[schemaKeywords.maximum]),
    minLength: finite(schema?.[schemaKeywords.minLength]),
    minimum: finite(schema?.[schemaKeywords.minimum]),
    name: text(attribute[keys.name]),
    principalKinds: isObject(principal) ? strings(principal.kinds) : undefined,
    readonly: attribute[keys.readonly] === true,
    required: required.has(code),
    statusOptions:
      kind === fieldKinds.status && schema ? statusOptions(schema) : undefined,
    targets: singleTarget
      ? [singleTarget]
      : standalone
        ? []
        : strings(attribute[keys.targetBlueprints]),
    valueType: text(attribute[keys.valueType]),
  };
};

/** The fields a table view lists as plain or rendered columns. */
const tableColumnFields = (table: unknown) => {
  const columns = isObject(table) ? table[keys.columns] : undefined;
  if (!Array.isArray(columns)) return undefined;
  return columns.flatMap((column: unknown) =>
    isObject(column) && typeof column[keys.field] === 'string'
      ? [column[keys.field] as string]
      : [],
  );
};

/** The YAML mapping `definition` holds, or why it cannot be read. */
const parseMapping = (
  definition: string,
): { root: JsonObject } | DefinitionParseError => {
  const parsed = parseStrictYaml(definition);
  if ('error' in parsed) {
    const { line, message } = parsed.error;
    return { error: 'syntax', line, message };
  }
  return isObject(parsed.data) ? { root: parsed.data } : { error: 'shape' };
};

/**
 * Reads a reusable attribute definition, a single attribute at the top
 * level, for the visual editor.
 */
export const parseVisualReusableAttribute = (
  definition: string,
): ReusableAttributeParseResult => {
  const parsed = parseMapping(definition);
  if (!('root' in parsed)) return parsed;
  const { root } = parsed;
  return {
    attribute: {
      ...visualAttribute(root, 0, new Set(), true),
      facetable: root[keys.facetable] === true,
      searchable: root[keys.searchable] === true,
    },
  };
};

/**
 * Reads a blueprint definition for the visual editor. Syntax errors and
 * definitions that are not a mapping are reported instead.
 */
export const parseVisualBlueprint = (
  definition: string,
): BlueprintParseResult => {
  const parsed = parseMapping(definition);
  if (!('root' in parsed)) return parsed;
  const { root } = parsed;
  const attributes = root[keys.attributes];
  if (attributes !== undefined && !Array.isArray(attributes))
    return { error: 'shape' };

  const recordSchema = readEmbeddedSchema(root[keys.recordSchema]);
  const required = new Set(strings(recordSchema?.[schemaKeywords.required]));
  const viewsValue = root[keys.views];
  const views: JsonObject = isObject(viewsValue) ? viewsValue : {};
  const dropdown = views[keys.dropdownOption];
  return {
    blueprint: {
      advancedSections: Object.keys(root).filter(
        (key) => !visualBlueprintKeys.has(key),
      ),
      attributes: (attributes ?? []).flatMap((attribute, index) =>
        isObject(attribute)
          ? [visualAttribute(attribute, index, required)]
          : [],
      ),
      code: text(root[keys.code]) ?? '',
      description: text(root[keys.description]),
      dropdownFields: isObject(dropdown)
        ? strings(dropdown[keys.fields])
        : undefined,
      kind: text(root[keys.kind]) ?? '',
      name: text(root[keys.name]) ?? '',
      recordSchemaReadable: recordSchema !== undefined,
      tableColumns: tableColumnFields(views[keys.table]),
    },
  };
};

/** View names other than the picker label and table the editor manages. */
export const otherViewNames = (definition: string): string[] => {
  const parsed = parseStrictYaml(definition);
  if ('error' in parsed || !isObject(parsed.data)) return [];
  const views: unknown = parsed.data[keys.views];
  return isObject(views)
    ? Object.keys(views).filter(
        (name) => name !== keys.dropdownOption && name !== keys.table,
      )
    : [];
};
