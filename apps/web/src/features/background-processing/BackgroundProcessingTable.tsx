import {
  Paper,
  Table,
  TableBody,
  TableCell,
  TableContainer,
  TableHead,
  TableRow,
} from '@mui/material';
import { useTranslation } from 'react-i18next';
import {
  backgroundProcessingColumnKeys,
  otherTaskKindTranslationKey,
  taskKindTranslationKeys,
} from './constants';
import type { BackgroundProcessingStatus } from './schemas';
import { EmptyValue } from '../../components/EmptyValue';
import { useNumberFormat } from '../../numbers/useNumberFormat';

export const BackgroundProcessingTable = ({
  rows,
}: {
  rows: BackgroundProcessingStatus;
}) => {
  const { t } = useTranslation();
  const number = useNumberFormat();
  const count = (value: number) => number.format(value, { style: 'count' });

  return (
    <TableContainer component={Paper}>
      <Table aria-label={t('backgroundProcessing.title')}>
        <TableHead>
          <TableRow>
            <TableCell>{t('backgroundProcessing.kind')}</TableCell>
            {backgroundProcessingColumnKeys.map((columnKey) => (
              <TableCell key={columnKey} align="right">
                {t(columnKey)}
              </TableCell>
            ))}
          </TableRow>
        </TableHead>
        <TableBody>
          {rows.map((row) => (
            <TableRow key={row.kind}>
              <TableCell component="th" scope="row">
                {t(
                  taskKindTranslationKeys[row.kind] ??
                    otherTaskKindTranslationKey,
                )}
              </TableCell>
              <TableCell align="right">{count(row.queued)}</TableCell>
              <TableCell align="right">{count(row.running)}</TableCell>
              <TableCell align="right">{count(row.failed)}</TableCell>
              <TableCell align="right">{count(row.expired_leases)}</TableCell>
              <TableCell align="right">
                {row.oldest_due_seconds === null ? (
                  <EmptyValue />
                ) : (
                  t('backgroundProcessing.seconds', {
                    value: count(row.oldest_due_seconds),
                  })
                )}
              </TableCell>
            </TableRow>
          ))}
        </TableBody>
      </Table>
    </TableContainer>
  );
};
