// @vitest-environment jsdom
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { act, render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import '../../i18n';
import { capabilities } from '../auth/capabilities';
import { getWorkspaceUsage } from './api';
import { usageStates } from './constants';
import type { MeterUsage, WorkspaceUsage } from './schemas';
import { UsageLimitBanner } from './UsageLimitBanner';

vi.mock(
  '@tanstack/react-router',
  async () => (await import('../../test/routerLinkMock')).routerLinkMock,
);
vi.mock('./api', () => ({ getWorkspaceUsage: vi.fn() }));
const session = vi.hoisted(() => ({
  capabilities: {} as Record<string, boolean>,
}));
vi.mock('../auth/queryOptions', () => ({
  sessionOptions: () => ({
    queryKey: ['session'],
    queryFn: () => Promise.resolve(session),
  }),
}));

const meter = (state: MeterUsage['state']): MeterUsage => ({
  used: 950,
  limit: 1000,
  allowed: 1100,
  state,
  exceeded_at: null,
  grace_ends_at: null,
});

const usage = (
  records: MeterUsage['state'],
  files: MeterUsage['state'],
): WorkspaceUsage => ({
  records: meter(records),
  files: meter(files),
  reconciled_at: null,
});

const renderBanner = (
  client = new QueryClient({ defaultOptions: { queries: { retry: false } } }),
) =>
  render(
    <QueryClientProvider client={client}>
      <UsageLimitBanner />
    </QueryClientProvider>,
  );

describe('UsageLimitBanner', () => {
  beforeEach(() => {
    window.sessionStorage.clear();
    vi.mocked(getWorkspaceUsage).mockReset();
    session.capabilities = { [capabilities.usageRead]: true };
  });

  it('does not ask for usage without the usage permission', async () => {
    session.capabilities = {};
    const client = new QueryClient({
      defaultOptions: { queries: { retry: false } },
    });
    renderBanner(client);
    await waitFor(() =>
      expect(client.getQueryState(['session'])?.status).toBe('success'),
    );
    // Let the banner render with the loaded session before asserting.
    await act(async () => {});
    expect(getWorkspaceUsage).not.toHaveBeenCalled();
    expect(screen.queryByRole('alert')).toBeNull();
  });

  it('stays hidden while usage is within its limits', async () => {
    vi.mocked(getWorkspaceUsage).mockResolvedValue(
      usage(usageStates.ok, usageStates.ok),
    );
    renderBanner();
    await waitFor(() => expect(getWorkspaceUsage).toHaveBeenCalled());
    expect(screen.queryByRole('alert')).toBeNull();
  });

  it('warns, most urgent first, links to usage and closes until it gets worse', async () => {
    vi.mocked(getWorkspaceUsage).mockResolvedValue(
      usage(usageStates.warning, usageStates.blocked),
    );
    const { unmount } = renderBanner();

    const alert = await screen.findByRole('alert');
    expect(alert.textContent).toMatch(
      /reached its file storage limit.*close to its record limit/,
    );
    expect(
      screen.getByRole('link', { name: 'View usage' }).getAttribute('href'),
    ).toBe('/manage/workspace/usage');

    await userEvent.click(
      screen.getByRole('button', { name: 'Close the usage notice' }),
    );
    expect(screen.queryByRole('alert')).toBeNull();
    unmount();

    renderBanner();
    await waitFor(() => expect(getWorkspaceUsage).toHaveBeenCalledTimes(2));
    expect(screen.queryByRole('alert')).toBeNull();
    unmount();

    vi.mocked(getWorkspaceUsage).mockResolvedValue(
      usage(usageStates.blocked, usageStates.blocked),
    );
    renderBanner();
    expect((await screen.findByRole('alert')).textContent).toMatch(
      /reached its record limit/,
    );
  });
});
