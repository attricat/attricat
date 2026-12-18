import {
  MutationCache,
  QueryCache,
  QueryClient,
  QueryClientProvider,
} from '@tanstack/react-query';
import { createRoot } from 'react-dom/client';
import { retryUnlessRefused } from './api/queryRetries';
import { AppProviders } from './app/AppProviders';
import { toast } from './components/toast';
import i18n, { applyInstallationLanguage, i18nReady } from './i18n';
import { loadClientConfig, seedClientConfig } from './app/clientConfig';
import { preventPageZoom } from './app/preventPageZoom';
import { router } from './app/router';
import { sessionOptions } from './features/auth/queryOptions';
import { authQueryKeys } from './features/auth/queryKeys';
import {
  checkSessionWhenSuspended,
  signOutWhenUnauthenticated,
} from './features/auth/sessionExpiry';
import { contextQueryKeys } from './features/contexts/queryKeys';
import { recordQueryKeys } from './features/records/queryKeys';
import { reusableAttributeQueryKeys } from './features/reusable-attributes/queryKeys';

preventPageZoom(document);

const queryClient: QueryClient = new QueryClient({
  defaultOptions: { queries: { retry: retryUnlessRefused } },
  queryCache: new QueryCache({
    onError: (error) => {
      signOutWhenUnauthenticated(queryClient)(error);
      checkSessionWhenSuspended(queryClient)(error);
    },
  }),
  mutationCache: new MutationCache({
    onError: (error) => {
      signOutWhenUnauthenticated(queryClient)(error);
      checkSessionWhenSuspended(queryClient)(error);
    },
    onSuccess: (_, __, ___, mutation) => {
      if (mutation.options.meta?.toast === false) return;
      toast.success(i18n.t('common.actionCompleted'));
    },
  }),
});

// Reads that many views mount at once, such as the Explorer and its record
// panel, would otherwise be fetched again by every component that mounts
// them. Changes made in the app invalidate them; changes made elsewhere show
// when the window regains focus.
for (const queryKey of [
  authQueryKeys.session(),
  contextQueryKeys.all(),
  recordQueryKeys.blueprints(),
  recordQueryKeys.blueprintsByCode(),
  reusableAttributeQueryKeys.root(),
  reusableAttributeQueryKeys.groups(),
])
  queryClient.setQueryDefaults(queryKey, {
    staleTime: Infinity,
    refetchOnWindowFocus: 'always',
  });

declare module '@tanstack/react-router' {
  interface Register {
    router: typeof router;
  }
}

// Asked for alongside the settings below, so the first page drawn already
// knows who is signed in. The layout asks again if this fails.
void queryClient.prefetchQuery(sessionOptions());

// Do not render untranslated keys while the selected locale chunk loads, or
// in the browser's language before the installation default replaces it.
void Promise.all([i18nReady, loadClientConfig()]).then(async ([, config]) => {
  if (config) {
    seedClientConfig(queryClient, config);
    await applyInstallationLanguage(config.default_language);
  }
  // Loaded only where an operator set up Faro, and never in the way of the
  // app: a collector that fails to load leaves the app as it was.
  const faro = config?.faro;
  if (faro)
    void import('./app/faro')
      .then(({ startFaro }) =>
        startFaro(faro, {
          subscribe: (event, listener) => router.subscribe(event, listener),
          currentRoute: () => router.state.matches.at(-1)?.routeId,
        }),
      )
      .catch(() => undefined);
  // The first page's code and data load before React replaces the boot
  // screen in index.html: until then the router has nothing to render, so the
  // page would stay blank while its chunk downloads.
  await router.load().catch(console.error);
  createRoot(document.getElementById('root')!).render(
    <QueryClientProvider client={queryClient}>
      <AppProviders />
    </QueryClientProvider>,
  );
});
