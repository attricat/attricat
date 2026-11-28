import { QueryClient } from '@tanstack/react-query';
import { describe, expect, it, vi } from 'vitest';
import { ApiRequestError } from '../../api/request';
import { authQueryKeys } from './queryKeys';
import { signOutWhenUnauthenticated } from './sessionExpiry';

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
