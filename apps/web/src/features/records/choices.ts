import { principalConfiguration } from '../principals/principal';
import { resolveValueEditor } from '../views/components/registry';
import type { Attribute, ComponentReference } from './api';
import { STATUS_SCHEMA_KEY } from './status';
import { attributeValueTypes } from './valueTypes';
import { enumPresentation } from './enumLabels';
import type { TagColor } from '../../app/tagColors';
import { lexiconText } from '../lexicon/lexicon';

export type ChoiceOption = { code: string; label: string; color?: TagColor };

/**
 * The fixed values of a string attribute whose `value_schema` has an `enum`,
 * with optional display labels and colors. Statuses and user-or-team
 * attributes have their own controls.
 */
export const choiceOptions = (
  attribute: Attribute,
): ChoiceOption[] | undefined => {
  const schema = attribute.value_schema;
  if (
    attribute.value_type !== attributeValueTypes.string ||
    !schema ||
    typeof schema !== 'object' ||
    STATUS_SCHEMA_KEY in schema ||
    principalConfiguration(attribute)
  )
    return undefined;
  const values = schema.enum;
  if (
    !Array.isArray(values) ||
    values.length === 0 ||
    !values.every((value): value is string => typeof value === 'string')
  )
    return undefined;
  const presentation = enumPresentation(schema);
  return values.map((code) => {
    const option = presentation.get(code);
    return {
      code,
      label: option?.label?.trim() ? lexiconText(option.label) : code,
      color: option?.color,
    };
  });
};

/** The configured label of an `enum` attribute's value, if it has one. */
export const choiceValueLabel = (
  attribute: Attribute,
  value: unknown,
): string | undefined => {
  const options = choiceOptions(attribute);
  return options?.find((option) => option.code === value)?.label;
};

/**
 * The choices to offer in a select, unless the view configures its own edit
 * component for the attribute, which then takes precedence over the `enum`.
 */
export const choiceEditorOptions = (
  attribute: Attribute,
  component: ComponentReference | null | undefined,
): ChoiceOption[] | undefined =>
  resolveValueEditor(component, attribute)
    ? undefined
    : choiceOptions(attribute);
