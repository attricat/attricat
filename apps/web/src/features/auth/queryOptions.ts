import { queryOptions } from '@tanstack/react-query';
import { currentSession, fetchAccountWorkspaces } from './api';
import { authQueryKeys } from './queryKeys';

/** The signed-in session, or `null` when nobody is signed in. */
export const sessionOptions = () =>
  queryOptions({
    queryKey: authQueryKeys.session(),
    queryFn: currentSession,
  });

/** The signed-in account's workspaces, to switch between. */
export const accountWorkspacesOptions = () =>
  queryOptions({
    queryKey: authQueryKeys.accountWorkspaces(),
    queryFn: fetchAccountWorkspaces,
  });
