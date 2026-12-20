import { recordQueryKeys } from '../records/queryKeys';

import { explorerSortFields, sortDirections } from './constants';
import { isRelationshipPath } from './explorerTableColumns';
import { isOwnedRecords } from '../views/ownedRecords';
import type {
  ExplorerRelationshipFacet,
  RelationshipFacetUpdate,
  RelationshipFilterAttribute,
} from './relationshipFilterTypes';
import { isRelationshipFilterAttribute } from './relationshipFilterTypes';
import type { ExplorerSearch, ExplorerSort } from './search';
import type { Attribute } from '../records/api';
import {
  attributeCardinalities,
  maximumAllMatchSelections,
  relationshipMatches,
  type RelationshipMatch,
} from '../records/constants';
import { attributeValueTypes } from '../records/valueTypes';

/**
 * Whether the search narrows what the blueprint holds. An empty result of a
 * search that does not means the blueprint has no records yet, which calls
 * for another message than a search that matched nothing.
 */
export const narrowsRecords = (search: ExplorerSearch) =>
  Boolean(
    search.query?.trim() ||
    search.attributeFilters?.length ||
    search.relationshipFacets?.length ||
    search.systemTags?.length ||
    search.dataQuality ||
    search.exportStatus ||
    search.outdated,
  );

type RelationshipFilter = {
  field: string;
  selected_target_ids: string[];
  /** Omitted for `any`, the API's default. */
  match?: RelationshipMatch;
};

/**
 * Relationship paths only resolve against one blueprint version, so changing
 * the version scope drops relationship facets and path-based filters/sorts.
 */
export const withoutRelationshipPathScope = (
  search: ExplorerSearch,
): Partial<ExplorerSearch> => ({
  relationshipFacets: undefined,
  attributeFilters: search.attributeFilters?.filter(
    (filter) => !isRelationshipPath(filter.field),
  ),
  sort:
    search.sort && isRelationshipPath(search.sort.field)
      ? undefined
      : search.sort,
});

/**
 * Facets can reference relationship paths saved in the URL that are not
 * direct relationships of the selected blueprint revision.
 */
export const relationshipFacetSources = (
  relationshipFields: RelationshipFilterAttribute[],
  search: ExplorerSearch,
  // A link can filter on an attribute hidden from the filters; its chip must
  // still show, or the filter couldn't be seen or removed.
  attributes: readonly Attribute[] = [],
): RelationshipFilterAttribute[] => [
  ...relationshipFields,
  ...(search.relationshipFacets ?? []).flatMap(
    (facet): RelationshipFilterAttribute[] => {
      if (relationshipFields.some((field) => field.code === facet.field))
        return [];
      const hidden = attributes
        .filter(isRelationshipFilterAttribute)
        .find((attribute) => attribute.code === facet.field);
      if (hidden) return [hidden];
      // An `owned_records` filter picks records of several blueprints; the
      // filter bar names them once it has found them.
      if (
        attributes.some(
          (attribute) =>
            attribute.code === facet.field && isOwnedRecords(attribute),
        )
      )
        return [
          {
            cardinality: attributeCardinalities.many,
            code: facet.field,
            value_type: attributeValueTypes.relationship,
          },
        ];
      return facet.targetBlueprint
        ? [
            {
              cardinality: attributeCardinalities.many,
              code: facet.field,
              target_blueprint_code: facet.targetBlueprint,
              value_type: attributeValueTypes.relationship,
            },
          ]
        : [];
    },
  ),
];

export const selectedRelationshipFacets = (
  sources: RelationshipFilterAttribute[],
  search: ExplorerSearch,
): ExplorerRelationshipFacet[] =>
  sources
    .map((sourceRelationship) => {
      const facet = search.relationshipFacets?.find(
        (facet) => facet.field === sourceRelationship.code,
      );
      return {
        ...(facet?.hierarchyField
          ? { hierarchyField: facet.hierarchyField }
          : {}),
        ...(facet?.match ? { match: facet.match } : {}),
        ...(facet?.ownTree ? { ownTree: true as const } : {}),
        selectedIds: facet?.selectedIds ?? [],
        sourceRelationship,
      };
    })
    .filter((facet) => facet.selectedIds.length > 0);

/** Facets without a hierarchy match only their directly assigned targets. */
export const relationshipFiltersFromSearch = (
  search: ExplorerSearch,
): RelationshipFilter[] =>
  (search.relationshipFacets ?? []).flatMap((facet) =>
    facet.selectedIds?.length && !facet.hierarchyField
      ? [
          {
            field: facet.field,
            selected_target_ids: facet.selectedIds,
            // `all` only means something with several selected records.
            ...(facet.match === relationshipMatches.all &&
            facet.selectedIds.length > 1
              ? { match: relationshipMatches.all }
              : {}),
          },
        ]
      : [],
  );

type RelationshipTreeSelection = {
  field: string;
  hierarchyField: string;
  ownTree?: true;
  selectedIds: string[];
};

