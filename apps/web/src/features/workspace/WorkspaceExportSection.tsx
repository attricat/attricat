import {
  Alert,
  Box,
  Button,
  LinearProgress,
  Paper,
  Stack,
  Typography,
} from '@mui/material';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import {
  CircleCheckIcon,
  CircleXIcon,
  ClockIcon,
  DownloadIcon,
  LoaderIcon,
  TimerOffIcon,
} from 'lucide-react';
import { Trans, useTranslation } from 'react-i18next';
import { type ApiErrorCode, apiErrorText } from '../../api/errors';
import { ApiErrorAlert } from '../../components/ApiErrorAlert';
import { EmptyState } from '../../components/EmptyState';
import { formatBytes } from '../../components/formatBytes';
import { LoadingState } from '../../components/LoadingState';
import { percentOf } from '../../components/percentOf';
import { StatusChip, type StatusChipStyle } from '../../components/StatusChip';
import { ExportIcon } from '../../components/systemIcons';
import { useNumberFormat } from '../../numbers/useNumberFormat';
import { Timestamp } from '../../time/Timestamp';
import {
  listWorkspaceExports,
  startWorkspaceExport,
  workspaceExportDownloadUrl,
} from './api';
import {
  workspaceExportPollMilliseconds,
  workspaceExportRequesters,
  workspaceExportStatuses,
} from './constants';
import { workspaceQueryKeys } from './queryKeys';
import type { WorkspaceExport } from './schemas';

type WorkspaceExportStatus =
  (typeof workspaceExportStatuses)[keyof typeof workspaceExportStatuses];

const statusChips = {
  queued: { color: 'info', icon: ClockIcon },
  running: { color: 'info', icon: LoaderIcon },
  ready: { color: 'success', icon: CircleCheckIcon },
  failed: { color: 'error', icon: CircleXIcon },
  expired: { color: 'default', icon: TimerOffIcon },
} as const satisfies Record<WorkspaceExportStatus, StatusChipStyle>;

/**
 * The failure code of an export that broke unexpectedly; its text adds
 * nothing to the export's own failure message.
 */
const internalErrorCode = 'internal_error' satisfies ApiErrorCode;

const isWorking = (item: WorkspaceExport) =>
  item.status === workspaceExportStatuses.queued ||
  item.status === workspaceExportStatuses.running;

const ExportProgress = ({ item }: { item: WorkspaceExport }) => {
  const { t } = useTranslation();
  const { format } = useNumberFormat();
  const count = (value: number) => format(value, { style: 'count' });
  const labelId = `workspace-export-progress-${item.id}`;
  const total = item.records_total + item.files_total;
  const done = item.records_done + item.files_done;
  return (
    <Box>
      <Typography color="textSecondary" id={labelId} variant="body2">
        {t('workspace.exportProgress', {
          records: count(item.records_done),
          recordsTotal: count(item.records_total),
          files: count(item.files_done),
          filesTotal: count(item.files_total),
          size: formatBytes(item.bytes_written),
        })}
      </Typography>
      <LinearProgress
        aria-labelledby={labelId}
        sx={{ mt: 1 }}
        value={percentOf(done, total)}
        variant={
          item.status === workspaceExportStatuses.queued
            ? 'indeterminate'
            : 'determinate'
        }
      />
    </Box>
  );
};

const ExportRow = ({ item }: { item: WorkspaceExport }) => {
  const { t } = useTranslation();
  const ready = item.status === workspaceExportStatuses.ready;
  // Why it failed, when the code says more than that it failed.
  const failureDetail =
    item.failure_code && item.failure_code !== internalErrorCode
      ? apiErrorText({ code: item.failure_code, message: '' })
      : '';
  return (
    <Paper sx={{ p: 2 }}>
      <Stack spacing={1.5}>
        <Stack
          direction={{ xs: 'column', md: 'row' }}
          spacing={1.5}
          sx={{ alignItems: { md: 'center' } }}
        >
          <Box sx={{ flex: 1, minWidth: 0 }}>
            <Typography>
              <Timestamp value={item.created_at} />
            </Typography>
            <Typography color="textSecondary" variant="body2">
              {item.requested_by === workspaceExportRequesters.operator
                ? t('workspace.exportByOperator')
                : t('workspace.exportByMember')}
              {ready &&
                item.byte_size !== null &&
                ` · ${formatBytes(item.byte_size)}`}
              {ready && item.expires_at && (
                <>
                  {' · '}
                  <Trans
                    components={{
                      timestamp: <Timestamp value={item.expires_at} />,
                    }}
                    i18nKey="workspace.exportAvailableUntil"
                  />
                </>
              )}
            </Typography>
          </Box>
          <StatusChip
            label={t(`workspace.exportStatuses.${item.status}`)}
            size="small"
            style={statusChips[item.status]}
          />
          {ready && (
            <Button
              component="a"
              download
              href={workspaceExportDownloadUrl(item.id)}
              startIcon={<DownloadIcon />}
              variant="outlined"
            >
              {t('workspace.exportDownload')}
            </Button>
          )}
        </Stack>
        {isWorking(item) && <ExportProgress item={item} />}
        {item.status === workspaceExportStatuses.failed && (
          <Alert severity="error">
            {t('workspace.exportFailed')}
            {failureDetail && ` ${failureDetail}`}
          </Alert>
        )}
      </Stack>
    </Paper>
  );
};

/**
 * Full exports of the workspace: everything it stores, files included, as
 * one archive owners start, follow and download here.
 */
export const WorkspaceExportSection = ({
  canManage,
}: {
  canManage: boolean;
}) => {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const exports = useQuery({
    queryKey: workspaceQueryKeys.exports(),
    queryFn: listWorkspaceExports,
    enabled: canManage,
    refetchInterval: (query) =>
      query.state.data?.some(isWorking)
        ? workspaceExportPollMilliseconds
        : false,
  });
  const start = useMutation({
    meta: { toast: false },
    mutationFn: startWorkspaceExport,
    onSuccess: () =>
      queryClient.invalidateQueries({ queryKey: workspaceQueryKeys.exports() }),
  });
  if (!canManage)
    return <Alert severity="error">{t('workspace.exportOwnersOnly')}</Alert>;
  const working = exports.data?.some(isWorking) ?? false;
  return (
    <Stack spacing={2} sx={{ mt: 3 }}>
      <Stack spacing={1}>
        <Typography component="h2" variant="h6">
          {t('workspace.exportTitle')}
        </Typography>
        <Typography color="textSecondary">
          {t('workspace.exportDescription')}
        </Typography>
      </Stack>
      <Box>
        <Button
          disabled={start.isPending || working || !exports.data}
          onClick={() => start.mutate()}
          startIcon={<ExportIcon />}
          variant="contained"
        >
          {working ? t('workspace.exportRunning') : t('workspace.exportStart')}
        </Button>
      </Box>
      <ApiErrorAlert error={start.error} />
      <ApiErrorAlert error={exports.error} />
      {exports.isPending ? (
        <LoadingState>{t('workspace.exportLoading')}</LoadingState>
      ) : exports.data?.length === 0 ? (
        <Paper>
          <EmptyState icon={ExportIcon} title={t('workspace.exportNone')} />
        </Paper>
      ) : (
        exports.data?.map((item) => <ExportRow item={item} key={item.id} />)
      )}
    </Stack>
  );
};
