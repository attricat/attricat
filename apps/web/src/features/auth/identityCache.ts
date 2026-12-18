import { hashKey, type Query, type QueryClient } from '@tanstack/react-query';
import { clientConfigQueryKey } from '../../app/clientConfig';
import { authQueryKeys } from './queryKeys';

/**
 * What the server answers the same for everyone, signed in or not. Dropping
 * these with an identity's data would send the sign-in page back to loading.
 */
const deploymentQueryHashes = new Set([
  hashKey(clientConfigQueryKey),
  hashKey(authQueryKeys.sampleLogins()),
]);

/** A workspace's sample accounts, which its sign-in page shows anyone. */
const isWorkspaceSampleLogins = (query: Query) => {
  const [scope, kind] = authQueryKeys.sampleLogins();
  return query.queryKey[0] === scope && query.queryKey[1] === kind;
};

/**
 * Drops everything cached for an identity, and cancels its requests, so the
 * next one never sees it. `keep` spares one more query.
 */
export const clearIdentityCache = (client: QueryClient, keep?: Query) => {
  client.removeQueries({
    predicate: (query) =>
      query !== keep &&
      !deploymentQueryHashes.has(query.queryHash) &&
      !isWorkspaceSampleLogins(query),
  });
  client.getMutationCache().clear();
};
