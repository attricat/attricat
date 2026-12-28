import { lazy, type ComponentType, type LazyExoticComponent } from 'react';

/** Marks, per failure and tab, that the page was already reloaded for it. */
const reloadedStoragePrefix = 'attricat.lazyComponentReload:';

/**
 * Reloads the page the first time a chunk fails, and waits for that. A failure
 * that outlasts the reload is thrown to the nearest error boundary.
 */
const reloadOnce = (error: unknown) => {
  const key = `${reloadedStoragePrefix}${String(error)}`;
  try {
    if (sessionStorage.getItem(key)) throw error;
    sessionStorage.setItem(key, 'true');
  } catch {
    // Without storage, nothing would stop a second reload.
    throw error;
  }
  window.location.reload();
  return new Promise<never>(() => {});
};

/**
 * A component loaded the first time it renders, by the name its module exports
 * it under: `lazyComponent(() => import('./Board'), 'Board')`. Render it inside
 * `Suspense`; `preload` starts loading it earlier.
 *
 * Use it instead of React's `lazy`. A deployment replaces the chunks that a tab
 * opened earlier still names, and `lazy` remembers that failure for good. This
 * reloads the page onto the new version instead, as the router does for routes.
 */
export const lazyComponent = <
  Name extends string,
  // The props of a component are only known to its caller.
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  Component extends ComponentType<any>,
>(
  load: () => Promise<Record<Name, Component>>,
  name: Name,
): LazyExoticComponent<Component> & { preload: () => void } => {
  let loading: Promise<{ default: Component }> | undefined;
  const loadOnce = () =>
    (loading ??= load().then(
      (module) => ({ default: module[name] }),
      (error: unknown) => {
        // A failed preload does not keep the component from loading later.
        loading = undefined;
        throw error;
      },
    ));
  return Object.assign(
    lazy(() => loadOnce().catch(reloadOnce)),
    { preload: () => void loadOnce().catch(() => undefined) },
  );
};
