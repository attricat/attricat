import { infiniteQueryOptions } from '@tanstack/react-query';
import { firstPageCursor, nextPageCursor } from '../../api/listResponse';
import { listDeliveryFailures, listRunFailures } from './api';
import { extensionFailureQueryKeys } from './queryKeys';

/**
 * Pages of the failed, retrying and partly failed runs of one installed
 * extension, or of every extension without an ID.
 */
export const runFailuresOptions = (extensionId?: string) =>
  infiniteQueryOptions({
    queryKey: extensionFailureQueryKeys.runs(extensionId),
    queryFn: ({ pageParam }) => listRunFailures(extensionId, pageParam),
    initialPageParam: firstPageCursor,
    getNextPageParam: nextPageCursor,
  });

/** Pages of the event deliveries handlers rejected or gave up on. */
export const deliveryFailuresOptions = (extensionId?: string) =>
  infiniteQueryOptions({
    queryKey: extensionFailureQueryKeys.deliveries(extensionId),
    queryFn: ({ pageParam }) => listDeliveryFailures(extensionId, pageParam),
    initialPageParam: firstPageCursor,
    getNextPageParam: nextPageCursor,
  });
