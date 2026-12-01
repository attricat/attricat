import type { Attribute, BlueprintWithAttributes } from '../../records/api';
import { viewBlockTypes, type IncomingRelationshipListNode } from '../schemas';

/**
 * The columns of the table: the node's `columns`, or every attribute of the
 * source blueprint but the relationship back to this record. An
 * `owned_records` table shows the attributes of the owned blueprint's own
 * table view instead, in its order, leaving out relationship paths, which a
 * row cannot edit, and the back link; every attribute but the back link when
 * that view lists none.
 */
export const incomingTableColumns = (
  blueprint: BlueprintWithAttributes,
  node: Pick<IncomingRelationshipListNode, 'columns' | 'ownedRecords'>,
  field: string,
): Attribute[] => {
  const attributes = blueprint.attributes.filter(
    (attribute) => attribute.code !== field,
  );
  const pick = (codes: readonly string[]) =>
    codes.flatMap((code) => {
      const attribute = attributes.find((candidate) => candidate.code === code);
      return attribute ? [attribute] : [];
    });
  if (node.columns?.length) return pick(node.columns);
  if (node.ownedRecords) {
    const table = blueprint.blueprint.views.table;
    const local =
      table?.type === viewBlockTypes.table
        ? pick([
            ...new Set((table.columns ?? []).map((column) => column.field)),
          ])
        : [];
    if (local.length) return local;
  }
  return attributes;
};
