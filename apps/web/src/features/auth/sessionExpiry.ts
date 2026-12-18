import { hashKey, type QueryClient } from '@tanstack/react-query';
import type { ApiErrorCode } from '../../api/errors';
import { ApiRequestError } from '../../api/request';
import { httpStatus } from '../../api/httpStatus';
import { authQueryKeys } from './queryKeys';

/** The API's code for a request without a valid session or token. */
export const unauthenticatedErrorCode = 'unauthenticated';

/** The API's code for every request while the operator has suspended the workspace. */
export const workspaceSuspendedErrorCode =
  'workspace_suspended' satisfies ApiErrorCode;

/** Whether a request failed because the workspace is suspended. */
export const isWorkspaceSuspended = (error: unknown) =>
  error instanceof ApiRequestError &&
  error.status === httpStatus.forbidden &&
  error.code === workspaceSuspendedErrorCode;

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

/**
 * Checks the session again as soon as a request reports that the workspace
 * was suspended, so the layout replaces the app with the suspension notice
 * instead of showing each failed request on its own.
 */
export const checkSessionWhenSuspended =
  (client: QueryClient) => (error: unknown) => {
    if (
      !isWorkspaceSuspended(error) ||
      !client.getQueryData(authQueryKeys.session())
    )
      return;
    void client.cancelQueries({
      predicate: (query) =>
        query.queryHash !== hashKey(authQueryKeys.session()),
    });
    void client.resetQueries({
      queryKey: authQueryKeys.session(),
      exact: true,
    });
  };
