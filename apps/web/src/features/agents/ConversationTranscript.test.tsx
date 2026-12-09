// @vitest-environment jsdom
import { render, screen } from '@testing-library/react';
import { beforeAll, describe, expect, it, vi } from 'vitest';
import '../../i18n';
import { ConversationTranscript } from './ConversationTranscript';
import type { AgentRun } from './schemas';

const failedRun = (code: string, message: string): AgentRun => ({
  id: '00000000-0000-4000-8000-000000000001',
  conversation_id: '00000000-0000-4000-8000-000000000002',
  origin: 'user',
  status: 'failed',
  provider_base_url: 'https://provider.example.com/v1/',
  model: 'model',
  started_at: null,
  finished_at: null,
  error_code: code,
  error_message: message,
  created_at: '2026-12-09T12:00:00Z',
});

const renderFailure = (run: AgentRun) =>
  render(
    <ConversationTranscript
      approvals={[]}
      isDecidingApproval={false}
      isLoadingMessages={false}
      isThinking={false}
      latestRun={run}
      messages={[]}
      onDecideApproval={vi.fn()}
    />,
  );

describe('ConversationTranscript', () => {
  // jsdom has no layout, and the transcript scrolls to its end.
  beforeAll(() => {
    Element.prototype.scrollIntoView = vi.fn();
  });

  it('explains a reply too long for one step', () => {
    renderFailure(
      failedRun(
        'provider_response_too_large',
        'provider response exceeded the tool call arguments limit',
      ),
    );
    expect(
      screen.getByText(/The model's reply was too long for one step/),
    ).toBeTruthy();
  });

  it('shows other failures by their code', () => {
    renderFailure(failedRun('tool_limit', 'tool-call round limit exceeded'));
    expect(
      screen.getByText('tool_limit: tool-call round limit exceeded'),
    ).toBeTruthy();
  });
});
