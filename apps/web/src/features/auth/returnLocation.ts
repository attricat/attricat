import { returnToStorageKey } from '../../app/storageKeys';
import { navigationRoutes, publicRoutes } from '../../components/navigation';
import { isWithinRoute } from '../../components/sideNavigationLayout';
import {
  readStored,
  storageAreas,
  writeStored,
} from '../../components/browserStorage';

/** Remembers the current location to return to after signing in. */
export const rememberReturnLocation = () =>
  writeStored(
    storageAreas.session,
    returnToStorageKey,
    `${window.location.pathname}${window.location.search}${window.location.hash}`,
  );

/**
 * Leaves for the identity provider. The server checks this address too, but it
 * comes from a provider's metadata and a `javascript:` URL would run here.
 */
export const leaveForProvider = (authorizationUrl: string) => {
  const { protocol } = new URL(authorizationUrl);
  if (protocol !== 'https:' && protocol !== 'http:')
    throw new Error('The identity provider address is not a web address.');
  window.location.assign(authorizationUrl);
};

/**
 * The remembered location, forgotten once read. Only same-origin paths are
 * returned, so a stored value cannot redirect elsewhere, and never the login
 * page itself, which would only lead on to the start page. The site's bare
 * address names no page either; with a search it is an Explorer view to keep.
 */
export const takeReturnLocation = () => {
  const returnTo = readStored(storageAreas.session, returnToStorageKey);
  writeStored(storageAreas.session, returnToStorageKey, null);
  if (!returnTo?.startsWith('/') || returnTo.startsWith('//')) return undefined;
  if (returnTo === navigationRoutes.explore) return undefined;
  const { pathname } = new URL(returnTo, window.location.origin);
  return isWithinRoute(pathname, publicRoutes.login) ? undefined : returnTo;
};
