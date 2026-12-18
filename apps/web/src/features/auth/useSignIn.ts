import { useQueryClient } from '@tanstack/react-query';
import { useNavigate } from '@tanstack/react-router';
import { useState } from 'react';
import { startRoute } from '../../components/navigation';
import { clearIdentityCache } from './identityCache';
import { authQueryKeys } from './queryKeys';
import { takeReturnLocation } from './returnLocation';
import {
  type PendingSignIn,
  type Session,
  type SignInResult,
  isPendingSignIn,
} from './schemas';

/** Opens the app with a new session, where the sign-in started. */
export const useFinishSignIn = () => {
  const navigate = useNavigate();
  const queryClient = useQueryClient();
  return async (session: Session) => {
    clearIdentityCache(queryClient);
    queryClient.setQueryData(authQueryKeys.session(), session);
    await navigate({ replace: true, to: takeReturnLocation() ?? startRoute });
  };
};

/**
 * A password sign-in: the session once every step is done, or the step it
 * waits for.
 */
export const usePasswordSignIn = () => {
  const finish = useFinishSignIn();
  const [pending, setPending] = useState<PendingSignIn | null>(null);
  const handle = async (result: SignInResult) => {
    if (isPendingSignIn(result)) setPending(result);
    else await finish(result);
  };
  return { handle, pending, restart: () => setPending(null) };
};
