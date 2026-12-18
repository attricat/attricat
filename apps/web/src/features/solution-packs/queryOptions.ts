import { queryOptions } from '@tanstack/react-query';
import {
  getApplication,
  getInstall,
  getPlan,
  listApplications,
  previewUndo,
  solutionPackCatalog,
} from './api';
import { installPollInterval } from './constants';
import { solutionPackQueryKeys } from './queryKeys';
import type { Install } from './schemas';

/** Whether the server is still working on an install. */
export const isInstalling = (install: Install | undefined) =>
  install?.state === 'queued' || install?.state === 'running';

export const catalogOptions = () =>
  queryOptions({
    queryKey: solutionPackQueryKeys.catalog(),
    queryFn: solutionPackCatalog,
  });

/** One install, read again while it runs. */
export const installOptions = (id: string) =>
  queryOptions({
    queryKey: solutionPackQueryKeys.install(id),
    queryFn: () => getInstall(id),
    refetchInterval: (query) =>
      isInstalling(query.state.data) ? installPollInterval : false,
  });

export const planOptions = (id: string) =>
  queryOptions({
    queryKey: solutionPackQueryKeys.plan(id),
    queryFn: () => getPlan(id),
  });

export const applicationsOptions = () =>
  queryOptions({
    queryKey: solutionPackQueryKeys.applications(),
    queryFn: listApplications,
  });

export const applicationOptions = (id: string) =>
  queryOptions({
    queryKey: solutionPackQueryKeys.application(id),
    queryFn: () => getApplication(id),
  });

/** What an undo would remove now; never shown from an earlier look. */
export const undoPreviewOptions = (id: string, includePrerequisites: boolean) =>
  queryOptions({
    queryKey: solutionPackQueryKeys.undo(id, includePrerequisites),
    queryFn: () => previewUndo(id, includePrerequisites),
    gcTime: 0,
    staleTime: 0,
  });
