import { useMutation } from '@tanstack/react-query';
import { Alert, Box, Button, LinearProgress, Typography } from '@mui/material';
import { ArrowLeftIcon, UploadIcon } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { SectionPaper } from '../../components/SectionPaper';
import { ApiErrorAlert } from '../../components/ApiErrorAlert';
import { RouterButton } from '../../components/RouterLink';
import { navigationRoutes } from '../../components/navigation';
import { percentOf } from '../../components/percentOf';
import { apiErrorText } from '../../api/errors';
import { useNumberFormat } from '../../numbers/useNumberFormat';
import { startRecordImport } from './api';
import {
  finishedRecordImportStatuses,
  recordImportPhases,
  recordImportStatuses,
  workingRecordImportStatuses,
} from './constants';
import type { RecordImport } from './schemas';
import { RecordImportIssues } from './RecordImportIssues';
import { RecordImportStatusChip } from './RecordImportStatusChip';

/** What checking or importing the rows found, and the next step. */
export const RecordImportProgressSection = ({
  cancelError,
  cancelling,
  onCancel,
  onDone,
  onStarted,
  recordImport,
}: {
  cancelError: Error | null;
  cancelling: boolean;
  onCancel: () => void;
  onDone: () => void;
  onStarted: (next: RecordImport) => void;
  recordImport: RecordImport;
}) => {
  const { t } = useTranslation();
  const { format } = useNumberFormat();
  const start = useMutation({
    mutationFn: () => startRecordImport(recordImport.id),
    onSuccess: onStarted,
  });
  const count = (value: number) => format(value, { style: 'count' });
  const working = workingRecordImportStatuses.includes(recordImport.status);
  const finished = finishedRecordImportStatuses.includes(recordImport.status);
  const previewing = recordImport.phase === recordImportPhases.preview;
  const preview = recordImport.preview;
  const writable = preview ? preview.create_count + preview.update_count : 0;
  return (
    <SectionPaper aria-labelledby="record-import-progress">
      <Box
        sx={{ alignItems: 'center', display: 'flex', flexWrap: 'wrap', gap: 1 }}
      >
        <Typography component="h2" id="record-import-progress" variant="h6">
          {previewing
            ? t('recordImports.progress.previewTitle')
            : t('recordImports.progress.importTitle')}
        </Typography>
        <RecordImportStatusChip status={recordImport.status} />
      </Box>
      {working && (
        <Box sx={{ mt: 2 }}>
          <LinearProgress
            aria-label={t('recordImports.progress.label')}
            value={percentOf(
              recordImport.processed_rows,
              recordImport.row_count,
            )}
            variant="determinate"
          />
          <Typography color="textSecondary" sx={{ mt: 1 }} variant="body2">
            {t('recordImports.progress.rows', {
              done: count(recordImport.processed_rows),
              total: count(recordImport.row_count),
            })}
          </Typography>
        </Box>
      )}
      {recordImport.failure && (
        <Alert severity="error" sx={{ mt: 2 }}>
          {apiErrorText(recordImport.failure)}
        </Alert>
      )}
      {recordImport.status === recordImportStatuses.previewed && preview && (
        <Alert
          severity={preview.invalid_count > 0 ? 'warning' : 'success'}
          sx={{ mt: 2 }}
        >
          {t('recordImports.progress.previewSummary', {
            create: count(preview.create_count),
            update: count(preview.update_count),
            invalid: count(preview.invalid_count),
          })}
        </Alert>
      )}
      {!previewing && (recordImport.processed_rows > 0 || finished) && (
        <Alert
          severity={
            recordImport.status === recordImportStatuses.completed
              ? recordImport.failed_count > 0
                ? 'warning'
                : 'success'
              : 'info'
          }
          sx={{ mt: 2 }}
        >
          {t('recordImports.progress.importSummary', {
            created: count(recordImport.created_count),
            updated: count(recordImport.updated_count),
            skipped: count(recordImport.failed_count),
          })}
        </Alert>
      )}
      <RecordImportIssues recordImport={recordImport} />
      <ApiErrorAlert error={start.error ?? cancelError} sx={{ mt: 2 }} />
      <Box sx={{ display: 'flex', flexWrap: 'wrap', gap: 1, mt: 3 }}>
        {recordImport.status === recordImportStatuses.previewed && (
          <Button
            disabled={writable === 0 || start.isPending}
            onClick={() => start.mutate()}
            startIcon={<UploadIcon />}
            variant="contained"
          >
            {t('recordImports.progress.start', { count: writable })}
          </Button>
        )}
        {working && (
          <Button disabled={cancelling} onClick={onCancel}>
            {previewing
              ? t('recordImports.progress.stopCheck')
              : t('recordImports.progress.stopImport')}
          </Button>
        )}
        {finished && (
          <>
            <RouterButton
              search={{ blueprint: recordImport.blueprint_code }}
              startIcon={<ArrowLeftIcon />}
              to={navigationRoutes.explore}
              variant="contained"
            >
              {t('recordImports.progress.openRecords')}
            </RouterButton>
            <Button onClick={onDone} startIcon={<UploadIcon />}>
              {t('recordImports.progress.another')}
            </Button>
          </>
        )}
      </Box>
    </SectionPaper>
  );
};
