import { useQuery } from '@tanstack/react-query';
import { sessionOptions } from '../auth/queryOptions';
import { getCommentCount } from './api';
import { commentQueryKeys } from './queryKeys';

/**
 * How many comments a record has, as seen by the signed-in user; its data is
 * undefined until it loads or when `enabled` is false.
 */
export const useRecordCommentCount = (recordId: string, enabled = true) => {
  const session = useQuery(sessionOptions());
  return useQuery({
    queryKey: commentQueryKeys.count(
      session.data?.workspace_id,
      session.data?.user_id,
      recordId,
    ),
    queryFn: ({ signal }) => getCommentCount(recordId, signal),
    enabled: enabled && Boolean(session.data),
    select: (data) => data.count,
  });
};
