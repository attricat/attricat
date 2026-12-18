import { useQuery } from '@tanstack/react-query';
import { capabilities } from '../auth/capabilities';
import { useCan } from '../auth/useCan';
import { extensionAllowlistOptions } from './queryOptions';

/**
 * The extension IDs the deployment operator lets this workspace use: `null`
 * when it sets no allowlist, `undefined` until it loads or for someone who
 * cannot manage extensions.
 */
export const useExtensionAllowlist = (): string[] | null | undefined => {
  const canManage = useCan(capabilities.extensionsManage);
  const { data } = useQuery({
    ...extensionAllowlistOptions(),
    enabled: canManage,
  });
  return data?.extension_ids;
};

/** Whether the allowlist, as the hook above returns it, keeps an extension out. */
export const extensionNotAllowed = (
  allowlist: string[] | null | undefined,
  extensionId: string,
) => Array.isArray(allowlist) && !allowlist.includes(extensionId);
