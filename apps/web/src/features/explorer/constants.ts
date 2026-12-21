import { attributeFilterOperators } from '../records/constants';
import type { ApiErrorCode } from '../../api/errors';

// Search and filter limits.
export const maximumAttributeFilters = 20;
/**
 * Most system tags one search filters by, as the API's `MAX_SYSTEM_TAG_FILTERS`;
 * saved searches store as many.
 */
export const maximumSystemTagFilters = 20;
/** Delay before a typed tag prefix asks the server for matching tags. */
export const systemTagSearchDebounceMs = 250;
/** How long listed tag counts stay fresh while the filter is reopened. */
export const systemTagFacetStaleTimeMs = 30_000;
/** How long typing in the query field pauses before the search runs. */
export const searchAsYouTypeDelayMs = 350;
export const maximumAgentSelection = 50;
export const maximumAgentInstructionsLength = 1_000;
export const maximumAgentConversationBlueprintNameLength = 120;
export const maximumAgentRecordLabelLength = 60;

// Storage keys.
export const lastBlueprintStorageKey = 'attricat.explorer.last-blueprint';
export const columnPreferencesStorageKeyPrefix =
  'attricat.explorer.column-preferences.';
/** Local storage of when each blueprint was viewed, by workspace and user. */
export const blueprintViewsStorageKeyPrefix =
  'attricat.explorer.blueprint-views.';
export const browseByStorageKeyPrefix = 'attricat.explorer.browse-by.';
/** Local storage of the results layout chosen for a blueprint, by its ID. */
export const resultsLayoutStorageKeyPrefix = 'attricat.explorer.layout.';
/** Session storage of a relationship picker tab, followed by its token. */
export const relationshipPickerStorageKeyPrefix =
  'attricat.relationshipPicker.';

// Attribute visibility scope used to hide attributes from the Explorer.
export const explorerVisibilityScope = 'explorer';

// Relationship paths such as `brand.country` join attribute codes with a dot.
export const relationshipPathSeparator = '.';
/** Joins the hop labels of a relationship path, as in "Model → Brand". */
export const relationshipPathLabelSeparator = ' → ';
/** Most relationship hops a Browse rail path follows. */
export const maximumBrowsePathHops = 3;
/** Most relationship paths the Browse rail offers after the direct fields. */
export const maximumBrowsePaths = 15;

export const defaultAttributeFilterOperator = attributeFilterOperators.eq;
/** Cell shortcuts always filter by equality rather than guessing an operator. */
export const cellFilterOperator = attributeFilterOperators.eq;

export const versionScopes = {
  all: 'all',
  current: 'current',
} as const;

export const sortDirections = {
  ascending: 'asc',
  descending: 'desc',
} as const;

export const explorerSortFields = {
  blueprintVersion: 'blueprint_version',
  publicationStatus: 'publication_status',
} as const;

export const invalidSearchSortErrorCode =
  'invalid_search_sort' satisfies ApiErrorCode;

export const relationshipPathSortErrorCode =
  'relationship_path_sort_requires_single_result_version' satisfies ApiErrorCode;

export const explorerColumnIds = {
  actions: 'actions',
  display: 'display',
  id: 'id',
  publication: 'publication',
  schema: 'schema',
  select: 'select',
  systemTags: 'systemTags',
} as const;

export const builtInConfigurableColumnIds: string[] = [
  explorerColumnIds.id,
  explorerColumnIds.display,
  explorerColumnIds.publication,
  explorerColumnIds.schema,
  explorerColumnIds.systemTags,
];

/** Built-in columns a viewer shows only after choosing them. */
export const defaultHiddenColumnIds: readonly string[] = [
  explorerColumnIds.publication,
  explorerColumnIds.schema,
  explorerColumnIds.systemTags,
];

// Extension integration literals.
export const explorerTableCellCapability = 'client.explorer_table_cell';
export const attricatRendererPrefix = 'attricat.';

// Result table virtualization.
export const estimatedResultRowHeight = 53;
// Rows re-render only when their data changes, so a short overscan is enough
// to keep fast scrolling from showing blank space.
export const resultRowOverscan = 5;
/** Records previewed per blueprint when no blueprint is chosen. */
export const overviewRecordsPerBlueprint = 5;
/**
 * Searches sent at once by a view that runs one per blueprint or per board
 * column; the rest wait their turn.
 */
export const concurrentFanOutSearches = 4;
/**
 * How long an overview or a board column stays fresh through focus changes
 * and remounts.
 */
export const overviewStaleTimeMs = 30_000;

// Layout dimensions.
/** The record panel floats over the results; keep most of them visible. */
export const recordPanelWidth = 'clamp(420px, 36vw, 680px)';
/** Marks links that switch the panel to another record, so clicking one does not close it. */
export const recordPanelOpenerAttribute = 'data-record-panel-opener';
export const resultsTableHeight = {
  xs: 'calc(100dvh - 220px)',
  md: 'calc(100dvh - 165px)',
};
export const displayColumnMinWidth = 280;
/** Keeps a relationship column's labels readable rather than wrapped word by word. */
export const linkedRecordsColumnMinWidth = 220;
export const browseRailWidth = 280;
/** One nesting level of the browse rail tree. */
export const browseRailIndent = 2;
/** Keeps leaf labels aligned with the labels of expandable nodes. */
export const browseRailToggleWidth = 28;
export const idColumnWidth = 48;
export const blueprintSelectWidth = 280;
export const searchScopePopoverWidth = 280;
export const systemTagPickerWidth = 320;
export const searchSyntaxPopoverMaxWidth = 440;
export const resultsLoadingIndicatorSize = 80;
export const columnPreferencesListMaxHeight = 480;
export const agentRecordListMaxHeight = 140;
export const selectedRecordListMaxHeight = 360;
export const selectedRecordListWidth = 360;
/** A board column, wide enough for a record label on two lines. */
export const boardColumnWidth = 280;
/** Between board columns, in theme spacing units. */
export const boardColumnGap = 2;
export const boardGroupSelectWidth = 220;
/** The records a board column lists; its count says how many there are. */
export const boardColumnPageSize = 20;
export const agentInstructionsRows = 3;
export const pendingVersionPlaceholder = '…';
export const loadMoreRowKey = 'load-more';
// Sticky header cells must stay above sticky body cells while scrolling.
export const stickyHeaderLayer = 3;
export const stickyBodyLayer = 1;

// Query autocomplete shows about eight suggestions before scrolling.
export const querySuggestionListMaxHeight = 360;
