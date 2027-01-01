// @vitest-environment jsdom
import { CatchBoundary } from '@tanstack/react-router';
import { render, screen, waitFor } from '@testing-library/react';
import { Suspense } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { lazyComponent } from './lazyComponent';

const reload = vi.fn();

beforeEach(() => {
  sessionStorage.clear();
  vi.stubGlobal('location', { ...window.location, reload });
});
afterEach(() => vi.unstubAllGlobals());

describe('lazyComponent', () => {
  it('renders the named export once it has loaded', async () => {
    const Panel = lazyComponent(
      async () => ({ Panel: ({ name }: { name: string }) => <p>{name}</p> }),
      'Panel',
    );
    render(
      <Suspense fallback="Loading">
        <Panel name="Loaded panel" />
      </Suspense>,
    );
    expect(screen.getByText('Loading')).toBeTruthy();
    expect(await screen.findByText('Loaded panel')).toBeTruthy();
  });

  const missingChunk = () =>
    Promise.reject<{ Panel: () => null }>(
      new TypeError('Failed to fetch dynamically imported module: /old.js'),
    );

  it('reloads the page when a deployment replaced the chunk', async () => {
    const Panel = lazyComponent(missingChunk, 'Panel');
    render(
      <Suspense fallback="Loading">
        <Panel />
      </Suspense>,
    );
    await waitFor(() => expect(reload).toHaveBeenCalledOnce());
    expect(screen.getByText('Loading')).toBeTruthy();
  });

  it('reports a chunk that is still missing after the reload', async () => {
    const renderMissing = () => {
      const Panel = lazyComponent(missingChunk, 'Panel');
      return render(
        <CatchBoundary
          errorComponent={() => 'Failed'}
          getResetKey={() => 'panel'}
        >
          <Suspense fallback="Loading">
            <Panel />
          </Suspense>
        </CatchBoundary>,
      );
    };
    vi.spyOn(console, 'error').mockImplementation(() => {});
    const { unmount } = renderMissing();
    await waitFor(() => expect(reload).toHaveBeenCalledOnce());
    unmount();
    renderMissing();
    expect(await screen.findByText('Failed')).toBeTruthy();
    expect(reload).toHaveBeenCalledOnce();
  });

  it('does not reload for a failed preload, and loads later', async () => {
    const load = vi
      .fn<() => Promise<{ Panel: () => string }>>()
      .mockRejectedValueOnce(new TypeError('offline'))
      .mockResolvedValue({ Panel: () => 'Loaded panel' });
    const Panel = lazyComponent(load, 'Panel');
    Panel.preload();
    await waitFor(() => expect(load).toHaveBeenCalledOnce());
    await Promise.resolve();
    render(
      <Suspense fallback="Loading">
        <Panel />
      </Suspense>,
    );
    expect(await screen.findByText('Loaded panel')).toBeTruthy();
    expect(reload).not.toHaveBeenCalled();
  });
});
