// @vitest-environment jsdom
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { render, screen, within } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import '../../i18n';
import { getWorkspaceUsage } from './api';
import { usageStates } from './constants';
import type { MeterUsage, WorkspaceUsage } from './schemas';
import { WorkspaceUsageSection } from './WorkspaceUsageSection';

vi.mock('./api', () => ({ getWorkspaceUsage: vi.fn() }));

const unlimited: MeterUsage = {
  used: 0,
  limit: null,
  allowed: null,
  state: usageStates.ok,
  exceeded_at: null,
  grace_ends_at: null,
};

const usage = (records: Partial<MeterUsage>, files: Partial<MeterUsage>) =>
  ({
    records: { ...unlimited, ...records },
    files: { ...unlimited, ...files },
    reconciled_at: '2026-12-01T00:00:00Z',
  }) satisfies WorkspaceUsage;

const renderSection = () =>
  render(
    <QueryClientProvider
      client={
        new QueryClient({ defaultOptions: { queries: { retry: false } } })
      }
    >
      <WorkspaceUsageSection />
    </QueryClientProvider>,
  );

const section = async (name: string) =>
  within(await screen.findByRole('region', { name }));

describe('WorkspaceUsageSection', () => {
  beforeEach(() => vi.mocked(getWorkspaceUsage).mockReset());

  it('shows usage without a limit as unrestricted', async () => {
    vi.mocked(getWorkspaceUsage).mockResolvedValue(
      usage({ used: 1234 }, { used: 2048 }),
    );
    renderSection();

    const records = await section('Records');
    expect(records.getByText('No limit')).toBeTruthy();
    expect(records.getByText('1,234 in use')).toBeTruthy();
    expect(records.queryByRole('progressbar')).toBeNull();
    expect((await section('Files')).getByText('2.0 KB in use')).toBeTruthy();
  });

  it('shows records against their limit, the grace period and the block', async () => {
    vi.mocked(getWorkspaceUsage).mockResolvedValue(
      usage(
        {
          used: 1100,
          limit: 1000,
          allowed: 1100,
          state: usageStates.blocked,
          exceeded_at: '2026-11-01T00:00:00Z',
          grace_ends_at: '2026-12-01T00:00:00Z',
        },
        { used: 900, limit: 1000, allowed: 1100, state: usageStates.warning },
      ),
    );
    renderSection();

    const records = await section('Records');
    expect(records.getByText('Limit reached')).toBeTruthy();
    expect(records.getByText('1,100 of 1,000 in use')).toBeTruthy();
    expect(
      records
        .getByRole('progressbar', { name: 'Records used of the limit' })
        .getAttribute('aria-valuenow'),
    ).toBe('100');
    expect(records.getByText(/No more records can be created/)).toBeTruthy();
    expect(records.getByText('Allowed during the grace period')).toBeTruthy();
    expect(records.getByText('Grace period ends')).toBeTruthy();

    const files = await section('Files');
    expect(files.getByText('Near the limit')).toBeTruthy();
    expect(
      files
        .getByRole('progressbar', { name: 'File storage used of the limit' })
        .getAttribute('aria-valuenow'),
    ).toBe('90');
  });
});
