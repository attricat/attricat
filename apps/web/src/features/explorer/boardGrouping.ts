import type { Attribute } from '../records/api';
import { choiceOptions } from '../records/choices';
import { attributeLabel } from '../records/recordDisplay';
import {
  statusConfiguration,
  statusOptionLabel,
  statusTransitionAllowed,
  type StatusColor,
} from '../records/status';

/** A value of the grouping field, which heads one column of the board. */
export type BoardGroupOption = {
  code: string;
  label: string;
  color?: StatusColor;
};

/** A field whose fixed values can group records into board columns. */
export type BoardGroupField = {
  /** The attribute a card dropped in another column is saved to. */
  attribute: Attribute;
  code: string;
  label: string;
  options: BoardGroupOption[];
  /**
   * Whether a record may move from the column of `from`, `null` being the
   * column of records without a value, to the column of `to`. A status
   * follows its declared transitions; who may take one is the server's call.
   */
  canMove: (from: string | null, to: string) => boolean;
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
        attribute,
        canMove: (from, to) => statusTransitionAllowed(status, from, to),
        code: attribute.code,
        label: attributeLabel(attribute),
        options: status.options.map((option) => ({
          code: option.code,
          label: statusOptionLabel(option),
          color: option.color,
        })),
      });
      continue;
    }
    const options = choiceOptions(attribute);
    if (options)
      choices.push({
        attribute,
        canMove: () => true,
        code: attribute.code,
        label: attributeLabel(attribute),
        options,
      });
  }
  return [...statuses, ...choices];
};
