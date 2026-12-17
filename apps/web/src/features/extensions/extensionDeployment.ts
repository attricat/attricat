import { useQueryClient } from '@tanstack/react-query';
import { useMemo } from 'react';
import {
  clientConfigQueryKey,
  type ClientConfig,
} from '../../app/clientConfig';

/** What every contribution may know of its deployment, without a capability. */
export type ExtensionDeployment = {
  /**
   * The web app's configured origin, such as `https://attricat.example.com`,
   * or `null` when the deployment has not set it. It is never the browser's
   * own address, which may be internal and useless in a printed link.
   */
  web_url: string | null;
};

/**
 * Reads the settings the app loaded before it rendered. They hold for the
 * page's lifetime, so this neither fetches nor subscribes.
 */
export const useExtensionDeployment = (): ExtensionDeployment => {
  const webUrl =
    useQueryClient().getQueryData<ClientConfig>(clientConfigQueryKey)
      ?.web_url ?? null;
  return useMemo(() => ({ web_url: webUrl }), [webUrl]);
};
