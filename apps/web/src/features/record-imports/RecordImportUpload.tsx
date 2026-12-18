import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import {
  Alert,
  Box,
  Button,
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableRow,
  Typography,
} from '@mui/material';
import { UploadIcon } from 'lucide-react';
import { useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { SectionPaper } from '../../components/SectionPaper';
import { formatBytes } from '../../components/formatBytes';
import { ApiErrorAlert } from '../../components/ApiErrorAlert';
import { RouterLink } from '../../components/RouterLink';
import { Timestamp } from '../../time/Timestamp';
import { useNumberFormat } from '../../numbers/useNumberFormat';
import { listRecordImports, uploadRecordImport } from './api';
import { CSV_FILE_ACCEPT, MAX_CSV_IMPORT_BYTES } from './constants';
import { recordImportQueryKeys } from './queryKeys';
import { RecordImportStatusChip } from './RecordImportStatusChip';

/** Choosing a file to import, and the person's recent imports. */
export const RecordImportUpload = ({
  blueprint,
  onImportChange,
}: {
  blueprint: string;
  onImportChange: (importId: string) => void;
}) => {
  const { t } = useTranslation();
  const { format } = useNumberFormat();
  const input = useRef<HTMLInputElement>(null);
  const queryClient = useQueryClient();
  const recent = useQuery({
    queryKey: recordImportQueryKeys.list(blueprint),
    queryFn: ({ signal }) => listRecordImports(blueprint, signal),
  });
  const upload = useMutation({
    mutationFn: (file: File) => uploadRecordImport(blueprint, file),
    onSuccess: (created) => {
      queryClient.setQueryData(
        recordImportQueryKeys.detail(created.id),
        created,
      );
      void queryClient.invalidateQueries({
        queryKey: recordImportQueryKeys.list(blueprint),
      });
      onImportChange(created.id);
    },
  });
  // Checked here too, so a large file is not sent only to be refused.
  const [tooLarge, setTooLarge] = useState(false);
  const choose = (file: File | undefined) => {
    if (!file) return;
    setTooLarge(file.size > MAX_CSV_IMPORT_BYTES);
    if (file.size > MAX_CSV_IMPORT_BYTES) {
      upload.reset();
      return;
    }
    upload.mutate(file);
  };
  return (
    <>
      <SectionPaper aria-labelledby="record-import-upload">
        <Typography component="h2" id="record-import-upload" variant="h6">
          {t('recordImports.upload.title')}
        </Typography>
        <Typography color="textSecondary" sx={{ mt: 1 }} variant="body2">
          {t('recordImports.upload.description', {
            size: formatBytes(MAX_CSV_IMPORT_BYTES),
          })}
        </Typography>
        <input
          accept={CSV_FILE_ACCEPT}
          aria-label={t('recordImports.upload.choose')}
          hidden
          onChange={(event) => {
            choose(event.target.files?.[0]);
            event.target.value = '';
          }}
          ref={input}
          type="file"
        />
        <Button
          disabled={upload.isPending}
          onClick={() => input.current?.click()}
          startIcon={<UploadIcon />}
          sx={{ mt: 2 }}
          variant="contained"
        >
          {upload.isPending
            ? t('recordImports.upload.uploading')
            : t('recordImports.upload.choose')}
        </Button>
        {tooLarge ? (
          <Alert severity="error" sx={{ mt: 2 }}>
            {t('recordImports.upload.tooLarge', {
              size: formatBytes(MAX_CSV_IMPORT_BYTES),
            })}
          </Alert>
        ) : (
          <ApiErrorAlert error={upload.error} sx={{ mt: 2 }} />
        )}
      </SectionPaper>
      {recent.data && recent.data.items.length > 0 && (
        <SectionPaper aria-labelledby="record-import-recent">
          <Typography component="h2" id="record-import-recent" variant="h6">
            {t('recordImports.recent.title')}
          </Typography>
          <Box sx={{ overflowX: 'auto' }}>
            <Table size="small" sx={{ mt: 1 }}>
              <TableHead>
                <TableRow>
                  <TableCell>{t('recordImports.recent.file')}</TableCell>
                  <TableCell>{t('recordImports.recent.status')}</TableCell>
                  <TableCell align="right">
                    {t('recordImports.recent.rows')}
                  </TableCell>
                  <TableCell>{t('recordImports.recent.uploaded')}</TableCell>
                </TableRow>
              </TableHead>
              <TableBody>
                {recent.data.items.map((item) => (
                  <TableRow key={item.id}>
                    <TableCell>
                      <RouterLink
                        search={{ blueprint, import: item.id }}
                        to="/records/import"
                      >
                        {item.file_name}
                      </RouterLink>
                    </TableCell>
                    <TableCell>
                      <RecordImportStatusChip status={item.status} />
                    </TableCell>
                    <TableCell align="right">
                      {format(item.row_count, { style: 'count' })}
                    </TableCell>
                    <TableCell>
                      <Timestamp value={item.created_at} />
                    </TableCell>
                  </TableRow>
                ))}
              </TableBody>
            </Table>
          </Box>
        </SectionPaper>
      )}
    </>
  );
};
