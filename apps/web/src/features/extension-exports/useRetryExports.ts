import { useMutation, useQueryClient } from '@tanstack/react-query';
import { randomUuid } from '../../components/randomUuid';
import { retryExports } from './api';
import { extensionFailureQueryKeys } from '../extension-failures/queryKeys';
import { extensionExportQueryKeys } from './queryKeys';

type RetrySelection = Omit<
  Parameters<typeof retryExports>[1],
  'idempotencyKey'
>;

/** Retries exports of an extension, each call as one idempotent request. */
export const useRetryExports = (onRetried?: () => void) => {
  const client = useQueryClient();
  return useMutation({
    mutationFn: ({
      extensionId,
      selection,
    }: {
      extensionId: string;
      selection: RetrySelection;
    }) =>
      retryExports(extensionId, {
        ...selection,
        idempotencyKey: randomUuid(),
      }),
    onSuccess: () => {
      onRetried?.();
      // Retried deliveries leave the failure lists too.
      return Promise.all([
        client.invalidateQueries({ queryKey: extensionExportQueryKeys.all }),
        client.invalidateQueries({ queryKey: extensionFailureQueryKeys.all }),
      ]);
    },
  });
};
