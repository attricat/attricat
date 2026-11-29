import type { ExtensionContribution } from './api';
import { extensionOutlets } from './constants';
import { outletContributions } from './outletContributions';
import { useExtensionRuntime } from './useExtensionRuntime';

export type ExtensionApp = ExtensionContribution & { route: string };

/**
 * The apps one extension contributes, from the same runtime as the apps
 * list, so an app is listed only when it can open for this person.
 */
export const useExtensionApps = (extensionId: string): ExtensionApp[] =>
  outletContributions(
    useExtensionRuntime().data,
    extensionOutlets.navigation,
    undefined,
  ).filter(
    (app): app is ExtensionApp =>
      app.extension_id === extensionId && Boolean(app.route),
  );
