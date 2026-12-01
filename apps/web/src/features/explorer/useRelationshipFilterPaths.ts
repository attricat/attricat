import {
  useQueries,
  useQuery,
  type UseQueryResult,
} from '@tanstack/react-query';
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
import {
  blueprintByCodeOptions,
  incomingRelationshipBlueprintsOptions,
} from '../records/queryOptions';

/** A relationship path and the blueprints it has passed, its start included. */
type RelationshipPath = {
  attribute: SingleTargetRelationshipFilterAttribute;
  passed: string[];
};

/**
 * A blueprint linking to the searched one, with its relationships to it and
 * the one through which its records are part of the searched ones.
 */
type LinkingBlueprint = {
  blueprint: string;
  fields: string[];
  owned_by: string | null;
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
 * The blueprints whose records the records that are part of the searched
 * ones link to, such as the items on an order's lines: through every
 * relationship of each owned blueprint (`owned_by`) but those back to the
 * searched blueprint, the owning one among them. A Contains filter picks
 * their records, and the API follows the same relationships for it
 * (`containedRecordsField`). Relationships hidden from the Explorer count
 * too, as the API follows them; one to any blueprint names none to offer.
 */
export const containedRecordTargets = (
  blueprintCode: string,
  linking: LinkingBlueprint[],
  sources: (BlueprintWithAttributes | undefined)[],
) => [
  ...new Set(
    linking.flatMap(({ owned_by }, index) => {
      const source = sources[index];
      if (!owned_by || !source) return [];
      return source.attributes
        .filter(isRelationshipFilterAttribute)
        .map(allowedTargetBlueprints)
        .filter((targets) => !targets.includes(blueprintCode))
        .flat();
    }),
  ),
];

/**
 * Discovers relationship paths up to three hops away from the direct
 * relationships of the current blueprint, and the blueprints whose records
 * the records that are part of the current blueprint's link to
 * (`containedRecordTargets`).
 */
export const useRelationshipFilterPaths = (
  blueprintCode: string,
  directRelationships: SingleTargetRelationshipFilterAttribute[],
  enabled: boolean,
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

  const incoming = useQuery({
    ...incomingRelationshipBlueprintsOptions(blueprintCode),
    enabled,
  });
  const owned = (incoming.data?.items ?? []).filter(
    ({ owned_by }) => owned_by !== null,
  );
  const ownedBlueprints = useQueries({
    queries: owned.map(({ blueprint }) => ({
      ...blueprintByCodeOptions(blueprint),
      enabled,
    })),
  });
  const containedTargets = containedRecordTargets(
    blueprintCode,
    owned,
    ownedBlueprints.map((result) => result.data),
  );

  const loading =
    enabled &&
    (incoming.isFetching ||
      [...firstTargets, ...secondTargets, ...ownedBlueprints].some(
        (result) => result.isFetching,
      ));

  return {
    loading,
    relationshipPaths: [...secondRelationships, ...thirdRelationships].map(
      ({ attribute }) => attribute,
    ),
    containedTargets,
  };
};
