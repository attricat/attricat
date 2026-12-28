import { parseStrictYaml } from '../../components/yamlSyntax';
import type { TagColor } from '../../app/tagColors';
import { tagColorSchema } from '../tag-colors/schemas';
import {
  ENUM_LABELS_SCHEMA_KEY,
  ENUM_OPTIONS_SCHEMA_KEY,
  enumPresentation,
} from '../records/enumLabels';
import {
  fieldKind,
  PRINCIPAL_SCHEMA_KEY,
  readEmbeddedSchema,
  STATUS_SCHEMA_KEY,
} from '../../domain/attributes/fieldKinds';
import {
  attributeCardinalities,
  attributeHierarchies,
} from '../records/constants';
import {
  definitionKeys as keys,
  fieldKinds,
  isFileFieldKind,
  schemaKeywords,
  textFormats,
  standaloneAttribute,
  visualBlueprintKeys,
  visualFileSettingKeys,
  type AttributeLocation,
  type FieldKind,
  type FileSettings,
  type TextFormat,
} from './constants';
import { isJsonObject } from '../../api/jsonObject';
import { attributeDialect } from './attributeDialects';
import { statusColor, statusColorSchema } from '../records/status';
import type { ChoiceOption } from '../records/choices';
import type { JsonObject } from './embeddedSchema';
import { strings, text } from './jsonValues';
import { parseVisualViews, type VisualViews } from './viewModel';

/** One attribute as the visual editor shows it. */
export type VisualAttribute = {
  /** Where it is in the definition. */
  location: AttributeLocation;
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
  /** How many records a link may point to, declared or by default. */
  cardinality?: string;
  /** A file's upload settings, for the file kinds. */
  files?: FileSettings;
  principalKinds?: string[];
  statusOptions?: ChoiceOption[];
  /** Keys the visual editor leaves to YAML, such as `tags`. */
  advancedKeys: string[];
  /** Whether `value_schema` says more than the visual editor shows. */
  customValidation: boolean;
  /** Reusable attributes only: whether search matches its values. */
  searchable: boolean;
  /** Reusable attributes only: whether the Explorer offers it as a filter. */
  facetable: boolean;
};

/** An attribute of a blueprint, at a position in its `attributes`. */
export type BlueprintAttribute = VisualAttribute & { location: number };

/** A blueprint definition as the visual editor shows it. */
export type VisualBlueprint = {
  color?: TagColor;
  code: string;
  name: string;
  description?: string;
  kind: string;
  attributes: BlueprintAttribute[];
  /** Top-level keys the visual editor leaves to YAML. */
  advancedSections: string[];
  views: VisualViews;
  /** Whether `record_schema` could be read, so required fields can change. */
  recordSchemaReadable: boolean;
};

/** Why the visual editor cannot show a definition. */
export type DefinitionParseError =
  { error: 'syntax'; line: number; message: string } | { error: 'shape' };

type BlueprintParseResult =
  { blueprint: VisualBlueprint } | DefinitionParseError;

type ReusableAttributeParseResult =
  { attribute: VisualAttribute } | DefinitionParseError;

const finite = (value: unknown) =>
  typeof value === 'number' && Number.isFinite(value) ? value : undefined;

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
    ENUM_OPTIONS_SCHEMA_KEY,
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

/**
 * A file's upload settings as the visual editor shows them, read from
 * `settings`: the attribute, or its `file_policy`.
 */
const fileSettings = (settings: JsonObject): FileSettings => ({
  imageOnly: settings[keys.imageOnly] === true,
  many: settings[keys.cardinality] === attributeCardinalities.many,
});

const choiceOptions = (schema: JsonObject): ChoiceOption[] => {
  const options = enumPresentation(schema);
  return strings(schema[schemaKeywords.enum]).map((code) => ({
    code,
    label: options.get(code)?.label ?? '',
    color: options.get(code)?.color,
  }));
};

const statusOptions = (schema: JsonObject): ChoiceOption[] => {
  const status = schema[STATUS_SCHEMA_KEY];
  const options =
    isJsonObject(status) && Array.isArray(status.options) ? status.options : [];
  return options.filter(isJsonObject).map((option) => ({
    code: text(option.code) ?? '',
    label: text(option.label) ?? '',
    color: statusColor(
      statusColorSchema.safeParse(option.color ?? option.tone).data,
    ),
  }));
};

