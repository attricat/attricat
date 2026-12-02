// @vitest-environment jsdom
import {
  createMemoryHistory,
  createRootRoute,
  createRoute,
  createRouter,
  RouterProvider,
} from '@tanstack/react-router';
import { act, render, screen } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import '../i18n';
import { NavigationProgress } from './NavigationProgress';

/** A router whose `/inbox` page loads until `finish` is called. */
const slowRouter = () => {
  let finish = () => {};
  const loaded = new Promise<void>((resolve) => (finish = resolve));
  const rootRoute = createRootRoute();
  const router = createRouter({
    history: createMemoryHistory({ initialEntries: ['/'] }),
    routeTree: rootRoute.addChildren([
      createRoute({
        getParentRoute: () => rootRoute,
        path: '/',
        component: () => <p>Home</p>,
      }),
      createRoute({
        getParentRoute: () => rootRoute,
        path: '/inbox',
        loader: () => loaded,
        component: () => <p>Slow</p>,
      }),
    ]),
  });
  return { router, finish };
};

describe('navigation progress', () => {
  it('shows while a slow page loads and hides when it opens', async () => {
    const { router, finish } = slowRouter();
    render(
      <>
        <NavigationProgress router={router} />
        <RouterProvider router={router} />
      </>,
    );
    await screen.findByText('Home');
    expect(screen.queryByRole('progressbar')).toBeNull();

    act(() => {
      void router.navigate({ to: '/inbox' });
    });
    expect(
      await screen.findByRole('progressbar', { name: 'Loading page' }),
    ).toBeTruthy();
    // The page being left stays until the new one is ready.
    expect(screen.getByText('Home')).toBeTruthy();

    await act(async () => finish());
    await screen.findByText('Slow');
    expect(screen.queryByRole('progressbar')).toBeNull();
  });

  it('stays hidden for navigations that finish at once', async () => {
    const { router } = slowRouter();
    render(
      <>
        <NavigationProgress router={router} />
        <RouterProvider router={router} />
      </>,
    );
    await screen.findByText('Home');
    await act(() => router.navigate({ to: '/', search: {} }));
    await act(() => new Promise((resolve) => setTimeout(resolve, 300)));
    expect(screen.queryByRole('progressbar')).toBeNull();
  });
});
