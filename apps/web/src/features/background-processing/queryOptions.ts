import { queryOptions } from '@tanstack/react-query';
import { getBackgroundProcessingStatus } from './api';
import { backgroundProcessingQueryKeys } from './queryKeys';

/** The workspace's background tasks by kind, with how many failed. */
export const backgroundProcessingStatusOptions = (
  workspaceId: string | undefined,
) =>
  queryOptions({
    queryKey: backgroundProcessingQueryKeys.status(workspaceId),
    queryFn: getBackgroundProcessingStatus,
  });
