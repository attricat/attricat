import type { Attribute } from '../records/api';
import { choiceOptions } from '../records/choices';
import { attributeLabel } from '../records/recordDisplay';
import { statusConfiguration, statusOptionLabel } from '../records/status';

/** A value of the grouping field, which heads one column of the board. */
export type BoardGroupOption = { code: string; label: string };

/** A field whose fixed values can group records into board columns. */
export type BoardGroupField = {
  code: string;
  label: string;
  options: BoardGroupOption[];
};

/**
 * The attributes a board can group by: statuses first, since a board of
 * records by status is what people look for, then other fixed choices.
 * Fields with free values have no columns to offer.
 */
export const boardGroupFields = (
  attributes: readonly Attribute[],
): BoardGroupField[] => {
  const statuses: BoardGroupField[] = [];
  const choices: BoardGroupField[] = [];
  for (const attribute of attributes) {
    const status = statusConfiguration(attribute);
    if (status) {
      statuses.push({
        code: attribute.code,
        label: attributeLabel(attribute),
        options: status.options.map((option) => ({
          code: option.code,
          label: statusOptionLabel(option),
        })),
      });
      continue;
    }
    const options = choiceOptions(attribute);
    if (options)
      choices.push({
        code: attribute.code,
        label: attributeLabel(attribute),
        options,
      });
  }
  return [...statuses, ...choices];
};
