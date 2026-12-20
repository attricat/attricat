import { navigationRoutes } from '../../components/navigation';
import { useQueryClient } from '@tanstack/react-query';
import { useNavigate } from '@tanstack/react-router';
import { capabilities } from '../auth/capabilities';
import { useCan } from '../auth/useCan';
import { defaultContextCode } from '../contexts/constants';
import { maximumSystemTagFilters } from './constants';
import type { DataQualityFilter } from '../rules/constants';
import {
  explorerResultsQueryKey,
  submittedExplorerSearch,
  toggledSort,
  updateRelationshipFacets,
  withoutRelationshipPathScope,
} from './explorerSearchState';
import type { RelationshipFacetUpdate } from './relationshipFilterTypes';
import type {
  AttributeFilter,
  BrowseBy,
  ExplorerSearch,
  ExplorerSort,
  ExportStatusFilter,
} from './search';

/** URL-backed Explorer search transitions. */
export const useExplorerSearchActions = (
  search: ExplorerSearch,
  currentVersion: number | undefined,
) => {
  const navigate = useNavigate({ from: navigationRoutes.explore });
  const queryClient = useQueryClient();
  const canReadRules = useCan(capabilities.rulesRead);
  // The record side panel stays open while the search changes.
  const go = (nextSearch: ExplorerSearch, replace = false) =>
    void navigate({
      to: navigationRoutes.explore,
      search: ({ record }) => ({ ...nextSearch, record }),
      replace,
    });

  const setAttributeFilters = (attributeFilters: AttributeFilter[]) =>
    go({
      ...search,
      attributeFilters: attributeFilters.length ? attributeFilters : undefined,
    });

  return {
    setExportStatus: (exportStatus: ExportStatusFilter | undefined) =>
      go({ ...search, exportStatus }),
    setSystemTags: (systemTags: string[]) =>
      go({ ...search, systemTags: systemTags.length ? systemTags : undefined }),
    /** A tag already filtered by, or one past the limit, changes nothing. */
    addSystemTag: (tag: string) => {
      const systemTags = search.systemTags ?? [];
      if (
        systemTags.includes(tag) ||
        systemTags.length >= maximumSystemTagFilters
      )
        return;
      go({ ...search, systemTags: [...systemTags, tag] });
    },
    setDataQuality: (dataQuality: DataQualityFilter | undefined) =>
      go({ ...search, dataQuality }),
    /**
     * Out-of-date records belong to older revisions, so the filter widens a
     * search of the current revision to every version.
     */
    setOutdated: (outdated: boolean) =>
      go(
        outdated
          ? {
              ...search,
              outdated: true,
              ...(search.version === undefined ||
              search.version === currentVersion
                ? {
                    version: undefined,
                    allVersions: true,
                    ...withoutRelationshipPathScope(search),
                  }
                : {}),
            }
          : { ...search, outdated: undefined },
      ),
    addAttributeFilter: (filter: AttributeFilter) =>
      go({
        ...search,
        attributeFilters: [...(search.attributeFilters ?? []), filter],
      }),
    updateAttributeFilter: (index: number, filter: AttributeFilter) => {
      const attributeFilters = [...(search.attributeFilters ?? [])];
      attributeFilters[index] = filter;
      go({ ...search, attributeFilters });
    },
    removeAttributeFilter: (index: number) =>
      setAttributeFilters(
        (search.attributeFilters ?? []).filter(
          (_, filterIndex) => filterIndex !== index,
        ),
      ),
    updateFacet: (field: string, updates: RelationshipFacetUpdate) =>
      go({
        ...search,
        relationshipFacets: updateRelationshipFacets(
          search.relationshipFacets,
          field,
          updates,
        ),
      }),
    changeContext: (context: string) => go({ ...search, context }),
    clearSort: () => go({ ...search, sort: undefined }),
    changeBrowseBy: (browseBy: BrowseBy) => go({ ...search, browseBy }),
    selectBlueprint: (blueprint: string | undefined) =>
      go({
        blueprint,
        context: search.context,
        sourceView: search.sourceView,
        query: search.query,
        relationshipFacets: undefined,
        attributeFilters: undefined,
      }),
    exploreBlueprint: (blueprint: string, sort?: ExplorerSort) =>
      go({
        blueprint,
        context: search.context,
        sourceView: search.sourceView,
        query: search.query,
        sort,
      }),
    showAllVersions: () =>
      go({
        ...search,
        version: undefined,
        allVersions: true,
        ...withoutRelationshipPathScope(search),
      }),
    toggleSort: (field: string) =>
      go({ ...search, sort: toggledSort(search.sort, field) }),
    /** `replace` keeps searches that follow typing out of the history. */
    submit: (value: ExplorerSearch, options?: { replace: boolean }) => {
      const { nextSearch } = submittedExplorerSearch(
        search,
        value,
        currentVersion,
      );
      // Resubmitting an unchanged search refreshes its first page.
      void queryClient.invalidateQueries({
        exact: true,
        queryKey: explorerResultsQueryKey(
          nextSearch,
          nextSearch.allVersions
            ? undefined
            : (nextSearch.version ?? currentVersion),
          nextSearch.context ?? defaultContextCode,
          canReadRules,
        ),
      });
      go(nextSearch, options?.replace);
    },
  };
};
