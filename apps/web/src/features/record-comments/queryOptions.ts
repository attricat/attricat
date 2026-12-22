import { infiniteQueryOptions } from '@tanstack/react-query';
import { readAheadStaleTimeMs } from '../records/queryOptions';
import { listComments } from './api';
import { commentQueryKeys } from './queryKeys';
import { firstPageCursor, nextPageCursor } from '../../api/listResponse';

/** A record's comments, newest page first, as seen by the signed-in user. */
export const recordCommentsOptions = (
  session: { workspace_id: string; user_id: string } | undefined,
  recordId: string,
) =>
  infiniteQueryOptions({
    queryKey: commentQueryKeys.record(
      session?.workspace_id,
      session?.user_id,
      recordId,
    ),
    queryFn: ({ pageParam }) => listComments(recordId, pageParam),
    initialPageParam: firstPageCursor,
    getNextPageParam: nextPageCursor,
    staleTime: readAheadStaleTimeMs,
    enabled: Boolean(session),
  });
