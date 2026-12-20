import { Alert, Box, Typography } from '@mui/material';
import { useQuery } from '@tanstack/react-query';
import { useId } from 'react';
import { useTranslation } from 'react-i18next';
import { revisionStatuses } from '../../api/revisionStatus';
import { navigationRoutes } from '../../components/navigation';
import { RouterLink } from '../../components/RouterLink';
import { capabilities } from '../auth/capabilities';
import { sessionOptions } from '../auth/queryOptions';
import { useCan } from '../auth/useCan';
import { getBackgroundProcessingStatus } from '../background-processing/api';
import { backgroundProcessingQueryKeys } from '../background-processing/queryKeys';
import { blueprintCatalogueOptions } from '../blueprints/queryOptions';
import { findingStates } from '../rules/constants';
import { findingsCountOptions } from '../rules/queryOptions';

/**
 * What an administrator should look at first, above the list of management
 * areas: blueprint drafts nobody published, open data quality findings and
 * failed background tasks. Each links to where it is dealt with; signals the
 * person may not read are not asked for, and nothing shows when all is well.
 */
export const ManagementAttention = () => {
  const { t } = useTranslation();
  const titleId = useId();
  const session = useQuery(sessionOptions());
  const canWriteBlueprints = useCan(capabilities.blueprintsWrite);
  const canReadRules = useCan(capabilities.rulesRead);
  const canReadHealth = useCan(capabilities.dataHealthRead);
  const blueprints = useQuery({
    ...blueprintCatalogueOptions(),
    enabled: canWriteBlueprints,
  });
  const findings = useQuery({
    ...findingsCountOptions({ state: findingStates.open }),
    enabled: canReadRules,
  });
  const tasks = useQuery({
    queryKey: backgroundProcessingQueryKeys.status(session.data?.workspace_id),
    queryFn: getBackgroundProcessingStatus,
    enabled: canReadHealth,
  });

  const drafts = (blueprints.data ?? []).filter(
    (blueprint) => blueprint.status === revisionStatuses.draft,
  ).length;
  const openFindings = findings.data?.count ?? 0;
  const failedTasks = (tasks.data ?? []).reduce(
    (sum, row) => sum + row.failed,
    0,
  );
  if (!drafts && !openFindings && !failedTasks) return null;

  return (
    <Box aria-labelledby={titleId} component="section" sx={{ mt: 3 }}>
      <Typography component="h2" id={titleId} variant="h6">
        {t('management.attention.title')}
      </Typography>
      <Box sx={{ display: 'grid', gap: 1, mt: 1.5 }}>
        {failedTasks > 0 && (
          <Alert severity="error">
            <RouterLink
              color="inherit"
              to={navigationRoutes.backgroundProcessing}
            >
              {t('management.attention.failedTasks', { count: failedTasks })}
            </RouterLink>
          </Alert>
        )}
        {openFindings > 0 && (
          <Alert severity="warning">
            <RouterLink
              color="inherit"
              search={{ state: findingStates.open }}
              to="/manage/rules/findings"
            >
              {t('management.attention.openFindings', { count: openFindings })}
            </RouterLink>
          </Alert>
        )}
        {drafts > 0 && (
          <Alert severity="info">
            <RouterLink color="inherit" to={navigationRoutes.blueprints}>
              {t('management.attention.drafts', { count: drafts })}
            </RouterLink>
          </Alert>
        )}
      </Box>
    </Box>
  );
};
