import i18n from 'i18next';
import { choiceValueLabel } from '../../../records/choices';
import { statusLabel } from '../../../records/status';
import {
  attributeValueTypes,
  isNumericValueType,
} from '../../../records/valueTypes';
import { formatNumber } from '../../../../numbers/numberFormat';
import type { Attribute } from '../../../records/api';
import { formatCalendarDate } from '../../../../time/instantFormat';

/**
 * Plain-text form of a value that is set. Datetime values are instants
 * rendered in the user's zone, and missing values render as `EmptyValue`, so
 * render either with `AttributeValueText`.
 */

export const formatAttributeValue = (
  attribute: Attribute,
  value: NonNullable<unknown>,
) => {
  const label =
    statusLabel(attribute, value) ?? choiceValueLabel(attribute, value);
  if (label) return label;
  if (attribute.value_type === attributeValueTypes.boolean)
    return value ? i18n.t('views.yes') : i18n.t('views.no');
  if (attribute.value_type === attributeValueTypes.json)
    return JSON.stringify(value);
  if (
    attribute.value_type === attributeValueTypes.date &&
    typeof value === 'string'
  ) {
    return formatCalendarDate(value, i18n.resolvedLanguage ?? i18n.language);
  }
  if (
    attribute.value_type === attributeValueTypes.time &&
    typeof value === 'object' &&
    value !== null
  ) {
    const time = (value as { time?: unknown; time_zone?: unknown }).time;
    const zone = (value as { time_zone?: unknown }).time_zone;
    return typeof time === 'string' && typeof zone === 'string'
      ? `${time} ${zone}`
      : i18n.t('views.invalidTime');
  }
  if (isNumericValueType(attribute.value_type) && typeof value === 'number')
    return formatNumber(value);
  return String(value);
};
