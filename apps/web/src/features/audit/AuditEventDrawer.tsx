import { Box, Drawer, Typography } from '@mui/material';
import { Trans, useTranslation } from 'react-i18next';
import { JsonBlock } from '../../components/JsonValue';
import { RouterButton } from '../../components/RouterLink';
import { ExtensionOutlet } from '../extensions/ExtensionOutlet';
import type { AuditEvent } from './api';
import { Timestamp } from '../../time/Timestamp';
import { UserLabel } from '../../components/UserLabel';
import { AuditActor } from './AuditActor';
import { auditDrawerWidth, auditEventTitleId } from './constants';
import {
  extensionOutlets,
  supportedOutletContextVersion,
} from '../extensions/constants';
import { personName } from '../../components/personName';
import { agentRoutes } from '../agents/constants';

const Detail = ({ label, value }: { label: string; value: unknown }) => (
  <Box>
    <Typography
      color="textSecondary"
      sx={{ display: 'block', mb: 0.5 }}
      variant="caption"
    >
      {label}
    </Typography>
    {typeof value === 'string' ? (
      <Typography
        component="pre"
        sx={{ m: 0, overflowWrap: 'anywhere', whiteSpace: 'pre-wrap' }}
        variant="body2"
      >
        {value}
      </Typography>
    ) : (
      <JsonBlock value={value} />
    )}
  </Box>
);

export const AuditEventDrawer = ({
  event,
  onClose,
  systemLabel,
}: {
  event?: AuditEvent;
  onClose: () => void;
  systemLabel: string;
}) => {
  const { t } = useTranslation();
  const titleId = event ? auditEventTitleId(event.id) : undefined;
  return (
    <Drawer
      anchor="right"
      onClose={onClose}
      open={Boolean(event)}
      // The temporary drawer is modal, so its panel is announced as a dialog.
      slotProps={{
        paper: {
          'aria-labelledby': titleId,
          'aria-modal': true,
          role: 'dialog',
        },
      }}
    >
      <Box sx={{ p: 3, width: { xs: '100vw', sm: auditDrawerWidth } }}>
        <Typography component="h2" id={titleId} variant="h6">
          {t('audit.event')}
        </Typography>
        {event && (
          <Box sx={{ display: 'grid', gap: 2, mt: 2 }}>
            <Typography>
              <Trans
                components={{
                  actor: <AuditActor event={event} systemLabel={systemLabel} />,
                  timestamp: (
                    <Timestamp
                      style="dateTimeSeconds"
                      value={event.occurred_at}
                    />
                  ),
                }}
                i18nKey="audit.eventBy"
                t={t}
                values={{ action: event.action }}
              />
            </Typography>
            {event.agent_conversation_id && (
              <RouterButton
                params={{ conversationId: event.agent_conversation_id }}
                to={agentRoutes.detail}
              >
                {t('audit.openConversation')}
              </RouterButton>
            )}
            <Detail
              label={t('audit.authorizationScope')}
              value={event.authorization_scope}
            />
            <Detail label={t('audit.target')} value={event.target} />
            <Detail label={t('audit.safeMetadata')} value={event.metadata} />
            <Detail label={t('audit.requestId')} value={event.request_id} />
            <Detail
              label={t('audit.correlationId')}
              value={event.correlation_id}
            />
            {event.approval_decision && (
              <Box>
                <Typography color="textSecondary" variant="caption">
                  {t('audit.agentApproval')}
                </Typography>
                <Typography variant="body2">
                  <Trans
                    components={{
                      approver: event.approved_by_user_id ? (
                        <UserLabel
                          avatarFileId={event.approved_by_avatar_file_id}
                          name={personName(
                            event.approved_by_display_name,
                            event.approved_by_email ??
                              event.approved_by_user_id,
                          )}
                          userId={event.approved_by_user_id}
                        />
                      ) : (
                        <span />
                      ),
                    }}
                    i18nKey="audit.approvalDecisionBy"
                    t={t}
                    values={{ decision: event.approval_decision }}
                  />
                </Typography>
              </Box>
            )}
            {event.agent_tool_call_id && (
              <Detail
                label={t('audit.agentToolCall')}
                value={`${event.agent_tool_name}: ${event.agent_tool_call_id}`}
              />
            )}
            <ExtensionOutlet
              context={{
                context_version: supportedOutletContextVersion,
                event_id: event.id,
              }}
              outlet={extensionOutlets.auditEventPanel}
            />
          </Box>
        )}
      </Box>
    </Drawer>
  );
};
