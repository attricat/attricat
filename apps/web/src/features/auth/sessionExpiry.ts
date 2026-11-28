import { hashKey, type QueryClient } from '@tanstack/react-query';
import { ApiRequestError } from '../../api/request';
import { httpStatus } from '../../api/httpStatus';
import { authQueryKeys } from './queryKeys';

/** The API's code for a request without a valid session or token. */
export const unauthenticatedErrorCode = 'unauthenticated';

/**
 * Treats the session as ended as soon as a request reports it is no longer
 * signed in, so an expired or revoked session leads straight to sign-in.
 * Asking the server again would cost a request for each query that failed
 * at once, and a proxy's rate limit can then answer the session check with
 * a 429 that keeps the stale session on screen.
 */
export const signOutWhenUnauthenticated =
  (client: QueryClient) => (error: unknown) => {
    if (
      !(error instanceof ApiRequestError) ||
      error.status !== httpStatus.unauthorized ||
      error.code !== unauthenticatedErrorCode ||
      client.getQueryData(authQueryKeys.session()) === null
    )
      return;
    // The layout redirects to sign-in, remembering the page, and then drops
    // every other query; stop the ones still asking in the meantime.
    void client.cancelQueries({
      predicate: (query) =>
        query.queryHash !== hashKey(authQueryKeys.session()),
    });
    client.setQueryData(authQueryKeys.session(), null);
  };
