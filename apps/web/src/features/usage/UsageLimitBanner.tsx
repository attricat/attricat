import { useQuery } from '@tanstack/react-query';
import { Alert, Box } from '@mui/material';
import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { CloseIconButton } from '../../components/CloseIconButton';
import { RouterButton } from '../../components/RouterLink';
import { capabilities } from '../auth/capabilities';
import { sessionOptions } from '../auth/queryOptions';
import {
  dismissedUsageBannerKey,
  usageSettingsRoute,
  usageStates,
} from './constants';
import { workspaceUsageOptions } from './queryOptions';
import { meterAlerts } from './usageDisplay';

const readDismissed = () => {
  try {
    return window.sessionStorage.getItem(dismissedUsageBannerKey);
  } catch {
    return null;
  }
};

const writeDismissed = (value: string) => {
  try {
    window.sessionStorage.setItem(dismissedUsageBannerKey, value);
  } catch {
    // Without storage the banner closes until the page reloads.
  }
};

/**
 * Tells those who manage the workspace that it nears, passed or reached a
 * usage limit. Closing it hides it for the session until the situation gets
 * worse.
 */
export const UsageLimitBanner = () => {
  const { t } = useTranslation();
  const session = useQuery(sessionOptions());
  const canRead = session.data?.capabilities?.[capabilities.usageRead] === true;
  const usage = useQuery(workspaceUsageOptions(canRead));
  const [dismissed, setDismissed] = useState(readDismissed);
  if (!usage.data) return null;
  const alerts = meterAlerts(usage.data);
  const [first] = alerts;
  if (!first) return null;
  const situation = alerts
    .map(({ meter, usage }) => `${meter}:${usage.state}`)
    .join(',');
  if (dismissed === situation) return null;
  return (
    <Box sx={{ px: { xs: 4, md: 8 }, pt: { xs: 4, md: 6 } }}>
      <Alert
        action={
          <>
            <RouterButton color="inherit" size="small" to={usageSettingsRoute}>
              {t('usage.banner.view')}
            </RouterButton>
            <CloseIconButton
              label={t('usage.banner.close')}
              onClick={() => {
                writeDismissed(situation);
                setDismissed(situation);
              }}
            />
          </>
        }
        severity={
          first.usage.state === usageStates.blocked ? 'error' : 'warning'
        }
      >
        {alerts
          .map(({ meter, usage }) => t(`usage.banner.${meter}.${usage.state}`))
          .join(' ')}
      </Alert>
    </Box>
  );
};
