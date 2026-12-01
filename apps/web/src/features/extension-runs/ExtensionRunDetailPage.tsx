import {
  Alert,
  Box,
  Button,
  Card,
  List,
  ListItem,
  ListItemText,
  Skeleton,
  Stack,
  Typography,
} from '@mui/material';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { extensionFailureQueryKeys } from '../extension-failures/queryKeys';
import { ArrowLeftIcon, DownloadIcon } from 'lucide-react';
import { Trans, useTranslation } from 'react-i18next';
import { RouterButton, RouterLink } from '../../components/RouterLink';
import { useRecordLabels } from '../records/useRecordLabels';
import { uuidSchema } from '../records/schemas';
import { QueryErrorNotice } from '../../components/QueryErrorNotice';
import { httpStatus } from '../../api/httpStatus';
import { ApiRequestError } from '../../api/request';
import { ApiErrorAlert } from '../../components/ApiErrorAlert';
import { Timestamp } from '../../time/Timestamp';
import { formatBytes } from '../../components/formatBytes';
import { cancelExtensionRun, extensionRunArtifactUrl } from './api';
import {
  extensionRunStatuses,
  extensionRunsPagePath,
  maximumShownFailedResults,
  runDetailSkeletonHeight,
} from './constants';
import {
  ExtensionRunHeader,
  ExtensionRunProgress,
} from './ExtensionRunSummary';
import { extensionRunQueryKeys } from './queryKeys';
import { extensionRunDetailOptions } from './queryOptions';
import {
  failedRunCount,
  failedRunResults,
  type ExtensionRunDetail,
} from './schemas';

/** Whether an extension-reported ID can name a record; others show as text. */
const isRecordId = (id: string | undefined): id is string =>
  uuidSchema.safeParse(id).success;

/** The records the extension reports as failed, each with its reason. */
const FailedResults = ({ run }: { run: ExtensionRunDetail }) => {
  const { t } = useTranslation();
  const failed = failedRunResults(run.progress);
  const shown = failed.slice(0, maximumShownFailedResults);
  const labels = useRecordLabels(
    shown.flatMap((result) =>
      isRecordId(result.record_id) ? [result.record_id] : [],
    ),
  );
  if (failed.length === 0) return null;
  const more = failedRunCount(run.progress) - shown.length;
  return (
    <Box component="section">
      <Typography component="h3" gutterBottom variant="subtitle1">
        {t('extensionRuns.failedRecords')}
      </Typography>
      <List dense disablePadding>
        {shown.map((result, index) => (
          <ListItem disableGutters key={`${result.record_id ?? ''}-${index}`}>
            <ListItemText
              primary={
                isRecordId(result.record_id) ? (
                  <RouterLink
                    params={{ recordId: result.record_id }}
                    to="/records/$recordId"
                  >
                    {labels.get(result.record_id) ?? result.record_id}
                  </RouterLink>
                ) : (
                  result.record_id
                )
              }
              secondary={result.message}
              slotProps={{
                secondary: { sx: { overflowWrap: 'anywhere' } },
              }}
            />
          </ListItem>
        ))}
      </List>
      {more > 0 && (
        <Typography color="textSecondary" variant="body2">
          {t('extensionRuns.failedRecordsMore', { count: more })}
        </Typography>
      )}
    </Box>
  );
};

const Outputs = ({ run }: { run: ExtensionRunDetail }) => {
  const { t } = useTranslation();
  if (run.status !== extensionRunStatuses.completed)
    return (
      <Typography color="textSecondary" variant="body2">
        {t('extensionRuns.outputsAfterCompletion')}
      </Typography>
    );
  if (run.outputs_expired)
    return <Alert severity="info">{t('extensionRuns.outputsExpired')}</Alert>;
  if (run.artifacts.length === 0)
    return (
      <Typography color="textSecondary" variant="body2">
        {t('extensionRuns.noOutputs')}
      </Typography>
    );
  return (
    <Stack spacing={2}>
      {run.outputs_expire_at && (
        <Typography color="textSecondary" variant="body2">
          <Trans
            components={{
              timestamp: (
                <Timestamp style="dateTime" value={run.outputs_expire_at} />
              ),
            }}
            i18nKey="extensionRuns.outputsAvailableUntil"
          />
        </Typography>
      )}
      <List dense disablePadding>
        {run.artifacts.map((artifact) => (
          <ListItem
            disableGutters
            key={artifact.id}
            secondaryAction={
              <Button
                component="a"
                download
                href={extensionRunArtifactUrl(run.id, artifact.id)}
                size="small"
                startIcon={<DownloadIcon />}
              >
                {t('extensionRuns.download')}
              </Button>
            }
          >
            <ListItemText
              primary={artifact.name ?? t('extensionRuns.unnamedOutput')}
              secondary={`${artifact.media_type} · ${formatBytes(artifact.content_length)}`}
            />
          </ListItem>
        ))}
      </List>
    </Stack>
  );
};

