import { z } from 'zod';
import type { Attribute, RelationshipTargets } from './api';
import { attributeValueKinds, attributeValueTypes } from './valueTypes';
import { RELATIONSHIP_ID_SEPARATOR } from './constants';

export const relationshipIdsForField = (value: string): string[] =>
  value
    .split(RELATIONSHIP_ID_SEPARATOR)
    .map((targetRecordId) => targetRecordId.trim())
    .filter(Boolean);

export const relationshipIdsAreValid = (ids: string[]): boolean =>
  z.array(z.uuid()).safeParse(ids).success;

/** The value writes that link to a form's relationship targets in `contextId`. */
export const relationshipValueInputs = (
  relationships: readonly Pick<
    RelationshipTargets,
    'attribute_code' | 'target_record_ids'
  >[],
  contextId: string | null,
) =>
  relationships.flatMap((relationship) =>
    relationship.target_record_ids.map((target_record_id) => ({
      kind: attributeValueKinds.relationship,
      attribute_code: relationship.attribute_code,
      context_id: contextId,
      target_record_id,
    })),
  );

export const relationshipTargetsForForm = (
  attributes: readonly Attribute[],
  fields: Record<string, string>,
  contextId: string | null = null,
): RelationshipTargets[] => {
  return attributes
    .filter(
      (attribute) => attribute.value_type === attributeValueTypes.relationship,
    )
    .flatMap((attribute) => {
      const targetRecordIds = relationshipIdsForField(
        fields[attribute.code] ?? '',
      );
      const result = z.array(z.uuid()).safeParse(targetRecordIds);
      return result.success
        ? [
            {
              attribute_code: attribute.code,
              context_id: contextId,
              target_record_ids: result.data,
            },
          ]
        : [];
    });
};
