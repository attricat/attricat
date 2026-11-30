import { useQueries, type UseQueryResult } from '@tanstack/react-query';
import { type BlueprintWithAttributes } from '../records/api';
import { isHiddenByDefault } from '../records/attributeVisibility';
import { attributeLabel } from '../records/recordDisplay';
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
      .filter(
        (attribute) => !isHiddenByDefault(attribute, explorerVisibilityScope),
      )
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
 * Discovers relationship paths up to three hops away from the direct
 * relationships of the current blueprint.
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
  const loading =
    enabled &&
    [...firstTargets, ...secondTargets].some((result) => result.isFetching);

  return {
    loading,
    relationshipPaths: [...secondRelationships, ...thirdRelationships].map(
      ({ attribute }) => attribute,
    ),
  };
};
