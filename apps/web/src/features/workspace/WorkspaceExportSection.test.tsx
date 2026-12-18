// @vitest-environment jsdom
import { ThemeProvider } from '@mui/material/styles';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { cleanup, render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { makeTheme } from '../../app/theme';
import '../../i18n';
import { listWorkspaceExports, startWorkspaceExport } from './api';
import type { WorkspaceExport } from './schemas';
import { WorkspaceExportSection } from './WorkspaceExportSection';

vi.mock('./api', async (importOriginal) => ({
  ...(await importOriginal<typeof import('./api')>()),
  listWorkspaceExports: vi.fn(),
  startWorkspaceExport: vi.fn(),
}));

const exportOf = (overrides: Partial<WorkspaceExport>): WorkspaceExport => ({
  id: '00000000-0000-4000-8000-0000000000e1',
  status: 'ready',
  requested_by: 'member',
  requested_by_user_id: '00000000-0000-4000-8000-000000000201',
  records_total: 10,
  records_done: 10,
  files_total: 2,
  files_done: 2,
  bytes_written: 2048,
  byte_size: 2048,
  failure_code: null,
  created_at: '2026-12-18T09:00:00Z',
  started_at: '2026-12-18T09:00:01Z',
  completed_at: '2026-12-18T09:01:00Z',
  expires_at: '2026-12-25T09:01:00Z',
  ...overrides,
});

const renderSection = (canManage = true, mode: 'light' | 'dark' = 'light') =>
  render(
    <QueryClientProvider client={new QueryClient()}>
      <ThemeProvider theme={makeTheme(mode)}>
        <WorkspaceExportSection canManage={canManage} />
      </ThemeProvider>
    </QueryClientProvider>,
  );

describe('WorkspaceExportSection', () => {
  afterEach(() => {
    cleanup();
    vi.clearAllMocks();
  });

  it('offers a finished export for download', async () => {
    vi.mocked(listWorkspaceExports).mockResolvedValue([exportOf({})]);
    renderSection(true, 'dark');
    const download = await screen.findByRole('link', { name: 'Download' });
    expect(download.getAttribute('href')).toBe(
      '/api/workspace/exports/00000000-0000-4000-8000-0000000000e1/download',
    );
    expect(screen.getByText('Ready')).toBeTruthy();
    expect(
      (
        screen.getByRole('button', {
          name: 'Start export',
        }) as HTMLButtonElement
      ).disabled,
    ).toBe(false);
  });

  it('starts an export and shows its progress while it runs', async () => {
    vi.mocked(listWorkspaceExports)
      .mockResolvedValueOnce([])
      .mockResolvedValue([
        exportOf({
          status: 'running',
          records_done: 4,
          files_done: 0,
          byte_size: null,
          expires_at: null,
        }),
      ]);
    vi.mocked(startWorkspaceExport).mockResolvedValue(
      exportOf({ status: 'queued' }),
    );
    renderSection();
    const user = userEvent.setup();
    expect(await screen.findByText('No exports yet.')).toBeTruthy();
    await user.click(screen.getByRole('button', { name: 'Start export' }));
    expect(startWorkspaceExport).toHaveBeenCalledOnce();
    const progress = await screen.findByRole('progressbar');
    expect(Number(progress.getAttribute('aria-valuenow'))).toBeCloseTo(33.3, 0);
    expect(
      screen.getByText(
        /^Records: 4 of 10, files: 0 of 2, 2(\.0)?\s?KB written$/,
      ),
    ).toBeTruthy();
    const running = screen.getByRole('button', { name: 'Export running' });
    expect((running as HTMLButtonElement).disabled).toBe(true);
    expect(screen.queryByRole('link', { name: 'Download' })).toBeNull();
  });

  it('says when an export failed or expired', async () => {
    vi.mocked(listWorkspaceExports).mockResolvedValue([
      exportOf({
        id: '00000000-0000-4000-8000-0000000000e2',
        status: 'failed',
        failure_code: 'internal_error',
      }),
      exportOf({ status: 'expired', requested_by: 'operator' }),
    ]);
    renderSection();
    expect(
      await screen.findByText('This export failed. Start a new one.'),
    ).toBeTruthy();
    const expired = screen.getByText('Expired').closest('.MuiPaper-root');
    expect(
      within(expired as HTMLElement).getByText(
        'Started by the service operator',
      ),
    ).toBeTruthy();
    expect(screen.queryByRole('link', { name: 'Download' })).toBeNull();
  });

  it('adds why an export failed when its code says more', async () => {
    vi.mocked(listWorkspaceExports).mockResolvedValue([
      exportOf({
        status: 'failed',
        failure_code: 'workspace_deletion_in_progress',
      }),
    ]);
    renderSection();
    expect(
      await screen.findByText(
        'This export failed. Start a new one. This workspace is being deleted.',
      ),
    ).toBeTruthy();
  });

  it('refuses members who cannot manage the workspace', () => {
    renderSection(false);
    expect(
      screen.getByText('Only workspace owners can export the workspace.'),
    ).toBeTruthy();
    expect(listWorkspaceExports).not.toHaveBeenCalled();
  });
});
