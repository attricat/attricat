import { QueryClient } from '@tanstack/react-query';
import { describe, expect, it, vi } from 'vitest';
import { ApiRequestError } from '../../api/request';
import { authQueryKeys } from './queryKeys';
import {
  checkSessionWhenSuspended,
  signOutWhenUnauthenticated,
} from './sessionExpiry';

const session = { user_id: 'u', workspace_id: 'w' };

describe('signOutWhenUnauthenticated', () => {
  it('ends the session at once, only when a request is unauthenticated', () => {
    const client = new QueryClient();
    client.setQueryData(authQueryKeys.session(), session);
    const invalidate = vi.spyOn(client, 'invalidateQueries');
    const signOut = signOutWhenUnauthenticated(client);

    signOut(new ApiRequestError(403, 'no', 'forbidden'));
    signOut(new ApiRequestError(401, 'bad', 'invalid_credentials'));
    signOut(new ApiRequestError(429, 'slow down', 'rate_limited'));
    expect(client.getQueryData(authQueryKeys.session())).toEqual(session);

    signOut(new ApiRequestError(401, 'sign in', 'unauthenticated'));
    expect(client.getQueryData(authQueryKeys.session())).toBeNull();
    // No request asks the server again.
    expect(invalidate).not.toHaveBeenCalled();
  });

  it('stops the other queries still running', () => {
    const client = new QueryClient();
    client.setQueryData(authQueryKeys.session(), session);
    const cancel = vi.spyOn(client, 'cancelQueries');
    const signOut = signOutWhenUnauthenticated(client);

    signOut(new ApiRequestError(401, 'sign in', 'unauthenticated'));
    signOut(new ApiRequestError(401, 'sign in', 'unauthenticated'));
    // The second 401 of a burst finds the session already ended.
    expect(cancel).toHaveBeenCalledTimes(1);
  });
});

describe('checkSessionWhenSuspended', () => {
  it('checks the session again only when the workspace is suspended', () => {
    const client = new QueryClient();
    client.setQueryData(authQueryKeys.session(), session);
    const reset = vi.spyOn(client, 'resetQueries');
    const cancel = vi.spyOn(client, 'cancelQueries');
    const check = checkSessionWhenSuspended(client);

    check(new ApiRequestError(403, 'no', 'forbidden'));
    check(new ApiRequestError(401, 'sign in', 'unauthenticated'));
    expect(reset).not.toHaveBeenCalled();

    check(new ApiRequestError(403, 'suspended', 'workspace_suspended'));
    expect(cancel).toHaveBeenCalledTimes(1);
    expect(reset).toHaveBeenCalledWith({
      queryKey: authQueryKeys.session(),
      exact: true,
    });
  });

  it('leaves a session that is already being checked alone', () => {
    const client = new QueryClient();
    const reset = vi.spyOn(client, 'resetQueries');

    checkSessionWhenSuspended(client)(
      new ApiRequestError(403, 'suspended', 'workspace_suspended'),
    );
    expect(reset).not.toHaveBeenCalled();
  });
});
