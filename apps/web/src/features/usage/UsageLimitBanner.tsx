import { useQuery } from '@tanstack/react-query';
import { Alert, Box } from '@mui/material';
import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { CloseIconButton } from '../../components/CloseIconButton';
import { pageGutter } from '../../components/pageGutter';
import { RouterButton } from '../../components/RouterLink';
import { capabilities } from '../auth/capabilities';
import { useCan } from '../auth/useCan';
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
  const canRead = useCan(capabilities.usageRead);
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
    // Aligned with the page below, whose own top gutter separates the two.
    <Box sx={{ px: pageGutter.x, pt: pageGutter.y }}>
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
