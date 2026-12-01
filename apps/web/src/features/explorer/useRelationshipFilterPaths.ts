import {
  useQueries,
  useQuery,
  type UseQueryResult,
} from '@tanstack/react-query';
import { type Attribute, type BlueprintWithAttributes } from '../records/api';
import { isHiddenByDefault } from '../records/attributeVisibility';
import { attributeLabel } from '../records/recordDisplay';
import { lexiconText } from '../lexicon/lexicon';
import { attributeValueTypes } from '../records/valueTypes';
import { isFilterableAttribute } from './attributeFilters';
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

/** A blueprint linking to the searched one, with its relationships to it. */
type LinkingBlueprint = { blueprint: string; fields: string[] };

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
 * The first hop of each reverse path: from the searched blueprint back to a
 * blueprint whose records link to it, such as from an order to its lines,
 * then one of that blueprint's relationships ("Order line → Item") or fields
 * ("Order line → Quantity"). A path through it starts with the blueprint's
 * code, which the API resolves as a reverse hop. A blueprint linking through
 * several relationships is left out, as a path couldn't say which it means,
 * and so is the relationship back to the searched blueprint. So is one whose
 * code is a name the API reads first, ignoring case: one of the searched
 * blueprint's relationships, or its own code or name (`reservedNames`).
 */
export const reverseHopPaths = (
  blueprintCode: string,
  linking: LinkingBlueprint[],
  sources: (BlueprintWithAttributes | undefined)[],
  reservedNames: readonly string[] = [],
) => {
  const relationshipPaths: RelationshipPath[] = [];
  const fieldPaths: Attribute[] = [];
  const reserved = new Set(
    [blueprintCode, ...reservedNames].map((name) => name.toLowerCase()),
  );
  linking.forEach(({ blueprint: code, fields }, index) => {
    const source = sources[index];
    if (fields.length !== 1 || !source || reserved.has(code.toLowerCase()))
      return;
    const sourceName = lexiconText(source.blueprint.name);
    const passed = [blueprintCode, code];
    const pathOf = (attribute: Attribute) => ({
      code: `${code}${relationshipPathSeparator}${attribute.code}`,
      name: `${sourceName}${relationshipPathLabelSeparator}${attributeLabel(attribute)}`,
    });
    const visible = source.attributes.filter(visibleInExplorer);
    for (const attribute of visible
      .filter(isRelationshipFilterAttribute)
      .filter(hasSingleFilterTarget)
      .filter((attribute) => !passed.includes(attribute.target_blueprint_code)))
      relationshipPaths.push({
        attribute: { ...attribute, ...pathOf(attribute) },
        passed,
      });
    for (const attribute of visible.filter(
      (attribute) =>
        attribute.value_type !== attributeValueTypes.relationship &&
        isFilterableAttribute(attribute),
    ))
      fieldPaths.push({ ...attribute, ...pathOf(attribute) });
  });
  return { relationshipPaths, fieldPaths };
};

/**
 * Discovers relationship paths up to three hops away: from the direct
 * relationships of the current blueprint, and back through the blueprints
 * whose records link to it (the reverse hop counts as one of the three).
 * Also returns the fields of those linking blueprints, which attribute
 * filters reach through the reverse hop.
 */
export const useRelationshipFilterPaths = (
  blueprintCode: string,
  directRelationships: SingleTargetRelationshipFilterAttribute[],
  enabled: boolean,
  /** Names the API resolves before a reverse hop; see `reverseHopPaths`. */
  reservedNames: readonly string[] = [],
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
  const linking = (incoming.data?.items ?? []).filter(
    ({ fields }) => fields.length === 1,
  );
  const linkingBlueprints = useQueries({
    queries: linking.map(({ blueprint }) => ({
      ...blueprintByCodeOptions(blueprint),
      enabled,
    })),
  });
  const reverse = reverseHopPaths(
    blueprintCode,
    linking,
    linkingBlueprints.map((result) => result.data),
    reservedNames,
  );
  const reverseTargets = useTargetBlueprints(
    reverse.relationshipPaths,
    enabled,
  );
  const reverseNested = nestedRelationships(
    reverseTargets,
    reverse.relationshipPaths,
  );

  const loading =
    enabled &&
    (incoming.isFetching ||
      [
        ...firstTargets,
        ...secondTargets,
        ...linkingBlueprints,
        ...reverseTargets,
      ].some((result) => result.isFetching));

  return {
    loading,
    relationshipPaths: [
      ...secondRelationships,
      ...thirdRelationships,
      ...reverse.relationshipPaths,
      ...reverseNested,
    ].map(({ attribute }) => attribute),
    fieldPaths: reverse.fieldPaths,
  };
};
