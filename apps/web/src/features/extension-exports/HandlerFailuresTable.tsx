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
import { Timestamp } from '../../time/Timestamp';
import { RouterLink } from '../../components/RouterLink';
import { formatPushError } from './pushErrors';
import type { HandlerFailure } from './schemas';

/**
 * Event deliveries to handlers that keep failing; with `showExtension`, of
 * several extensions, each named.
 */
export const HandlerFailuresTable = ({
  failures,
  showExtension = false,
}: {
  failures: HandlerFailure[];
  showExtension?: boolean;
}) => {
  const { t } = useTranslation();
  return (
    <Box sx={{ mt: 3 }}>
      <Typography variant="subtitle1">
        {t('extensionExports.handlerFailures')}
      </Typography>
      <Box sx={{ overflowX: 'auto' }}>
        <Table size="small">
          <TableHead>
            <TableRow>
              {showExtension && (
                <TableCell>{t('extensionFailures.extension')}</TableCell>
              )}
              <TableCell>{t('extensionExports.event')}</TableCell>
              <TableCell>{t('extensionExports.error')}</TableCell>
              <TableCell>{t('extensionExports.attempts')}</TableCell>
              <TableCell>{t('extensionExports.updated')}</TableCell>
            </TableRow>
          </TableHead>
          <TableBody>
            {failures.map((failure) => (
              <TableRow
                key={`${failure.event_id}:${failure.extension_id}:${failure.handler_id}`}
              >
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
                  {failure.event_type} · {failure.handler_id}
                </TableCell>
                <TableCell>
                  {formatPushError({
                    code: failure.error_code,
                    message: failure.error_message,
                  })}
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
    </Box>
  );
};
