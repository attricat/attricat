// @vitest-environment jsdom
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import '../../i18n';
import { getAgentUsage, type AgentUsage } from './api';
import { recentUsageMonths } from './agentUsageMonths';
import { WorkspaceAgentUsage } from './WorkspaceAgentUsage';

vi.mock('./api', () => ({ getAgentUsage: vi.fn() }));

const counts = {
  runs: 3,
  model_calls: 7,
  failed_model_calls: 1,
  input_tokens: 12_000,
  output_tokens: 800,
  tool_calls: 4,
};

const usage = (overrides: Partial<AgentUsage> = {}): AgentUsage => ({
  month: '2026-12',
  budget_tokens: null,
  used_tokens: 12_800,
  totals: counts,
  models: [{ model: 'gpt-test', ...counts }],
  users: [
    {
      user_id: '00000000-0000-4000-8000-000000000001',
      display_name: 'Ada Lovelace',
      email: 'ada@example.test',
      ...counts,
    },
  ],
  ...overrides,
});

const renderUsage = () =>
  render(
    <QueryClientProvider
      client={
        new QueryClient({ defaultOptions: { queries: { retry: false } } })
      }
    >
      <WorkspaceAgentUsage />
    </QueryClientProvider>,
  );

beforeEach(() => {
  vi.clearAllMocks();
});

describe('workspace agent usage', () => {
  it('shows the month by member and model without a budget', async () => {
    vi.mocked(getAgentUsage).mockResolvedValue(usage());
    renderUsage();
    const byMember = await screen.findByRole('table', { name: 'By member' });
    expect(within(byMember).getByText('Ada Lovelace')).toBeTruthy();
    expect(within(byMember).getByText('12,000')).toBeTruthy();
    const byModel = screen.getByRole('table', { name: 'By model' });
    expect(within(byModel).getByText('gpt-test')).toBeTruthy();
    expect(screen.getByText('12,800')).toBeTruthy();
    expect(screen.getByText('(1 failed)')).toBeTruthy();
    expect(
      screen.getByText('No monthly token budget applies to this workspace.'),
    ).toBeTruthy();
    expect(getAgentUsage).toHaveBeenCalledWith(recentUsageMonths(1)[0]);
  });

  it('warns when the budget is used up and reads another month', async () => {
    vi.mocked(getAgentUsage).mockResolvedValue(
      usage({ budget_tokens: 10_000 }),
    );
    renderUsage();
    expect(
      await screen.findByText('12,800 of 10,000 tokens used this month'),
    ).toBeTruthy();
    expect(
      screen.getByRole('progressbar', { name: 'Monthly token budget' }),
    ).toBeTruthy();
    expect(screen.getByRole('alert').textContent).toContain(
      'The monthly token budget is used up.',
    );
    vi.mocked(getAgentUsage).mockResolvedValue(
      usage({ totals: { ...counts, runs: 0, model_calls: 0 }, used_tokens: 0 }),
    );
    await userEvent.click(screen.getByRole('combobox', { name: 'Month' }));
    const previous = recentUsageMonths(2)[1];
    await userEvent.click((await screen.findAllByRole('option'))[1]);
    expect(getAgentUsage).toHaveBeenLastCalledWith(previous);
    expect(
      await screen.findByText('The agent was not used in this month.'),
    ).toBeTruthy();
    // The budget applies to this month only.
    expect(screen.queryByRole('progressbar')).toBeNull();
  });
});
