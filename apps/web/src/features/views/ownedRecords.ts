import type { Attribute } from '../records/api';
import { attributeLabel } from '../records/recordDisplay';
import { attributeValueTypes } from '../records/valueTypes';
import {
  incomingDisplays,
  viewBlockTypes,
  type IncomingRelationshipListNode,
} from './schemas';

/** Rows an owned records table shows on a record's page. */
export const OWNED_RECORDS_PAGE_SIZE = 50;

/** Whether an attribute lists the records that are part of the record. */
export const isOwnedRecords = (attribute: Attribute) =>
  attribute.value_type === attributeValueTypes.ownedRecords;

/**
 * The editable table an `owned_records` attribute shows on its record's
 * page, such as an order's lines: the owned blueprint's records linking back
 * through its `back_link`, with the columns of the owned blueprint's table
 * view (see `incomingTableColumns`). `undefined` for any other attribute.
 */
export const ownedRecordsNode = (
  attribute: Attribute,
): IncomingRelationshipListNode | undefined => {
  if (
    !isOwnedRecords(attribute) ||
    !attribute.owned_blueprint_code ||
    !attribute.back_link
  )
    return undefined;
  return {
    type: viewBlockTypes.incomingRelationshipList,
    label: attributeLabel(attribute),
    relationships: [
      {
        source_blueprint: attribute.owned_blueprint_code,
        field: attribute.back_link,
      },
    ],
    page_size: OWNED_RECORDS_PAGE_SIZE,
    display: incomingDisplays.table,
    editable: true,
    ownedRecords: true,
  };
};
