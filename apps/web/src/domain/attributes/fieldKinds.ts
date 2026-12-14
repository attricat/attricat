import { isJsonObject } from '../../api/jsonObject';
import { attributeValueTypes } from './valueTypes';

export const STATUS_SCHEMA_KEY = 'x-attricat-status';
export const PRINCIPAL_SCHEMA_KEY = 'x-attricat-principal';
export const ENUM_SCHEMA_KEY = 'enum';

/** A value type refined by its schema or file settings. */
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
  photo: 'photo',
  gallery: 'gallery',
  person: 'person',
  status: 'status',
  ownedRecords: 'owned_records',
  included: 'included',
  other: 'other',
} as const;
export type FieldKind = (typeof fieldKinds)[keyof typeof fieldKinds];

/** Embedded schemas may be mappings or JSON strings. Distinguish absent from invalid. */
export const readEmbeddedSchema = (
  value: unknown,
): Record<string, unknown> | null | undefined => {
  if (value === undefined || value === null) return null;
  if (isJsonObject(value)) return value;
  if (typeof value !== 'string') return undefined;
  try {
    const parsed: unknown = JSON.parse(value);
    return isJsonObject(parsed) ? parsed : undefined;
  } catch {
    return undefined;
  }
};

const simpleKinds = new Map<string, FieldKind>([
  [attributeValueTypes.number, fieldKinds.number],
  [attributeValueTypes.integer, fieldKinds.integer],
  [attributeValueTypes.boolean, fieldKinds.boolean],
  [attributeValueTypes.date, fieldKinds.date],
  [attributeValueTypes.datetime, fieldKinds.datetime],
  [attributeValueTypes.time, fieldKinds.time],
  [attributeValueTypes.relationship, fieldKinds.link],
  [attributeValueTypes.ownedRecords, fieldKinds.ownedRecords],
]);

/** Classify both a parsed definition and a record form without loading an editor. */
export const fieldKind = (
  valueType: unknown,
  schema: ReturnType<typeof readEmbeddedSchema>,
  { imageOnly, many }: { imageOnly: boolean; many: boolean },
): FieldKind => {
  if (valueType === attributeValueTypes.file)
    return !imageOnly
      ? fieldKinds.file
      : many
        ? fieldKinds.gallery
        : fieldKinds.photo;
  if (valueType === attributeValueTypes.string) {
    if (schema && STATUS_SCHEMA_KEY in schema) return fieldKinds.status;
    if (schema && PRINCIPAL_SCHEMA_KEY in schema) return fieldKinds.person;
    if (Array.isArray(schema?.[ENUM_SCHEMA_KEY])) return fieldKinds.choice;
    return fieldKinds.text;
  }
  return typeof valueType === 'string'
    ? (simpleKinds.get(valueType) ?? fieldKinds.other)
    : fieldKinds.other;
};