/** A link that declares none may point to many records; a tree's to one. */
const defaultLinkCardinality = (attribute: JsonObject) =>
  attribute[keys.hierarchy] === attributeHierarchies.tree
    ? attributeCardinalities.one
    : attributeCardinalities.many;

const knownFormats: ReadonlySet<string> = new Set(Object.values(textFormats));

const visualAttribute = (
  attribute: JsonObject,
  location: AttributeLocation,
  required: ReadonlySet<string>,
): VisualAttribute => {
  const dialect = attributeDialect(location);
  const schemaValue = attribute[keys.valueSchema];
  const schema = readEmbeddedSchema(schemaValue);
  const filePolicy = dialect.filePolicyKey
    ? attribute[dialect.filePolicyKey]
    : attribute;
  const fileSettingsSource = isJsonObject(filePolicy) ? filePolicy : {};
  const files = fileSettings(fileSettingsSource);
  const kind =
    attribute[keys.from] !== undefined
      ? fieldKinds.included
      : fieldKind(attribute[keys.valueType], schema, files);
  const shown = shownKeywords[kind] ?? [];
  const format = text(schema?.[schemaKeywords.format]);
  const principal = schema?.[PRINCIPAL_SCHEMA_KEY];
  const code = text(attribute[keys.code]) ?? '';
  const defaultValue = attribute[keys.defaultValue];
  const singleTarget = text(attribute[dialect.targetKey]);
  return {
    advancedKeys: Object.keys(attribute).filter(
      (key) =>
        !dialect.knownKeys.has(key) ||
        // A `file_policy` with settings the editor does not show is YAML's.
        (key === dialect.filePolicyKey &&
          Object.keys(fileSettingsSource).some(
            (setting) => !visualFileSettingKeys.has(setting),
          )),
    ),
    cardinality:
      text(attribute[keys.cardinality]) ??
      (kind === fieldKinds.link
        ? defaultLinkCardinality(attribute)
        : undefined),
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
    files: isFileFieldKind(kind) ? files : undefined,
    format:
      format !== undefined && knownFormats.has(format)
        ? (format as TextFormat)
        : undefined,
    from: text(attribute[keys.from]),
    location,
    kind,
    maxLength: finite(schema?.[schemaKeywords.maxLength]),
    maximum: finite(schema?.[schemaKeywords.maximum]),
    minLength: finite(schema?.[schemaKeywords.minLength]),
    minimum: finite(schema?.[schemaKeywords.minimum]),
    name: text(attribute[keys.name]),
    principalKinds: isJsonObject(principal)
      ? strings(principal.kinds)
      : undefined,
    readonly: attribute[keys.readonly] === true,
    required: required.has(code),
    statusOptions:
      kind === fieldKinds.status && schema ? statusOptions(schema) : undefined,
    facetable: attribute[keys.facetable] === true,
    searchable: attribute[keys.searchable] === true,
    targets: singleTarget
      ? [singleTarget]
      : dialect.targetsKey
        ? strings(attribute[dialect.targetsKey])
        : [],
    valueType: text(attribute[keys.valueType]),
  };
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
  return isJsonObject(parsed.data) ? { root: parsed.data } : { error: 'shape' };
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
  return { attribute: visualAttribute(root, standaloneAttribute, new Set()) };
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
  return {
    blueprint: {
      advancedSections: Object.keys(root).filter(
        (key) => !visualBlueprintKeys.has(key),
      ),
      attributes: (attributes ?? []).flatMap((attribute, index) =>
        isJsonObject(attribute)
          ? [
              {
                ...visualAttribute(attribute, index, required),
                location: index,
              },
            ]
          : [],
      ),
      code: text(root[keys.code]) ?? '',
      description: text(root[keys.description]),
      color: tagColorSchema.optional().safeParse(root[keys.color]).data,
      kind: text(root[keys.kind]) ?? '',
      name: text(root[keys.name]) ?? '',
      recordSchemaReadable: recordSchema !== undefined,
      views: parseVisualViews(root[keys.views]),
    },
  };
};
