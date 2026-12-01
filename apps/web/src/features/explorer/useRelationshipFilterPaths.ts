import { useQueries, type UseQueryResult } from '@tanstack/react-query';
import { type Attribute, type BlueprintWithAttributes } from '../records/api';
import { isHiddenByDefault } from '../records/attributeVisibility';
import { attributeLabel } from '../records/recordDisplay';
import { allowedTargetBlueprints } from '../records/relationshipTargets';
import {
  explorerVisibilityScope,
  relationshipPathLabelSeparator,
  relationshipPathSeparator,
} from './constants';
import {
  isRelationshipFilterAttribute,
  type SingleTargetRelationshipFilterAttribute,
  hasSingleFilterTarget,
} from './relationshipFilterTypes';
import { blueprintByCodeOptions } from '../records/queryOptions';
import { isOwnedRecords } from '../views/ownedRecords';

/** A relationship path and the blueprints it has passed, its start included. */
type RelationshipPath = {
  attribute: SingleTargetRelationshipFilterAttribute;
  passed: string[];
};

/**
 * Each path's target blueprint, in the paths' order. Several paths can share
 * a target, which is read once.
 */
const useTargetBlueprints = (paths: RelationshipPath[], enabled: boolean) => {
  const codes = [
    ...new Set(paths.map(({ attribute }) => attribute.target_blueprint_code)),
  ];
  const results = useQueries({
    queries: codes.map((code) => ({
      ...blueprintByCodeOptions(code),
      enabled,
    })),
  });
  return paths.map(
    ({ attribute }) => results[codes.indexOf(attribute.target_blueprint_code)],
  );
};

const visibleInExplorer = (attribute: Attribute) =>
  !isHiddenByDefault(attribute, explorerVisibilityScope);

/**
 * Each path extended by one hop through its target's relationships. A path
 * never returns to a blueprint it has passed, so a link back to the same kind
 * of record, such as a document that reverses another, does not repeat. A hop
 * is named by every hop before it, as in the browse rail.
 */
const nestedRelationships = (
  targets: UseQueryResult<BlueprintWithAttributes>[],
  parents: RelationshipPath[],
): RelationshipPath[] =>
  targets.flatMap((result, index) => {
    const parent = parents[index];
    const passed = [...parent.passed, parent.attribute.target_blueprint_code];
    return (result.data?.attributes ?? [])
      .filter(isRelationshipFilterAttribute)
      .filter(hasSingleFilterTarget)
      .filter(visibleInExplorer)
      .filter((attribute) => !passed.includes(attribute.target_blueprint_code))
      .map((attribute) => ({
        attribute: {
          ...attribute,
          code: `${parent.attribute.code}${relationshipPathSeparator}${attribute.code}`,
          name: `${attributeLabel(parent.attribute)}${relationshipPathLabelSeparator}${attributeLabel(attribute)}`,
        },
        passed,
      }));
  });

/**
 * The blueprints whose records an `owned_records` attribute's records link
 * to, such as the items on an order's lines: through every relationship of
 * the owned blueprint but those back to the searched blueprint, the back
 * link among them. A filter on the attribute picks their records, and the
 * API follows the same relationships for it. Relationships hidden from the
 * Explorer count too, as the API follows them; one to any blueprint names
 * none to offer.
 */
export const containedRecordTargets = (
  blueprintCode: string,
  source: BlueprintWithAttributes | undefined,
) => [
  ...new Set(
    (source?.attributes ?? [])
      .filter(isRelationshipFilterAttribute)
      .map(allowedTargetBlueprints)
      .filter((targets) => !targets.includes(blueprintCode))
      .flat(),
  ),
];

/** An `owned_records` attribute and the blueprints its filter can pick. */
export type OwnedRecordsFilter = { attribute: Attribute; targets: string[] };

/**
 * Discovers relationship paths up to three hops away from the direct
 * relationships of the current blueprint, and for each of its
 * `owned_records` attributes the blueprints its records link to
 * (`containedRecordTargets`).
 */
export const useRelationshipFilterPaths = (
  blueprintCode: string,
  directRelationships: SingleTargetRelationshipFilterAttribute[],
  enabled: boolean,
  ownedAttributes: readonly Attribute[] = [],
) => {
  const directPaths = directRelationships.map((attribute) => ({
    attribute,
    passed: [blueprintCode],
  }));
  const firstTargets = useTargetBlueprints(directPaths, enabled);
  const secondRelationships = nestedRelationships(firstTargets, directPaths);
  const secondTargets = useTargetBlueprints(secondRelationships, enabled);
  const thirdRelationships = nestedRelationships(
    secondTargets,
    secondRelationships,
  );

  const owned = ownedAttributes.filter(
    (attribute) => isOwnedRecords(attribute) && attribute.owned_blueprint_code,
  );
  const ownedBlueprints = useQueries({
    queries: owned.map((attribute) => ({
      ...blueprintByCodeOptions(attribute.owned_blueprint_code ?? ''),
      enabled,
    })),
  });
  const ownedFilters: OwnedRecordsFilter[] = owned
    .map((attribute, index) => ({
      attribute,
      targets: containedRecordTargets(
        blueprintCode,
        ownedBlueprints[index]?.data,
      ),
    }))
    .filter(({ targets }) => targets.length > 0);

  const loading =
    enabled &&
    [...firstTargets, ...secondTargets, ...ownedBlueprints].some(
      (result) => result.isFetching,
    );

  return {
    loading,
    relationshipPaths: [...secondRelationships, ...thirdRelationships].map(
      ({ attribute }) => attribute,
    ),
    ownedFilters,
  };
};
