import { describe, expect, it } from 'vitest';
import i18n from '../../i18n';
import { notificationMessage } from './notificationMessage';
import type { Notification } from './schemas';

const notification = (overrides: Partial<Notification>): Notification => ({
  id: '00000000-0000-4000-8000-000000000001',
  kind: 'record.assigned',
  title: 'Ada assigned you to a Task record',
  body: null,
  actor_user_id: '00000000-0000-4000-8000-000000000002',
  actor_display_name: 'Ada',
  actor_email: 'ada@example.test',
  subject: { kind: 'record', id: '00000000-0000-4000-8000-000000000003' },
  data: { blueprint_name: 'Task' },
  read: false,
  read_at: null,
  created_at: '2026-10-08T10:00:00Z',
  ...overrides,
});

describe('notificationMessage', () => {
  const t = i18n.getFixedT('en');

  it('names a readable record by label and otherwise by blueprint', () => {
    expect(notificationMessage(t, notification({}), 'Quarterly review')).toBe(
      'Ada assigned you to “Quarterly review”',
    );
    expect(notificationMessage(t, notification({}))).toBe(
      'Ada assigned you to a Task record',
    );
    expect(
      notificationMessage(
        t,
        notification({ data: { blueprint_name: 'Task', team_name: 'QA' } }),
      ),
    ).toBe('Ada assigned your team QA to a Task record');
  });

  it('words a token budget warning by the share it reached', () => {
    const budget = (data: Notification['data']) =>
      notificationMessage(
        t,
        notification({
          kind: 'agent.token_budget',
          title: 'Stored title',
          actor_user_id: null,
          actor_display_name: null,
          actor_email: null,
          subject: null,
          data,
        }),
      );
    expect(budget({ threshold_percent: 80 })).toBe(
      'The workspace used 80% of its agent token budget for this month',
    );
    expect(budget({ threshold_percent: 100 })).toBe(
      'The workspace used its agent token budget for this month. New agent requests wait until next month',
    );
    expect(budget({})).toBe('Stored title');
  });

  it('translates each known kind and falls back to the stored title', async () => {
    expect(
      notificationMessage(
        t,
        notification({
          kind: 'agent.approval_required',
          actor_display_name: null,
          actor_email: null,
          data: { conversation_title: 'Prices' },
        }),
      ),
    ).toBe('The agent is waiting for your approval in “Prices”');
    expect(
      notificationMessage(
        t,
        notification({
          kind: 'team.member_added',
          actor_display_name: null,
          data: { team_name: 'QA' },
        }),
      ),
    ).toBe('ada@example.test added you to the team QA');
    expect(
      notificationMessage(
        t,
        notification({ kind: 'extension.custom', title: 'Export ready' }),
      ),
    ).toBe('Export ready');
    expect(
      notificationMessage(t, notification({ kind: 'record.mentioned' })),
    ).toBe('Ada mentioned you in a comment on a Task record');
    await i18n.changeLanguage('pl');
    expect(
      notificationMessage(
        i18n.t,
        notification({ kind: 'record.commented' }),
        'Przegląd',
      ),
    ).toBe('Nowy komentarz do „Przegląd” (od: Ada)');
    await i18n.changeLanguage('en');
  });
});
