import { useQuery, type QueryClient } from '@tanstack/react-query';
import { z } from 'zod';
import { request } from '../api/request';
import { supportedLanguages } from '../i18n';

export const clientConfigSchema = z.object({
  /** A language this build lacks counts as no preference. */
  default_language: z.enum(supportedLanguages).nullable().catch(null),
  /** The only workspace a single-workspace deployment signs in to. */
  sign_in_workspace: z.string().nullable(),
  /** The Grafana Faro collector browsers report to; `null` keeps it off. */
  faro: z
    .object({
      url: z.string(),
      environment: z.string().nullable(),
      version: z.string(),
    })
    .nullable()
    .catch(null),
  /** The deployment's own address; `null` when it has not set one. */
  web_url: z.string().nullable().catch(null),
  /**
   * Where a workspace's billing is managed, with {@link billingWorkspacePlaceholder}
   * for its ID; `null` offers no billing link.
   */
  billing_url: z.string().nullable().catch(null),
});

/** Stands for the workspace's ID in `billing_url`. */
export const billingWorkspacePlaceholder = '{workspace_id}';

/** The workspace's billing page, or `null` when the deployment has none. */
export const workspaceBillingUrl = (
  config: ClientConfig | null,
  workspaceId: string,
) =>
  config?.billing_url?.replaceAll(
    billingWorkspacePlaceholder,
    encodeURIComponent(workspaceId),
  ) ?? null;

export type ClientConfig = z.infer<typeof clientConfigSchema>;
export type FaroClientConfig = NonNullable<ClientConfig['faro']>;

export const clientConfigQueryKey = ['client-config'] as const;

export const fetchClientConfig = () =>
  request('/api/client-config', clientConfigSchema);

/** Settles to `null` when the lookup fails, which leaves today's defaults. */
export const loadClientConfig = (): Promise<ClientConfig | null> =>
  fetchClientConfig().catch(() => null);

/**
 * Keeps the settings for the page's lifetime. Without an observer the cache
 * would otherwise drop them after a few minutes.
 */
export const seedClientConfig = (
  queryClient: QueryClient,
  config: ClientConfig,
) => {
  queryClient.setQueryDefaults(clientConfigQueryKey, { gcTime: Infinity });
  queryClient.setQueryData(clientConfigQueryKey, config);
};

/**
 * Seeded before the app renders, so this reads from the cache there. A failed
 * lookup is cached as `null`: each component that mounts would otherwise ask
 * again and report the settings as pending once more.
 */
export const useClientConfig = () => {
  const query = useQuery({
    queryKey: clientConfigQueryKey,
    queryFn: loadClientConfig,
    staleTime: Infinity,
  });
  return { config: query.data ?? null, pending: query.isPending };
};
