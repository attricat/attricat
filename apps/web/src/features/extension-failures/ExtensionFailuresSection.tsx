import {
  Box,
  Paper,
  Stack,
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableRow,
  Typography,
} from '@mui/material';
import { useInfiniteQuery } from '@tanstack/react-query';
import { CircleAlertIcon, CircleXIcon, RotateCwIcon } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { ApiErrorAlert } from '../../components/ApiErrorAlert';
import { EmptyState } from '../../components/EmptyState';
import { LoadingState } from '../../components/LoadingState';
import { NextPageButton } from '../../components/LoadMoreButton';
import { StatusChip, type StatusChipStyle } from '../../components/StatusChip';
import { ExtensionFailureIcon } from '../../components/systemIcons';
import { Timestamp } from '../../time/Timestamp';
import { RouterLink } from '../../components/RouterLink';
import { useCan } from '../auth/useCan';
import { capabilities } from '../auth/capabilities';
import { HandlerFailuresTable } from '../extension-exports/HandlerFailuresTable';
import { formatPushError } from '../extension-exports/pushErrors';
import { deliveryFailuresOptions, runFailuresOptions } from './queryOptions';
import {
  runFailureStates,
  type RunFailure,
  type RunFailureState,
} from './schemas';

const stateChips = {
  [runFailureStates.failed]: { color: 'error', icon: CircleXIcon },
  [runFailureStates.retrying]: { color: 'warning', icon: RotateCwIcon },
  [runFailureStates.completedWithFailures]: {
    color: 'warning',
    icon: CircleAlertIcon,
  },
} as const satisfies Record<RunFailureState, StatusChipStyle>;

/** What went wrong: the error, or a completed run's failed records. */
const RunFailureError = ({ failure }: { failure: RunFailure }) => {
  const { t } = useTranslation();
  if (failure.state !== runFailureStates.completedWithFailures)
    return formatPushError({
      code: failure.error_code,
      message: failure.error_message,
    });
  const count = failure.failed_records ?? 0;
  return failure.error_message
    ? t('extensionFailures.failedRecordsReason', {
        count,
        reason: failure.error_message,
      })
    : t('extensionFailures.failedRecords', { count });
};

const RunFailuresTable = ({
  failures,
  showExtension,
}: {
  failures: RunFailure[];
  showExtension: boolean;
}) => {
  const { t } = useTranslation();
  // Operators open any run; others only their own.
  const canOpenRuns = useCan(capabilities.extensionsManage);
  return (
    <Stack spacing={1}>
      <Typography component="h3" variant="subtitle1">
        {t('extensionFailures.runs')}
      </Typography>
      <Box sx={{ overflowX: 'auto' }}>
        <Table size="small">
          <TableHead>
            <TableRow>
              {showExtension && (
                <TableCell>{t('extensionFailures.extension')}</TableCell>
              )}
              <TableCell>{t('extensionFailures.operation')}</TableCell>
              <TableCell>{t('extensionFailures.state')}</TableCell>
              <TableCell>{t('extensionFailures.error')}</TableCell>
              <TableCell>{t('extensionFailures.attempts')}</TableCell>
              <TableCell>{t('extensionFailures.updated')}</TableCell>
            </TableRow>
          </TableHead>
          <TableBody>
            {failures.map((failure) => (
              <TableRow key={failure.id}>
                {showExtension && (
                  <TableCell>
                    <RouterLink
                      params={{ extensionId: failure.extension_id }}
                      to="/manage/extensions/$extensionId"
                    >
                      {failure.extension_id}
                    </RouterLink>
                  </TableCell>
                )}
                <TableCell>
                  {canOpenRuns ? (
                    <RouterLink
                      params={{ runId: failure.id }}
                      to="/profile/extension-runs/$runId"
                    >
                      {failure.operation_id}
                    </RouterLink>
                  ) : (
                    failure.operation_id
                  )}
                  {failure.scheduled && (
                    <Typography color="textSecondary" variant="body2">
                      {t('extensionFailures.scheduled')}
                    </Typography>
                  )}
                </TableCell>
                <TableCell>
                  <StatusChip
                    label={t(`extensionFailures.states.${failure.state}`)}
                    style={stateChips[failure.state]}
                  />
                </TableCell>
                <TableCell sx={{ overflowWrap: 'break-word' }}>
                  <RunFailureError failure={failure} />
                </TableCell>
                <TableCell>{failure.attempts}</TableCell>
                <TableCell>
                  <Timestamp value={failure.updated_at} />
                </TableCell>
              </TableRow>
            ))}
          </TableBody>
        </Table>
      </Box>
    </Stack>
  );
};

/**
 * Background work that failed, of one extension or, without an ID, of every
 * extension: event deliveries handlers rejected or gave up on, operation
 * runs, scheduled ones included, that failed or wait to retry, and completed
 * runs that report failed records. Each shows the extension's own error
 * code and message.
 */
export const ExtensionFailuresSection = ({
  extensionId,
}: {
  extensionId?: string;
}) => {
  const { t } = useTranslation();
  const showExtension = extensionId === undefined;
  const runs = useInfiniteQuery(runFailuresOptions(extensionId));
  const deliveries = useInfiniteQuery(deliveryFailuresOptions(extensionId));
  const runFailures = runs.data?.pages.flatMap((page) => page.items) ?? [];
  const handlerFailures =
    deliveries.data?.pages.flatMap((page) => page.items) ?? [];
  return (
    <Paper sx={{ p: 4 }}>
      <Typography component="h2" sx={{ mb: 1 }} variant="h6">
        {t('extensionFailures.title')}
      </Typography>
      <Typography color="textSecondary" sx={{ mb: 2 }} variant="body2">
        {t(
          showExtension
            ? 'extensionFailures.allDescription'
            : 'extensionFailures.description',
        )}
      </Typography>
      <ApiErrorAlert error={runs.error ?? deliveries.error} />
      {(runs.isPending || deliveries.isPending) && (
        <LoadingState>{t('extensionFailures.loading')}</LoadingState>
      )}
      {runs.data &&
        deliveries.data &&
        !handlerFailures.length &&
        !runFailures.length && (
          <EmptyState
            description={t(
              showExtension
                ? 'extensionFailures.allEmptyDescription'
                : 'extensionFailures.emptyDescription',
            )}
            icon={ExtensionFailureIcon}
            title={t('extensionFailures.empty')}
          />
        )}
      <Stack spacing={3}>
        {runFailures.length > 0 && (
          <Box>
            <RunFailuresTable
              failures={runFailures}
              showExtension={showExtension}
            />
            <NextPageButton query={runs} sx={{ mt: 2 }} />
          </Box>
        )}
        {handlerFailures.length > 0 && (
          <Box>
            <HandlerFailuresTable
              failures={handlerFailures}
              showExtension={showExtension}
            />
            <NextPageButton query={deliveries} sx={{ mt: 2 }} />
          </Box>
        )}
      </Stack>
    </Paper>
  );
};
