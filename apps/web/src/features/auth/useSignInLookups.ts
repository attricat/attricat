import { useQuery } from '@tanstack/react-query';
import { useClientConfig } from '../../app/clientConfig';
import { fetchSampleLogins } from './api';
import { authQueryKeys } from './queryKeys';

/**
 * What the sign-in steps need before they can show a form: the seeded
 * accounts, and the identifier of the deployment's only workspace, or `null`
 * when people choose one. Failed lookups are cached as `null` too, so a form
 * that mounts does not ask again and send its page back to loading.
 */
export const useSignInLookups = () => {
  const samples = useQuery({
    queryKey: authQueryKeys.sampleLogins(),
    queryFn: () => fetchSampleLogins().catch(() => null),
    staleTime: Infinity,
  });
  const { config, pending } = useClientConfig();
  return {
    pending: samples.isPending || pending,
    samples: samples.data ?? null,
    singleWorkspace: config?.sign_in_workspace ?? null,
  };
};
