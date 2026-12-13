import { defaultStringifySearch } from '@tanstack/react-router';
import { z } from 'zod';
import { exportStatuses } from '../extension-exports/constants';
import { dataQualityFilters } from '../rules/constants';
import { recordSearchFilterSchema } from '../records/searchFilterSchema';
import {
  relationshipMatches,
  relationshipPickerModes,
} from '../records/constants';
import {
  maximumAttributeFilters,
  maximumSystemTagFilters,
  sortDirections,
} from './constants';
import { recordIdsQuery } from './querySyntax';

const attributeFilterSearchSchema = recordSearchFilterSchema.safeExtend({
  field: z.string().trim().min(1),
});

const relationshipFacetSearchSchema = z.object({
  field: z.string().trim().min(1),
  selectedIds: z.array(z.string().uuid()).optional(),
  targetBlueprint: z.string().trim().min(1).optional(),
  /** Self-targeting field of the target; selections then match descendants. */
  hierarchyField: z.string().trim().min(1).optional(),
  /**
   * `field` is the searched blueprint's own hierarchy field: a selection
   * matches the selected records and their descendants.
   */
  ownTree: z.literal(true).optional(),
  /** How several selected records match; absent means any of them. */
  match: z.enum([relationshipMatches.any, relationshipMatches.all]).optional(),
});

/** The relationship field the browse rail lists, or `false` when it is hidden. */
export const browseBySchema = z.union([
  z.string().trim().min(1),
  z.literal(false),
]);

/** Records with one export status at one export extension's destination. */
const exportStatusFilterSchema = z.object({
  extension: z.string().trim().min(1),
  // The server's connection key pattern, so a malformed link drops the
  // filter instead of failing the search.
  connection: z
    .string()
    .regex(/^[A-Za-z0-9._-]{1,128}$/)
    .optional(),
  status: z.enum(exportStatuses),
});
export type ExportStatusFilter = z.infer<typeof exportStatusFilterSchema>;

export const explorerSearchSchema = z.object({
  savedView: z.uuid().optional().catch(undefined),
  viewState: z.uuid().optional().catch(undefined),
  sourceView: z.uuid().optional().catch(undefined),
  blueprint: z.string().trim().min(1).optional().catch(undefined),
  version: z.coerce.number().int().positive().optional().catch(undefined),
  allVersions: z.boolean().optional().catch(undefined),
  query: z.string().trim().min(1).optional().catch(undefined),
  context: z.string().trim().min(1).optional().catch(undefined),
  locked: z.boolean().optional().catch(undefined),
  sort: z
    .object({
      field: z.string().trim().min(1),
      direction: z.enum([sortDirections.ascending, sortDirections.descending]),
    })
    .optional()
    .catch(undefined),
  relationshipFacets: z
    .array(relationshipFacetSearchSchema)
    .optional()
    .catch(undefined),
  attributeFilters: z
    .array(attributeFilterSearchSchema)
    .max(maximumAttributeFilters)
    .optional()
    .catch(undefined),
  browseBy: browseBySchema.optional().catch(undefined),
  exportStatus: exportStatusFilterSchema.optional().catch(undefined),
  /** Results carry every one of these system tags. */
  systemTags: z
    .array(z.string().trim().min(1))
    .max(maximumSystemTagFilters)
    .optional()
    .catch(undefined),
  dataQuality: z.enum(dataQualityFilters).optional().catch(undefined),
  /** Only records pinned to an older blueprint revision than the current one. */
  outdated: z.literal(true).optional().catch(undefined),
});

export type AttributeFilter = z.infer<typeof attributeFilterSearchSchema>;
export type BrowseBy = z.infer<typeof browseBySchema>;
export type ExplorerSearch = z.infer<typeof explorerSearchSchema>;

export const inlineExplorerSearch = (
  search: ExplorerSearch,
): ExplorerSearch => {
  const state = { ...search };
  delete state.savedView;
  delete state.viewState;
  delete state.sourceView;
  return state;
};

// The router's own format, which quotes strings that would otherwise parse back
// as JSON: a search for `12345` must not return as a number and be dropped.
export const inlineExplorerSearchParams = (search: ExplorerSearch) =>
  new URLSearchParams(defaultStringifySearch(inlineExplorerSearch(search)));

export const parseExplorerSearch = (
  input: Record<string, unknown>,
): ExplorerSearch => explorerSearchSchema.parse(input);

/**
 * The Explorer route's URL: the search plus the record open in the side
 * panel. The panel is not part of the search, so saved views never store it.
 */
const explorerRouteSearchSchema = explorerSearchSchema.extend({
  record: z.uuid().optional().catch(undefined),
  /**
   * The token of a relationship picker that opened this tab to choose
   * records; never part of a saved search. See RelationshipPickerSelectionBar.
   */
  relationshipPicker: z.uuid().optional().catch(undefined),
  relationshipPickerMode: z
    .enum(relationshipPickerModes)
    .optional()
    .catch(undefined),
});

type ExplorerRouteSearch = z.infer<typeof explorerRouteSearchSchema>;

export const parseExplorerRouteSearch = (
  input: Record<string, unknown>,
): ExplorerRouteSearch => explorerRouteSearchSchema.parse(input);

/**
 * The search itself, without the record open in the panel or the
 * relationship picker the tab serves.
 */
export const withoutPanelRecord = (
  routeSearch: ExplorerRouteSearch,
): ExplorerSearch => {
  const search = { ...routeSearch };
  delete search.record;
  delete search.relationshipPicker;
  delete search.relationshipPickerMode;
  return search;
};

/**
 * Values a record created from a relationship picker's Explorer starts with:
 * the records its plain relationship facets select, such as the product a
 * scoped picker filters by, so the new record fits the scope.
 */
export const pickerCreateValues = (
  facets: ExplorerSearch['relationshipFacets'],
): Record<string, string[]> =>
  Object.fromEntries(
    (facets ?? [])
      .filter(
        (facet) =>
          facet.selectedIds?.length && !facet.hierarchyField && !facet.ownTree,
      )
      .map((facet) => [facet.field, facet.selectedIds ?? []]),
  );

/** The relationship picker an Explorer tab chooses records for, if any. */
export type RelationshipPickerSession = {
  token: string;
  mode: (typeof relationshipPickerModes)[keyof typeof relationshipPickerModes];
};

export const relationshipPickerSession = ({
  relationshipPicker,
  relationshipPickerMode,
}: ExplorerRouteSearch): RelationshipPickerSession | null =>
  relationshipPicker
    ? {
        token: relationshipPicker,
        mode: relationshipPickerMode ?? relationshipPickerModes.many,
      }
    : null;

export type ExplorerSort = NonNullable<ExplorerSearch['sort']>;

/**
 * A fresh search of the same blueprint and version scope that matches only
 * the given records; filters and facets are dropped so none can hide them.
 */
export const recordSelectionSearch = (
  search: ExplorerSearch,
  recordIds: string[],
): ExplorerSearch => ({
  blueprint: search.blueprint,
  version: search.version,
  allVersions: search.allVersions,
  context: search.context,
  locked: search.locked,
  sort: search.sort,
  query: recordIdsQuery(recordIds),
});

/**
 * The search listing the records whose `field` links to `recordId`, across
 * every version of their blueprint.
 */
export const incomingRelationshipSearch = (
  recordId: string,
  relationship: { source_blueprint: string; field: string },
): ExplorerSearch => ({
  blueprint: relationship.source_blueprint,
  allVersions: true,
  relationshipFacets: [{ field: relationship.field, selectedIds: [recordId] }],
});
