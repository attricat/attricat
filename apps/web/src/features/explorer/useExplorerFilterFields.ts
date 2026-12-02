import { useQuery } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import type { Attribute } from '../records/api';
import { isHiddenByDefault } from '../records/attributeVisibility';
import { attributeLabel } from '../records/recordDisplay';
import { isOwnedRecords } from '../views/ownedRecords';
import {
  attachedReusableCode,
  attributeForReusable,
} from '../reusable-attributes/attributeForReusable';
import { reusableFilterFieldOptions } from '../reusable-attributes/queryOptions';
import { isFilterableAttribute } from './attributeFilters';
import { explorerVisibilityScope } from './constants';
import { attributeCardinalities } from '../records/constants';
import {
  hasSingleFilterTarget,
  type ExplorerRelationshipFacet,
  type RelationshipFilterAttribute,
} from './relationshipFilterTypes';
import type { AttributeFilter } from './search';
import { useRelationshipFilterPaths } from './useRelationshipFilterPaths';
import { attributeValueTypes } from '../records/valueTypes';
import {
  isRelationshipPath,
  relationshipPathLabel,
} from './explorerTableColumns';

/** A table path that can be filtered. */
export type ExplorerPathAttribute = {
  code: string;
  value_type: Attribute['value_type'];
  declared_on?: string[];
  name?: string;
  blueprint_name?: string;
};

/**
 * The fields Explorer filters can use: the blueprint's own and attached
 * reusable attributes, table paths, relationships and their targets'
 * relationships.
 */
export const useExplorerFilterFields = ({
  attributes,
  blueprint,
  choosingField,
  facets,
  filters,
  pathAttributes,
  relationshipAttributes,
}: {
  attributes: readonly Attribute[];
  blueprint: string;
  /** A new filter's field is being picked, which needs every path. */
  choosingField: boolean;
  facets: readonly ExplorerRelationshipFacet[];
  filters: readonly AttributeFilter[];
  pathAttributes: readonly ExplorerPathAttribute[];
  relationshipAttributes: readonly RelationshipFilterAttribute[];
}) => {
  const { t } = useTranslation();
  // Relationship facets list one blueprint's records, so only single-target
  // relationships lead to the relationships of their targets. Scalar fields
  // through any relationship come from the table's path columns. What the
  // records that are part of these link to is picked under one Contains.
  // A path or Contains filter from a link or saved view is named as when it
  // was chosen.
  const ownedAttributes = attributes.filter(isOwnedRecords);
  const hasPathFilter =
    facets.some(
      ({ sourceRelationship: { code } }) =>
        isRelationshipPath(code) ||
        ownedAttributes.some((attribute) => attribute.code === code),
    ) || filters.some((filter) => isRelationshipPath(filter.field));
  const relationshipPaths = useRelationshipFilterPaths(
    blueprint,
    relationshipAttributes.filter(hasSingleFilterTarget),
    choosingField || hasPathFilter,
    ownedAttributes,
  );
  // Each `owned_records` attribute picks what its records link to, such as
  // "Lines contain" an item.
  const containsFilters: RelationshipFilterAttribute[] =
    relationshipPaths.ownedFilters.map(({ attribute, targets }) => ({
      cardinality: attributeCardinalities.many,
      code: attribute.code,
      name: t('explorer.containsRecord', { field: attributeLabel(attribute) }),
      target_blueprint_codes: targets,
      ...(targets.length === 1 && { target_blueprint_code: targets[0] }),
      value_type: attributeValueTypes.relationship,
    }));
  const reusableFields = useQuery(reusableFilterFieldOptions(blueprint));
  // Attached reusable attributes are filtered by their qualified code.
  const reusableAttributes = (reusableFields.data ?? []).map((reusable) => ({
    ...attributeForReusable(reusable),
    code: attachedReusableCode(reusable),
  }));
  const localAttributes = [...attributes, ...reusableAttributes].filter(
    (attribute) =>
      isFilterableAttribute(attribute) &&
      !isHiddenByDefault(attribute, explorerVisibilityScope),
  );
  const filterableAttributes: Attribute[] = [
    ...new Map(
      [
        ...localAttributes,
        // Table path entries carry only a code, type and names; never let one
        // replace a local attribute's name and schema (status and assignee
        // pickers). A relationship path is named like its column.
        ...pathAttributes
          .filter(
            (path) =>
              !localAttributes.some(
                (attribute) => attribute.code === path.code,
              ),
          )
          .map((path) => ({
            code: path.code,
            value_type: path.value_type,
            ...(isRelationshipPath(path.code) && {
              name: relationshipPathLabel(path.code, path),
            }),
          })),
        ...relationshipAttributes,
        ...relationshipPaths.relationshipPaths,
        ...containsFilters,
      ].map((attribute) => [attribute.code, attribute]),
    ).values(),
  ];
  return { containsFilters, filterableAttributes, relationshipPaths };
};
