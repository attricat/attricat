// @vitest-environment jsdom
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import {
  forwardRef,
  type ComponentPropsWithoutRef,
  type ElementType,
} from 'react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { ApiRequestError } from '../../api/request';
import '../../i18n';
import { currentSession } from '../auth/api';
import {
  listWorkflowRevisions,
  listWorkflowRuns,
  publishWorkflowRevision,
  replayWorkflowRun,
  runWorkflowNow,
} from './api';
import { workflowQueryKeys } from './queryKeys';
import { WorkflowDetailPage } from './WorkflowDetailPage';

vi.mock('@tanstack/react-router', () => ({
  Link: forwardRef<
    HTMLAnchorElement,
    ComponentPropsWithoutRef<'a'> & { params?: object; to: string }
  >(({ children, params, to, ...props }, ref) => {
    void params;
    return (
      <a {...props} href={to} ref={ref}>
        {children}
      </a>
    );
  }),
  // RouterButton renders the Button as a plain link to its route.
  createLink: (Component: ElementType) =>
    forwardRef<
      HTMLAnchorElement,
      ComponentPropsWithoutRef<'a'> & { params?: object; to: string }
    >(({ params, to, ...props }, ref) => {
      void params;
      return <Component {...props} component="a" href={to} ref={ref} />;
    }),
}));
vi.mock('../auth/api', () => ({ currentSession: vi.fn() }));
vi.mock('./api', () => ({
  disableWorkflow: vi.fn(),
  enableWorkflowRevision: vi.fn(),
  listWorkflowRevisions: vi.fn(),
  listWorkflowRuns: vi.fn(),
  publishWorkflowRevision: vi.fn(),
  replayWorkflowRun: vi.fn(),
  runWorkflowNow: vi.fn(),
}));

const manualRunRecordId = 'a9175ad1-e2b8-4eb8-9796-643f27f59fcf';

const workflow = {
  code: 'example-workflow',
  compiled_plan: {},
  created_at: '2026-01-01T00:00:00Z',
  definition: 'format_version = 1',
  definition_hash: 'a'.repeat(64),
  enabled_version: null,
  id: '223e4567-e89b-12d3-a456-426614174000',
  manual_enabled: false,
  name: 'Example workflow',
  published_at: null,
  status: 'draft' as const,
  version: 1,
};

const run = {
  attempts: 5,
  cancelled_at: null,
  causal_depth: 0,
  completed_at: null,
  created_at: '2026-01-01T00:00:00Z',
  failed_at: '2026-01-01T00:00:00Z',
  id: '123e4567-e89b-12d3-a456-426614174000',
  last_error: 'A safe error',
  root_trigger_event_id: '423e4567-e89b-12d3-a456-426614174000',
  source: 'event' as const,
  status: 'dead_letter' as const,
  trigger_event_id: '323e4567-e89b-12d3-a456-426614174000',
  trigger_sequence: 4,
  workflow_id: workflow.id,
  workflow_version: 1,
};

const renderPage = () => {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  render(
    <QueryClientProvider client={client}>
      <WorkflowDetailPage workflowId={workflow.id} />
    </QueryClientProvider>,
  );
  return client;
};