/** Facets with a hierarchy also match descendants of the selected targets. */
export const relationshipTreeSelectionsFromSearch = (
  search: ExplorerSearch,
): RelationshipTreeSelection[] =>
  (search.relationshipFacets ?? []).flatMap((facet) =>
    facet.selectedIds?.length && facet.hierarchyField
      ? [
          {
            field: facet.field,
            hierarchyField: facet.hierarchyField,
            ...(facet.ownTree ? { ownTree: true as const } : {}),
            selectedIds: facet.selectedIds,
          },
        ]
      : [],
  );

export const relationshipTreeFacetsRequest = (
  selections: RelationshipTreeSelection[],
  contextId: string,
) =>
  selections.map((selection) => ({
    // An own-tree facet walks the searched blueprint's hierarchy directly.
    ...(selection.ownTree
      ? {}
      : { source_relationship_field: selection.field }),
    hierarchy_field: selection.hierarchyField,
    context_id: contextId,
    selected_target_ids: selection.selectedIds,
  }));

export const updateRelationshipFacets = (
  current: ExplorerSearch['relationshipFacets'] = [],
  field: string,
  updates: RelationshipFacetUpdate,
) => {
  const remaining = current.filter((facet) => facet.field !== field);
  const nextFacet = {
    field,
    ...current.find((facet) => facet.field === field),
    ...updates,
  };
  // A match mode chooses among several selected records; with fewer, or
  // when set back to the default, it is dropped from the URL. Past the
  // records `all` may require, the picker shows it back on any.
  const selected = nextFacet.selectedIds?.length ?? 0;
  if (
    selected < 2 ||
    selected > maximumAllMatchSelections ||
    nextFacet.match === relationshipMatches.any
  )
    delete nextFacet.match;
  const relationshipFacets =
    updates.selectedIds?.length === 0 ? remaining : [...remaining, nextFacet];
  return relationshipFacets.length ? relationshipFacets : undefined;
};

/** Publication sorting needs the context whose publication state is sorted. */
export const requestSort = (
  sort: ExplorerSort | undefined,
  contextCode: string,
) =>
  sort?.field === explorerSortFields.publicationStatus
    ? { ...sort, context_code: contextCode }
    : sort;

export const toggledSort = (
  sort: ExplorerSort | undefined,
  field: string,
): ExplorerSort => ({
  field,
  direction:
    sort?.field === field && sort.direction === sortDirections.ascending
      ? sortDirections.descending
      : sortDirections.ascending,
});

/**
 * The data quality filter the search sends. Only viewers who may read rules
 * can filter by findings, so a filter from a link or saved view is dropped for
 * others, who cannot see its chip to remove it.
 */
export const dataQualityRequest = (
  search: ExplorerSearch,
  canReadRules: boolean,
) => (canReadRules ? search.dataQuality : undefined);

/**
 * The cache key of a search's results: `version` is the revision searched,
 * unless every version is, and `contextCode` the context it resolves in.
 */
export const explorerResultsQueryKey = (
  search: ExplorerSearch,
  version: number | undefined,
  contextCode: string,
  canReadRules: boolean,
) =>
  recordQueryKeys.search({
    allVersions: Boolean(search.allVersions),
    blueprint: search.blueprint,
    contextCode,
    filters: search.attributeFilters,
    query: search.query,
    relationshipFilters: relationshipFiltersFromSearch(search),
    relationshipTreeFacets: relationshipTreeSelectionsFromSearch(search),
    sort: requestSort(search.sort, contextCode),
    version,
    exportStatus: search.exportStatus,
    systemTags: search.systemTags,
    dataQuality: dataQualityRequest(search, canReadRules),
    outdated: Boolean(search.outdated),
  });

/** The search request's export status filter. */
export const exportStatusRequest = (search: ExplorerSearch) =>
  search.exportStatus && {
    extension_id: search.exportStatus.extension,
    ...(search.exportStatus.connection
      ? { connection: search.exportStatus.connection }
      : {}),
    status: search.exportStatus.status,
  };

/** Merges submitted search form values into the current Explorer search. */
export const submittedExplorerSearch = (
  search: ExplorerSearch,
  value: ExplorerSearch,
  currentVersion?: number,
) => {
  const keepsBlueprint = value.blueprint === search.blueprint;
  // Naming the current version explicitly is still the default scope.
  const scopeChanged =
    (value.version ?? currentVersion) !== (search.version ?? currentVersion) ||
    Boolean(value.allVersions) !== Boolean(search.allVersions);
  const nextSearch: ExplorerSearch = {
    ...(keepsBlueprint
      ? search
      : { relationshipFacets: undefined, attributeFilters: undefined }),
    version: undefined,
    allVersions: undefined,
    ...value,
    ...(scopeChanged ? withoutRelationshipPathScope(search) : {}),
  };
  // No record of the current revision is out of date, so narrowing the scope
  // to it ends the out-of-date filter rather than showing nothing.
  if (
    !nextSearch.allVersions &&
    (nextSearch.version ?? currentVersion) === currentVersion
  )
    nextSearch.outdated = undefined;
  return { nextSearch, scopeChanged };
};
