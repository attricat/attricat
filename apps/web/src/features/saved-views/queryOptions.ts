import { queryOptions } from '@tanstack/react-query';
import { getSavedView, listSavedViews } from './api';
import { savedViewQueryKeys } from './queryKeys';

/** A saved search, or with `link` a shared view-state link, by id. */
export const savedViewOptions = (id: string, link: boolean) =>
  queryOptions({
    queryKey: savedViewQueryKeys.detail(id, link),
    queryFn: ({ signal }) => getSavedView(id, link, signal),
  });

/** The saved searches the caller can open whose name matches `search`. */
export const savedViewListOptions = (search: string) =>
  queryOptions({
    queryKey: savedViewQueryKeys.list(search),
    queryFn: ({ signal }) => listSavedViews(search, signal),
  });
