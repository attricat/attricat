import {
  Box,
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableRow,
  Typography,
} from '@mui/material';
import { useTranslation } from 'react-i18next';
import { apiErrorText } from '../../api/errors';
import { useNumberFormat } from '../../numbers/useNumberFormat';
import type { RecordImport } from './schemas';

/** The height of the issue list before it scrolls. */
const ISSUES_MAX_HEIGHT = 420;

/** The problems found in rows, by spreadsheet row and file column. */
export const RecordImportIssues = ({
  recordImport,
}: {
  recordImport: RecordImport;
}) => {
  const { t } = useTranslation();
  const { format } = useNumberFormat();
  const headers = new Map(
    recordImport.columns.map((column) => [column.column, column.header]),
  );
  if (recordImport.issues.length === 0) return null;
  return (
    <Box sx={{ mt: 2 }}>
      <Typography component="h3" variant="subtitle1">
        {t('recordImports.issues.title')}
      </Typography>
      <Box sx={{ maxHeight: ISSUES_MAX_HEIGHT, mt: 1, overflow: 'auto' }}>
        <Table size="small" stickyHeader>
          <TableHead>
            <TableRow>
              <TableCell align="right">
                {t('recordImports.issues.row')}
              </TableCell>
              <TableCell>{t('recordImports.issues.column')}</TableCell>
              <TableCell>{t('recordImports.issues.problem')}</TableCell>
            </TableRow>
          </TableHead>
          <TableBody>
            {recordImport.issues.map((issue, index) => (
              <TableRow key={`${issue.row}:${issue.column ?? ''}:${index}`}>
                <TableCell align="right">
                  {issue.row > 0 ? format(issue.row, { style: 'count' }) : '—'}
                </TableCell>
                <TableCell>
                  {issue.column == null ? '—' : headers.get(issue.column)}
                </TableCell>
                <TableCell>
                  {apiErrorText({
                    code: issue.code,
                    details: issue.details,
                    message: issue.message,
                  })}
                </TableCell>
              </TableRow>
            ))}
          </TableBody>
        </Table>
      </Box>
      {recordImport.failed_count > recordImport.issues.length && (
        <Typography color="textSecondary" sx={{ mt: 1 }} variant="body2">
          {t('recordImports.issues.more')}
        </Typography>
      )}
    </Box>
  );
};