/** One run's status, outcome, and authorized downloads. */
export const ExtensionRunDetailPage = ({ runId }: { runId: string }) => {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const run = useQuery(extensionRunDetailOptions(runId));
  const cancel = useMutation({
    mutationFn: () => cancelExtensionRun(runId),
    // A cancelled run that was retrying leaves the failure lists too.
    onSettled: () =>
      Promise.all([
        queryClient.invalidateQueries({
          queryKey: extensionRunQueryKeys.all(),
        }),
        queryClient.invalidateQueries({
          queryKey: extensionFailureQueryKeys.all,
        }),
      ]),
  });
  // The run is theirs, or the answer would be not-found. They may still stop it.
  const accessLost =
    run.error instanceof ApiRequestError &&
    run.error.status === httpStatus.forbidden;
  return (
    <Stack spacing={4}>
      <Box>
        <RouterButton
          size="small"
          startIcon={<ArrowLeftIcon />}
          to={extensionRunsPagePath}
        >
          {t('extensionRuns.backToRuns')}
        </RouterButton>
      </Box>
      {run.isPending && (
        <Skeleton height={runDetailSkeletonHeight} variant="rounded" />
      )}
      {accessLost && (
        <Card sx={{ display: 'flex', flexDirection: 'column', gap: 2, p: 5 }}>
          <Alert severity={cancel.isSuccess ? 'success' : 'warning'}>
            {t(
              cancel.isSuccess
                ? 'extensionRuns.cancelRequested'
                : 'extensionRuns.accessLost',
            )}
          </Alert>
          <ApiErrorAlert error={cancel.error} />
          {!cancel.isSuccess && (
            <Box>
              <Button
                color="error"
                disabled={cancel.isPending}
                onClick={() => cancel.mutate()}
                variant="outlined"
              >
                {t('extensionRuns.cancel')}
              </Button>
            </Box>
          )}
        </Card>
      )}
      <QueryErrorNotice
        error={accessLost ? null : run.error}
        isRetrying={run.isFetching}
        onRetry={() => void run.refetch()}
      />
      {run.data && (
        <Card sx={{ display: 'flex', flexDirection: 'column', gap: 4, p: 5 }}>
          <ExtensionRunHeader
            heading={{ component: 'h2', variant: 'h6' }}
            run={run.data}
          />
          {run.data.failure && (
            <Alert severity="error">
              {t(`extensionRuns.failure.${run.data.failure}`)}
              {run.data.failure_message && (
                <Typography
                  sx={{ mt: 0.5, overflowWrap: 'anywhere' }}
                  variant="body2"
                >
                  {run.data.failure_message}
                </Typography>
              )}
            </Alert>
          )}
          <ExtensionRunProgress run={run.data} />
          <FailedResults run={run.data} />
          <Box component="section">
            <Typography component="h3" gutterBottom variant="subtitle1">
              {t('extensionRuns.outputs')}
            </Typography>
            <Outputs run={run.data} />
          </Box>
          <ApiErrorAlert error={cancel.error} />
          {run.data.can_cancel && (
            <Box>
              <Button
                color="error"
                disabled={cancel.isPending}
                onClick={() => cancel.mutate()}
                variant="outlined"
              >
                {t('extensionRuns.cancel')}
              </Button>
            </Box>
          )}
        </Card>
      )}
    </Stack>
  );
};
