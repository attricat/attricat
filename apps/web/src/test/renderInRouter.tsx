import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import {
  createMemoryHistory,
  createRootRoute,
  createRouter,
  RouterProvider,
} from '@tanstack/react-router';
import { render } from '@testing-library/react';
import type { ReactNode } from 'react';

/**
 * Renders `component` as the only route of an in-memory router, with a
 * query client that does not retry, for components that render router links.
 */
export const renderInRouter = (component: () => ReactNode) => {
  const router = createRouter({
    history: createMemoryHistory(),
    routeTree: createRootRoute({ component }),
  });
  return render(
    <QueryClientProvider
      client={
        new QueryClient({ defaultOptions: { queries: { retry: false } } })
      }
    >
      <RouterProvider router={router as never} />
    </QueryClientProvider>,
  );
};
