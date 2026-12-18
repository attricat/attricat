import type { TFunction } from 'i18next';
import { lexiconText } from '../lexicon/lexicon';
import { fullUsagePercent, usageMeters } from '../usage/constants';
import { formatUsageAmount } from '../usage/usageDisplay';
import { notificationKinds, tokenBudgetReachedPercent } from './constants';
import type { Notification } from './schemas';

const dataText = (notification: Notification, key: string) => {
  const value = notification.data[key];
  return typeof value === 'string' && value.trim() ? value : undefined;
};

/** Usage that reached a warning threshold or the limit itself. */
const usageLimitMessage = (t: TFunction, notification: Notification) => {
  const { meter, percent, used, limit } = notification.data;
  if (
    (meter !== usageMeters.records && meter !== usageMeters.files) ||
    typeof percent !== 'number' ||
    typeof used !== 'number' ||
    typeof limit !== 'number'
  )
    return notification.title;
  const prefix = meter === usageMeters.records ? 'usageRecords' : 'usageFiles';
  const reached = percent >= fullUsagePercent;
  return t(`inbox.messages.${prefix}${reached ? 'Reached' : 'Warning'}`, {
    limit: formatUsageAmount(meter, limit),
    percent,
    used: formatUsageAmount(meter, used),
  });
};

/**
 * The translated one-line message of a notification. `recordLabel` is the
 * subject record's current label when the reader may see it; otherwise the
 * record is named by its blueprint. Unknown kinds fall back to the title the
 * server stored.
 */
export const notificationMessage = (
  t: TFunction,
  notification: Notification,
  recordLabel?: string,
): string => {
  const actor =
    notification.actor_display_name ||
    notification.actor_email ||
    t('inbox.automation');
  const blueprint = dataText(notification, 'blueprint_name');
  const record = recordLabel
    ? t('inbox.namedRecord', { label: recordLabel })
    : blueprint
      ? t('inbox.blueprintRecord', { blueprint: lexiconText(blueprint) })
      : t('inbox.record');
  const team = dataText(notification, 'team_name');
  const conversation =
    dataText(notification, 'conversation_title') ??
    t('agents.untitledConversation');
  switch (notification.kind) {
    case notificationKinds.recordAssigned:
      return team
        ? t('inbox.messages.teamAssigned', { actor, record, team })
        : t('inbox.messages.assigned', { actor, record });
    case notificationKinds.recordCommented:
      return t('inbox.messages.commented', { actor, record });
    case notificationKinds.recordMentioned:
      return t('inbox.messages.mentioned', { actor, record });
    case notificationKinds.agentApprovalRequired:
      return t('inbox.messages.approvalRequired', { conversation });
    case notificationKinds.agentRunCompleted:
      return t('inbox.messages.runCompleted', { conversation });
    case notificationKinds.agentRunFailed:
      return t('inbox.messages.runFailed', { conversation });
    case notificationKinds.agentTokenBudget: {
      const percent = notification.data.threshold_percent;
      if (typeof percent !== 'number') return notification.title;
      return percent >= tokenBudgetReachedPercent
        ? t('inbox.messages.tokenBudgetReached')
        : t('inbox.messages.tokenBudgetWarning', { percent });
    }
    case notificationKinds.teamMemberAdded:
      return team
        ? t('inbox.messages.teamMemberAdded', { actor, team })
        : notification.title;
    case notificationKinds.invitationAccepted:
      return t('inbox.messages.invitationAccepted', { actor });
    case notificationKinds.ruleNotApplicable: {
      const rule = dataText(notification, 'rule_name');
      const version = notification.data.blueprint_version;
      return rule && blueprint && typeof version === 'number'
        ? t('inbox.messages.ruleNotApplicable', {
            actor,
            blueprint: lexiconText(blueprint),
            rule,
            version,
          })
        : notification.title;
    }
    case notificationKinds.workspaceUsageLimit:
      return usageLimitMessage(t, notification);
    default:
      return notification.title;
  }
};
