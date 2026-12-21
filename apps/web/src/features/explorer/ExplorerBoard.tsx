import { Box, Chip, Paper, Typography } from '@mui/material';
import { keepPreviousData, useQuery } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { ApiErrorAlert } from '../../components/ApiErrorAlert';
import { LoadingSpinner } from '../../components/LoadingState';
import { useNumberFormat } from '../../numbers/useNumberFormat';
import { searchRecordCards, type RecordSearchScope } from '../records/api';
import { attributeFilterOperators } from '../records/constants';
import { recordQueryKeys } from '../records/queryKeys';
import type { BoardGroupField, BoardGroupOption } from './boardGrouping';
import {
  boardColumnPageSize,
  boardColumnWidth,
  overviewStaleTimeMs,
} from './constants';
import { RecordDisplayCell, type OpenRecordPanel } from './ExplorerTableCells';
import { limitedSearch } from './limitedSearch';

/** The column of records whose grouping field has no value. */
const unsetGroup = 'unset' as const;
type Group = BoardGroupOption | typeof unsetGroup;

const BoardColumn = ({
  contextCodes,
  field,
  group,
  onOpenPanel,
  scope,
}: {
  contextCodes: readonly string[];
  field: BoardGroupField;
  group: Group;
  onOpenPanel?: OpenRecordPanel;
  scope: RecordSearchScope;
}) => {
  const { t } = useTranslation();
  const { format } = useNumberFormat();
  const formatCount = (count: number) => format(count, { style: 'count' });
  const filter = {
    field: field.code,
    ...(group === unsetGroup
      ? { operator: attributeFilterOperators.isSet, value: false }
      : { operator: attributeFilterOperators.eq, value: group.code }),
  };
  const records = useQuery({
    queryKey: recordQueryKeys.boardColumn(scope, filter),
    queryFn: ({ signal }) =>
      limitedSearch(signal, () =>
        searchRecordCards({
          ...scope,
          filters: [...(scope.filters ?? []), filter],
          includeTotal: true,
          pageSize: boardColumnPageSize,
          signal,
        }),
      ),
    // A changed search keeps the cards in place until its own arrive.
    placeholderData: keepPreviousData,
    staleTime: overviewStaleTimeMs,
  });
  const items = records.data?.items ?? [];
  const total = records.data?.total_count ?? items.length;
  // Records without a value are worth a column only when there are some.
  if (group === unsetGroup && !records.error && items.length === 0) return null;
  const title = group === unsetGroup ? t('explorer.board.unset') : group.label;
  return (
    <Box
      aria-label={t('explorer.board.columnLabel', { count: total, title })}
      component="section"
      sx={{
        bgcolor: 'action.hover',
        borderRadius: 1,
        display: 'flex',
        flexDirection: 'column',
        flexShrink: 0,
        gap: 1,
        p: 1.5,
        width: boardColumnWidth,
      }}
    >
      <Box sx={{ alignItems: 'center', display: 'flex', gap: 1 }}>
        <Typography
          component="h3"
          sx={{ flexGrow: 1, overflowWrap: 'anywhere' }}
          variant="subtitle2"
        >
          {title}
        </Typography>
        {records.data && <Chip label={formatCount(total)} size="small" />}
      </Box>
      <ApiErrorAlert error={records.error} />
      {records.isPending && (
        <LoadingSpinner label={t('explorer.board.loading', { title })} />
      )}
      {records.data && items.length === 0 && (
        <Typography color="textSecondary" variant="body2">
          {t('explorer.board.empty')}
        </Typography>
      )}
      <Box
        component="ul"
        sx={{ display: 'grid', gap: 1, listStyle: 'none', m: 0, p: 0 }}
      >
        {items.map((record) => (
          <Paper
            component="li"
            key={record.id}
            sx={{ overflowWrap: 'anywhere', p: 1.5 }}
            variant="outlined"
          >
            <RecordDisplayCell
              contextCodes={contextCodes}
              onOpenPanel={onOpenPanel}
              record={record}
            />
          </Paper>
        ))}
      </Box>
      {total > items.length && (
        <Typography color="textSecondary" variant="caption">
          {t('explorer.board.more', {
            shown: formatCount(items.length),
            total: formatCount(total),
          })}
        </Typography>
      )}
    </Box>
  );
};

/**
 * The results as a board: a column for each value of `field`, with the
 * records the current search finds that hold it, and a last column for
 * those without a value. Cards open records as table rows do. The board
 * reads; a record changes column when its field is edited on the record.
 */
export const ExplorerBoard = ({
  contextCodes,
  field,
  onOpenPanel,
  scope,
}: {
  /** The selected context followed by its ancestors. */
  contextCodes: readonly string[];
  field: BoardGroupField;
  onOpenPanel?: OpenRecordPanel;
  /** The search the table would show. */
  scope: RecordSearchScope;
}) => {
  const { t } = useTranslation();
  return (
    <Box
      aria-label={t('explorer.board.label', { field: field.label })}
      component="section"
      sx={{
        alignItems: 'flex-start',
        display: 'flex',
        gap: 2,
        overflowX: 'auto',
        p: 2,
      }}
    >
      {([...field.options, unsetGroup] satisfies Group[]).map((group) => (
        <BoardColumn
          contextCodes={contextCodes}
          field={field}
          group={group}
          key={group === unsetGroup ? unsetGroup : `option:${group.code}`}
          onOpenPanel={onOpenPanel}
          scope={scope}
        />
      ))}
    </Box>
  );
};
