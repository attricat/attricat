import { isJsonObject } from '../../api/jsonObject';
import type { TagColor } from '../../app/tagColors';
import { lexiconText } from '../lexicon/lexicon';
import { tagColorSchema } from '../tag-colors/schemas';

export const ENUM_LABELS_SCHEMA_KEY = 'x-attricat-enum-labels';
export const ENUM_OPTIONS_SCHEMA_KEY = 'x-attricat-enum-options';

/** Keep labels untranslated until display: the editor writes the original text. */
export const enumPresentation = (schema: unknown) => {
  const options = new Map<string, { label?: string; color?: TagColor }>();
  if (!isJsonObject(schema)) return options;
  const labels = schema[ENUM_LABELS_SCHEMA_KEY];
  if (isJsonObject(labels)) {
    for (const [code, label] of Object.entries(labels)) {
      if (typeof label === 'string') options.set(code, { label });
    }
  }
  const entries = schema[ENUM_OPTIONS_SCHEMA_KEY];
  if (Array.isArray(entries)) {
    for (const item of entries) {
      if (!isJsonObject(item) || typeof item.code !== 'string') continue;
      options.set(item.code, {
        label: typeof item.label === 'string' ? item.label : undefined,
        color: tagColorSchema.optional().safeParse(item.color).data,
      });
    }
  }
  return options;
};

export const enumValueLabel = (
  schema: unknown,
  code: string,
): string | undefined => {
  const label = enumPresentation(schema).get(code)?.label;
  return label?.trim() ? lexiconText(label) : undefined;
};
