export const SAVED_VIEW_VISIBILITY_PRIVATE = 'private';
export const SAVED_VIEW_VISIBILITY_WORKSPACE = 'workspace';
/** Shared through a link; set by the server, never chosen when saving. */
export const SAVED_VIEW_VISIBILITY_LINK = 'link';
/** The visibilities a user chooses between when saving a search. */
export type SavedViewVisibility =
  typeof SAVED_VIEW_VISIBILITY_PRIVATE | typeof SAVED_VIEW_VISIBILITY_WORKSPACE;

export const MAXIMUM_INLINE_LINK_LENGTH = 1800;
export const SAVED_VIEW_NAME_MAX_LENGTH = 120;
export const SAVED_VIEW_DESCRIPTION_MAX_LENGTH = 500;
export const SAVED_VIEW_SEARCH_MAX_LENGTH = 120;
export const SAVED_VIEW_SEARCH_DEBOUNCE_MS = 250;
/** The most saved searches shown as links above a blueprint's results. */
export const MAX_SAVED_SEARCH_TABS = 10;

export const SOURCE_VIEW_PARAM = 'sourceView';
export const SAVED_VIEW_PARAM = 'savedView';
export const VIEW_STATE_PARAM = 'viewState';

export const SAVED_VIEWS_PATH = '/api/saved-views';
export const VIEW_STATE_LINKS_PATH = '/api/view-state-links';
export const EXPLORER_SEARCH_KIND = 'explorer_search';
/** How long the saved searches above the results stay fresh. */
export const SAVED_SEARCH_TABS_STALE_TIME_MS = 30_000;
