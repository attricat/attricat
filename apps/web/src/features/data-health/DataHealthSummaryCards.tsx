import { Paper, Stack, Typography } from '@mui/material';
import { useTranslation } from 'react-i18next';
import { useNumberFormat } from '../../numbers/useNumberFormat';
import { summaryCardMinWidth } from './constants';
import type { DataHealthSummary } from './schemas';

export const DataHealthSummaryCards = ({
  staleAfterDays,
  summary,
}: {
  staleAfterDays: number;
  summary: DataHealthSummary;
}) => {
  const { t } = useTranslation();
  const number = useNumberFormat();
  const cards = [
    [t('dataHealth.outdatedRecords'), summary.outdated_records],
    [t('dataHealth.activeRecords'), summary.active_records],
    [
      t('dataHealth.staleAfterDays', { count: staleAfterDays }),
      summary.stale_records,
    ],
    [
      t('dataHealth.deletedRelationshipTargets'),
      summary.deleted_relationship_targets,
    ],
  ] as const;

  return (
    <Stack
      direction={{ xs: 'column', sm: 'row' }}
      spacing={2}
      sx={{ flexWrap: 'wrap', mt: 4 }}
    >
      {cards.map(([label, value]) => (
        <Paper key={label} sx={{ minWidth: summaryCardMinWidth, p: 2 }}>
          <Typography color="textSecondary" variant="body2">
            {label}
          </Typography>
          <Typography component="p" variant="h4">
            {number.format(value)}
          </Typography>
        </Paper>
      ))}
    </Stack>
  );
};
