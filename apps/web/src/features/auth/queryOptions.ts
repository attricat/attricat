import { queryOptions } from '@tanstack/react-query';
import {
  currentSession,
  fetchAccountWorkspaces,
  fetchTwoStepStatus,
} from './api';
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

/** Whether the signed-in account uses two-step login, and can or must. */
export const twoStepStatusOptions = () =>
  queryOptions({
    queryKey: authQueryKeys.twoStep(),
    queryFn: fetchTwoStepStatus,
  });
