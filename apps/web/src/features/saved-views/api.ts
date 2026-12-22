import { request, requestNoContent, jsonRequest } from '../../api/request';
import { itemsResponseSchema } from '../../api/listResponse';
import { inlineExplorerSearch, type ExplorerSearch } from '../explorer/search';
import {
  EXPLORER_SEARCH_KIND,
  SAVED_VIEWS_PATH,
  VIEW_STATE_LINKS_PATH,
  type SavedViewVisibility,
} from './constants';
import { savedViewSchema } from './schemas';
import { uuidSegment } from '../../api/pathSegments';

const statePayload = (state: ExplorerSearch) => ({
  kind: EXPLORER_SEARCH_KIND,
  state: inlineExplorerSearch(state),
});

export const listSavedViews = (search: string, signal?: AbortSignal) =>
  request(
    search
      ? `${SAVED_VIEWS_PATH}?${new URLSearchParams({ q: search })}`
      : SAVED_VIEWS_PATH,
    itemsResponseSchema(savedViewSchema),
    { signal },
  );
export const getSavedView = (id: string, link: boolean, signal?: AbortSignal) =>
  request(
    `${link ? VIEW_STATE_LINKS_PATH : SAVED_VIEWS_PATH}/${uuidSegment(id)}`,
    savedViewSchema,
    { signal },
  );
export const createSavedView = (
  name: string,
  description: string,
  visibility: SavedViewVisibility,
  state: ExplorerSearch,
) =>
  request(
    SAVED_VIEWS_PATH,
    savedViewSchema,
    jsonRequest('POST', {
      ...statePayload(state),
      name,
      description,
      visibility,
    }),
  );
export const updateSavedView = (
  id: string,
  name: string,
  description: string,
  visibility: SavedViewVisibility,
  state: ExplorerSearch,
) =>
  request(
    `${SAVED_VIEWS_PATH}/${uuidSegment(id)}`,
    savedViewSchema,
    jsonRequest('PUT', {
      ...statePayload(state),
      name,
      description,
      visibility,
    }),
  );
export const deleteSavedView = (id: string) =>
  requestNoContent(`${SAVED_VIEWS_PATH}/${uuidSegment(id)}`, {
    method: 'DELETE',
  });
export const createViewStateLink = (state: ExplorerSearch) =>
  request(
    VIEW_STATE_LINKS_PATH,
    savedViewSchema,
    jsonRequest('POST', statePayload(state)),
  );