describe('WorkflowDetailPage', () => {
  afterEach(() => vi.clearAllMocks());

  it('keeps lifecycle controls unavailable to read-only users and associates tabs with panels', async () => {
    vi.mocked(currentSession).mockResolvedValue({
      capabilities: { workflows_manage: false, workflows_read: true },
    } as Awaited<ReturnType<typeof currentSession>>);
    vi.mocked(listWorkflowRevisions).mockResolvedValue([workflow]);
    vi.mocked(listWorkflowRuns).mockResolvedValue({
      next_cursor: null,
      items: [run],
    });

    renderPage();

    expect(
      await screen.findByText(
        'You have read-only workflow access. Management actions are unavailable.',
      ),
    ).toBeDefined();
    expect(screen.queryByRole('button', { name: 'New revision' })).toBeNull();
    const revisionsTab = screen.getByRole('tab', { name: 'Revision history' });
    expect(revisionsTab.getAttribute('aria-controls')).toBe(
      screen.getByRole('tabpanel').id,
    );
    expect(screen.getByRole('tabpanel').getAttribute('aria-labelledby')).toBe(
      revisionsTab.id,
    );
  });

  it('gives each mounted workflow its own tab and panel IDs', async () => {
    vi.mocked(currentSession).mockResolvedValue({
      capabilities: { workflows_manage: false, workflows_read: true },
    } as Awaited<ReturnType<typeof currentSession>>);
    vi.mocked(listWorkflowRevisions).mockResolvedValue([workflow]);
    vi.mocked(listWorkflowRuns).mockResolvedValue({
      next_cursor: null,
      items: [],
    });
    const client = new QueryClient({
      defaultOptions: { queries: { retry: false } },
    });
    render(
      <QueryClientProvider client={client}>
        <WorkflowDetailPage workflowId={workflow.id} />
        <WorkflowDetailPage workflowId={workflow.id} />
      </QueryClientProvider>,
    );
    const tabs = await screen.findAllByRole('tab', {
      name: 'Revision history',
    });
    const panels = screen.getAllByRole('tabpanel');
    expect(tabs[0].id).not.toBe(tabs[1].id);
    expect(panels[0].id).not.toBe(panels[1].id);
    tabs.forEach((tab, index) => {
      expect(tab.getAttribute('aria-controls')).toBe(panels[index].id);
      expect(panels[index].getAttribute('aria-labelledby')).toBe(tab.id);
    });
  });

  it('locks the manual record ID and submits a snapshot of the requested run', async () => {
    vi.mocked(currentSession).mockResolvedValue({
      capabilities: { workflows_manage: true, workflows_read: true },
    } as Awaited<ReturnType<typeof currentSession>>);
    vi.mocked(listWorkflowRevisions).mockResolvedValue([
      {
        ...workflow,
        status: 'published',
        enabled_version: 1,
        manual_enabled: true,
      },
    ]);
    vi.mocked(listWorkflowRuns).mockResolvedValue({
      next_cursor: null,
      items: [],
    });
    vi.mocked(runWorkflowNow).mockImplementation(() => new Promise(() => {}));
    renderPage();
    const user = userEvent.setup();
    const recordId = await screen.findByRole('textbox', {
      name: 'Manual run record ID',
    });
    await user.type(recordId, `  ${manualRunRecordId}  `);
    await user.click(screen.getByRole('button', { name: 'Run now' }));
    expect(runWorkflowNow).toHaveBeenCalledWith(
      workflow.id,
      manualRunRecordId,
      expect.any(String),
    );
    expect((recordId as HTMLInputElement).disabled).toBe(true);
    expect(
      (screen.getByRole('button', { name: 'Run now' }) as HTMLButtonElement)
        .disabled,
    ).toBe(true);
  });

  it('keeps the live revision usable while a newer draft exists', async () => {
    vi.mocked(currentSession).mockResolvedValue({
      capabilities: { workflows_manage: true, workflows_read: true },
    } as Awaited<ReturnType<typeof currentSession>>);
    vi.mocked(listWorkflowRevisions).mockResolvedValue([
      { ...workflow, version: 3, enabled_version: 2 },
      {
        ...workflow,
        status: 'published',
        version: 2,
        enabled_version: 2,
        manual_enabled: true,
      },
    ]);
    vi.mocked(listWorkflowRuns).mockResolvedValue({
      next_cursor: null,
      items: [],
    });
    renderPage();
    expect(await screen.findByRole('button', { name: 'Run now' })).toBeTruthy();
    expect(screen.queryByRole('button', { name: /^Enable/ })).toBeNull();
  });

  it('can enable the latest published revision behind a draft', async () => {
    vi.mocked(currentSession).mockResolvedValue({
      capabilities: { workflows_manage: true, workflows_read: true },
    } as Awaited<ReturnType<typeof currentSession>>);
    vi.mocked(listWorkflowRevisions).mockResolvedValue([
      { ...workflow, version: 3 },
      { ...workflow, status: 'published', version: 2 },
    ]);
    vi.mocked(listWorkflowRuns).mockResolvedValue({
      next_cursor: null,
      items: [],
    });
    renderPage();
    expect(
      await screen.findByRole('button', { name: 'Enable revision 2' }),
    ).toBeTruthy();
  });

  it('refreshes run diagnostics until a run finishes', async () => {
    vi.mocked(currentSession).mockResolvedValue({
      capabilities: { workflows_read: true },
    } as Awaited<ReturnType<typeof currentSession>>);
    vi.mocked(listWorkflowRevisions).mockResolvedValue([workflow]);
    vi.mocked(listWorkflowRuns)
      .mockResolvedValueOnce({
        next_cursor: null,
        items: [{ ...run, attempts: 0, failed_at: null, status: 'pending' }],
      })
      .mockResolvedValue({
        next_cursor: null,
        items: [
          {
            ...run,
            attempts: 1,
            completed_at: '2026-01-01T00:00:01Z',
            failed_at: null,
            status: 'completed',
          },
        ],
      });
    renderPage();
    const user = userEvent.setup();
    await user.click(
      await screen.findByRole('tab', { name: 'Run diagnostics' }),
    );
    expect(await screen.findByText('Pending')).toBeTruthy();
    expect(
      await screen.findByText('Completed', {}, { timeout: 3_000 }),
    ).toBeTruthy();
    expect(screen.queryByText('Pending')).toBeNull();
  });

  it('names the record when a manual run cannot find it', async () => {
    vi.mocked(currentSession).mockResolvedValue({
      capabilities: { workflows_manage: true, workflows_read: true },
    } as Awaited<ReturnType<typeof currentSession>>);
    vi.mocked(listWorkflowRevisions).mockResolvedValue([
      {
        ...workflow,
        status: 'published',
        enabled_version: 1,
        manual_enabled: true,
      },
    ]);
    vi.mocked(listWorkflowRuns).mockResolvedValue({
      next_cursor: null,
      items: [],
    });
    vi.mocked(runWorkflowNow).mockRejectedValue(
      new ApiRequestError(404, 'record not found', 'not_found'),
    );
    renderPage();
    const user = userEvent.setup();
    await user.type(
      await screen.findByRole('textbox', { name: 'Manual run record ID' }),
      manualRunRecordId,
    );
    await user.click(screen.getByRole('button', { name: 'Run now' }));
    expect(
      await screen.findByText("No record has this ID, or you can't access it."),
    ).toBeTruthy();
    expect(
      screen.queryByText("It doesn't exist, or you can't access it."),
    ).toBeNull();
  });

  it('explains a mistyped manual record ID instead of sending it', async () => {
    vi.mocked(currentSession).mockResolvedValue({
      capabilities: { workflows_manage: true, workflows_read: true },
    } as Awaited<ReturnType<typeof currentSession>>);
    vi.mocked(listWorkflowRevisions).mockResolvedValue([
      {
        ...workflow,
        status: 'published',
        enabled_version: 1,
        manual_enabled: true,
      },
    ]);
    vi.mocked(listWorkflowRuns).mockResolvedValue({
      next_cursor: null,
      items: [],
    });
    renderPage();
    const user = userEvent.setup();
    const recordId = await screen.findByRole('textbox', {
      name: 'Manual run record ID',
    });
    await user.type(recordId, 'abc');
    await user.click(screen.getByRole('button', { name: 'Run now' }));
    expect(runWorkflowNow).not.toHaveBeenCalled();
    expect(screen.getByText('Enter a valid record ID.')).toBeTruthy();
    await user.type(recordId, 'd');
    expect(screen.queryByText('Enter a valid record ID.')).toBeNull();
  });

  it('stays open when refreshing its revisions fails', async () => {
    vi.mocked(currentSession).mockResolvedValue({
      capabilities: { workflows_manage: true, workflows_read: true },
    } as Awaited<ReturnType<typeof currentSession>>);
    vi.mocked(listWorkflowRevisions)
      .mockResolvedValueOnce([workflow])
      .mockRejectedValue(new Error('Connection lost'));
    vi.mocked(listWorkflowRuns).mockResolvedValue({
      next_cursor: null,
      items: [run],
    });
    const client = renderPage();
    await screen.findByRole('heading', { name: 'Example workflow' });
    await client.invalidateQueries({ queryKey: workflowQueryKeys.all() });
    expect(await screen.findByText('Connection lost')).toBeTruthy();
    expect(
      screen.getByRole('heading', { name: 'Example workflow' }),
    ).toBeTruthy();
  });

  it('invalidates lifecycle and replay diagnostics after management actions', async () => {
    vi.mocked(currentSession).mockResolvedValue({
      capabilities: { workflows_manage: true, workflows_read: true },
    } as Awaited<ReturnType<typeof currentSession>>);
    vi.mocked(listWorkflowRevisions).mockResolvedValue([workflow]);
    vi.mocked(listWorkflowRuns).mockResolvedValue({
      next_cursor: null,
      items: [run],
    });
    vi.mocked(publishWorkflowRevision).mockResolvedValue(workflow);
    vi.mocked(replayWorkflowRun).mockResolvedValue();
    const client = renderPage();
    const invalidateQueries = vi.spyOn(client, 'invalidateQueries');
    const user = userEvent.setup();

    await user.click(await screen.findByRole('button', { name: 'Publish' }));
    expect(publishWorkflowRevision).toHaveBeenCalledWith(workflow.id, 1);
    // The root key covers the workflow's revisions and runs.
    expect(invalidateQueries).toHaveBeenCalledWith({
      queryKey: workflowQueryKeys.all(),
    });

    await user.click(screen.getByRole('tab', { name: 'Run diagnostics' }));
    const replay = await screen.findByRole('button', { name: /Replay/ });
    expect(
      within(replay.closest('tr') as HTMLElement).getByText('Event'),
    ).toBeTruthy();
    await user.click(replay);
    expect(replayWorkflowRun).toHaveBeenCalledWith(run.id);
    // The root key covers the workflow's revisions and runs.
    expect(invalidateQueries).toHaveBeenCalledWith({
      queryKey: workflowQueryKeys.all(),
    });
  });
});
