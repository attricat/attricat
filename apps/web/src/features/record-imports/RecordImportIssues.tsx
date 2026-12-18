import {
  Box,
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableRow,
  Typography,
} from '@mui/material';
import type { TFunction } from 'i18next';
import { useId } from 'react';
import { useTranslation } from 'react-i18next';
import { focusRing } from '../../app/theme';
import { apiErrorText } from '../../api/errors';
import { useNumberFormat } from '../../numbers/useNumberFormat';
import { csvValueInvalidErrorCode } from './constants';
import type { RecordImport, RecordImportIssue } from './schemas';

/** The height of the issue list before it scrolls. */
const ISSUES_MAX_HEIGHT = 420;

/** An issue's details, with a value type named as the app names it. */
const readableDetails = (issue: RecordImportIssue, t: TFunction) => {
  const expected = issue.details?.expected;
  if (issue.code !== csvValueInvalidErrorCode || typeof expected !== 'string')
    return issue.details;
  return {
    ...issue.details,
    expected: t(`records.valueTypes.${expected}`, {
      defaultValue: expected,
    }),
  };
};

/** The problems found in rows, by spreadsheet row and file column. */
export const RecordImportIssues = ({
  recordImport,
}: {
  recordImport: RecordImport;
}) => {
  const { t } = useTranslation();
  const { format } = useNumberFormat();
  const titleId = useId();
  const headers = new Map(
    recordImport.columns.map((column) => [column.column, column.header]),
  );
  if (recordImport.issues.length === 0) return null;
  return (
    <Box sx={{ mt: 2 }}>
      <Typography component="h3" id={titleId} variant="subtitle1">
        {t('recordImports.issues.title')}
      </Typography>
      {/* Scrolls, so the keyboard can reach it to scroll. */}
      <Box
        aria-labelledby={titleId}
        role="region"
        sx={{
          '&:focus-visible': focusRing,
          maxHeight: ISSUES_MAX_HEIGHT,
          mt: 1,
          overflow: 'auto',
        }}
        tabIndex={0}
      >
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
                  {issue.column == null
                    ? '—'
                    : headers.get(issue.column) ||
                      t('recordImports.mapping.unnamedColumn', {
                        number: issue.column + 1,
                      })}
                </TableCell>
                <TableCell>
                  {apiErrorText({
                    code: issue.code,
                    details: readableDetails(issue, t),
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
