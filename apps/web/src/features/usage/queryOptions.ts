import { queryOptions } from '@tanstack/react-query';
import { getWorkspaceUsage } from './api';
import { usageStaleTimeMs } from './constants';
import { usageQueryKeys } from './queryKeys';

/** The workspace's usage; asked only of those who manage the workspace. */
export const workspaceUsageOptions = (enabled = true) =>
  queryOptions({
    queryKey: usageQueryKeys.workspace(),
    queryFn: getWorkspaceUsage,
    enabled,
    staleTime: usageStaleTimeMs,
  });
