import { useQuery } from '@tanstack/react-query';
import { useClientConfig } from '../../app/clientConfig';
import { fetchSampleLogins, type SampleLogins } from './api';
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

/**
 * The sample accounts a workspace's sign-in page offers: the deployment's
 * when they are for this workspace, otherwise those of a demo workspace the
 * operator gave some. `null` for every other workspace.
 */
export const useWorkspaceSampleLogins = (
  identifier: string,
  deploymentSamples: SampleLogins | null,
  enabled: boolean,
) => {
  const own = deploymentSamples?.login_identifier === identifier;
  const workspace = useQuery({
    queryKey: authQueryKeys.workspaceSampleLogins(identifier),
    queryFn: () => fetchSampleLogins(identifier).catch(() => null),
    enabled: enabled && !own,
    staleTime: Infinity,
  });
  if (own) return { pending: false, samples: deploymentSamples };
  return {
    pending: !enabled || workspace.isPending,
    samples: workspace.data ?? null,
  };
};
