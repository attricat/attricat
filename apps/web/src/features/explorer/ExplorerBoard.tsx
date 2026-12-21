import { Feedback, KeyboardSensor } from '@dnd-kit/dom';
import {
  DragDropProvider,
  useDragOperation,
  useDraggable,
  useDroppable,
} from '@dnd-kit/react';
import {
  Box,
  Chip,
  IconButton,
  Paper,
  Typography,
  useTheme,
} from '@mui/material';
import {
  keepPreviousData,
  useMutation,
  useQuery,
  useQueryClient,
} from '@tanstack/react-query';
import { GripVerticalIcon } from 'lucide-react';
import { memo, useMemo } from 'react';
import { useTranslation } from 'react-i18next';
import { ApiErrorAlert } from '../../components/ApiErrorAlert';
import { dropTargetOutline } from '../../components/dragStyles';
import { LoadingSpinner } from '../../components/LoadingState';
import { dragAnnouncementPlugins } from '../../components/dragAccessibility';
import { useNumberFormat } from '../../numbers/useNumberFormat';
import { accessTargetKinds, capabilities } from '../auth/capabilities';
import { useAccess } from '../auth/useCan';
import {
  searchRecordCards,
  updateRecord,
  type RecordItem,
  type RecordSearchScope,
} from '../records/api';
import { StatusOptionChip } from '../records/components/StatusOptionChip';
import { statusColor } from '../records/status';
import { attributeFilterOperators } from '../records/constants';
import {
  invalidateRecord,
  invalidateRecordSearches,
} from '../records/invalidateRecord';
import { recordQueryKeys } from '../records/queryKeys';
import { fetchLatestRecordFields } from '../records/latestRecordFields';
import { fieldSaveRequest } from '../records/recordFieldSaves';
import { contextDisplayLabel } from '../records/recordDisplay';
import type { BoardGroupField, BoardGroupOption } from './boardGrouping';
import {
  boardColumnGap,
  boardColumnPageSize,
  boardColumnWidth,
  overviewStaleTimeMs,
} from './constants';
import { RecordDisplayCell, type OpenRecordPanel } from './ExplorerTableCells';
import { limitedSearch } from './limitedSearch';

/** The column of records whose grouping field has no value. */
const unsetGroup = 'unset' as const;
type Group = BoardGroupOption | typeof unsetGroup;

/** The value the records of a column hold; `null` for those without one. */
const groupValue = (group: Group) => (group === unsetGroup ? null : group.code);
const columnId = (group: Group) =>
  group === unsetGroup ? unsetGroup : `option:${group.code}`;
const groupFilter = (field: BoardGroupField, value: string | null) => ({
  field: field.code,
  ...(value === null
    ? { operator: attributeFilterOperators.isSet, value: false }
    : { operator: attributeFilterOperators.eq, value }),
});

type CardsPage = Awaited<ReturnType<typeof searchRecordCards>>;
/** A card being moved: its record and the value of the column it is in. */
type CardMove = { record: RecordItem; from: string | null };

const BoardCard = memo(function BoardCard({
  contextCodes,
  draggable,
  from,
  onOpenPanel,
  record,
}: {
  contextCodes: readonly string[];
  /** Whether the card can be moved to another column. */
  draggable: boolean;
  from: string | null;
  onOpenPanel?: OpenRecordPanel;
  record: RecordItem;
}) {
  const { t } = useTranslation();
  const data = useMemo(() => ({ record, from }), [record, from]);
  const { handleRef, isDragSource, ref } = useDraggable<CardMove>({
    id: record.id,
    data,
    disabled: !draggable,
  });
  return (
    <Paper
      component="li"
      ref={ref}
      sx={{
        alignItems: 'flex-start',
        boxShadow: isDragSource ? 3 : 0,
        display: 'flex',
        gap: 0.5,
        overflowWrap: 'anywhere',
        p: 1.5,
        ...(draggable && { pl: 0.5 }),
      }}
      variant="outlined"
    >
      {draggable && (
        <IconButton
          aria-label={t('explorer.board.dragCard', {
            record: contextDisplayLabel(
              record.display,
              record.id,
              contextCodes,
            ),
          })}
          ref={handleRef}
          size="small"
          sx={{
            cursor: isDragSource ? 'grabbing' : 'grab',
            // Lines the grip up with the first line of the label.
            my: -0.75,
            touchAction: 'none',
          }}
        >
          <GripVerticalIcon />
        </IconButton>
      )}
      <Box sx={{ flexGrow: 1, minWidth: 0 }}>
        <RecordDisplayCell
          contextCodes={contextCodes}
          onOpenPanel={onOpenPanel}
          record={record}
        />
      </Box>
    </Paper>
  );
});

const BoardColumn = ({
  contextCodes,
  contextId,
  field,
  group,
  onOpenPanel,
  scope,
}: {
  contextCodes: readonly string[];
  contextId: string | undefined;
  field: BoardGroupField;
  group: Group;
  onOpenPanel?: OpenRecordPanel;
  scope: RecordSearchScope;
}) => {
  const { t } = useTranslation();
  const { format } = useNumberFormat();
  const formatCount = (count: number) => format(count, { style: 'count' });
  const value = groupValue(group);
  const filter = groupFilter(field, value);
  // A value is cleared on the record, where what it then inherits shows.
  const acceptsFrom = (from: string | null) =>
    value !== null && from !== value && field.canMove(from, value);
  const { isDropTarget, ref } = useDroppable({
    id: columnId(group),
    // Asked of the card itself, so a drop is right from the first key press.
    accept: (source) => acceptsFrom((source.data as CardMove).from),
  });
  const dragged = useDragOperation<CardMove>().source?.data;
  // Columns the dragged card cannot go to step back; its own stays.
  const dimmed =
    dragged !== undefined &&
    dragged.from !== value &&
    !acceptsFrom(dragged.from);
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
  // A write grant may cover only some records, as in the table's row menus.
  const writable = useAccess(
    capabilities.recordsWrite,
    accessTargetKinds.record,
    items.map((record) => record.id),
  );
  // Records without a value are worth a column only when there are some.
  if (group === unsetGroup && !records.error && items.length === 0) return null;
  const title = group === unsetGroup ? t('explorer.board.unset') : group.label;
  return (
    <Box
      aria-label={t('explorer.board.columnLabel', { count: total, title })}
      component="section"
      ref={ref}
      sx={{
        bgcolor: 'action.hover',
        borderRadius: 1,
        display: 'flex',
        flexDirection: 'column',
        flexShrink: 0,
        gap: 1,
        opacity: (theme) => (dimmed ? theme.palette.action.disabledOpacity : 1),
        outline: isDropTarget ? dropTargetOutline : 'none',
        p: 1.5,
        width: boardColumnWidth,
      }}
    >
      <Box sx={{ alignItems: 'center', display: 'flex', gap: 1 }}>
        <Typography
          component="h3"
          sx={{
            flexGrow: 1,
            minWidth: 0,
            overflowWrap: 'anywhere',
            '& .MuiChip-root': { height: 'auto' },
            '& .MuiChip-label': { whiteSpace: 'normal', py: 0.5 },
          }}
          variant="subtitle2"
        >
          {group !== unsetGroup && statusColor(group.color) ? (
            <StatusOptionChip label={title} color={group.color} />
          ) : (
            title
          )}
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
          <BoardCard
            contextCodes={contextCodes}
            draggable={contextId !== undefined && writable.can(record.id)}
            from={value}
            key={record.id}
            onOpenPanel={onOpenPanel}
            record={record}
          />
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
 * those without a value. Cards open records as table rows do. Someone who
 * may change records moves a card to another column to save that column's
 * value on its record; a status moves only along its declared transitions.
 */
export const ExplorerBoard = ({
  contextCodes,
  contextId,
  field,
  onOpenPanel,
  scope,
}: {
  /** The selected context followed by its ancestors. */
  contextCodes: readonly string[];
  /** The context a moved card's value is saved in, once it is known. */
  contextId: string | undefined;
  field: BoardGroupField;
  onOpenPanel?: OpenRecordPanel;
  /** The search the table would show. */
  scope: RecordSearchScope;
}) => {
  const { t } = useTranslation();
  const theme = useTheme();
  const client = useQueryClient();
  const columnKey = (value: string | null) =>
    recordQueryKeys.boardColumn(scope, groupFilter(field, value));
  const move = useMutation({
    // The card in its new column says the save worked.
    meta: { toast: false },
    mutationFn: async ({ record, from, to }: CardMove & { to: string }) => {
      // A card is only dragged once the context is known.
      const savedIn = contextId ?? null;
      // A card carries no version of its record, and a status changes only
      // against the version it was read at.
      const latest = await fetchLatestRecordFields(client, record.id, savedIn);
      // Someone moved the record since the card was listed: leave it where
      // they put it, and list every column again to show where that is.
      if ((latest.savedFields[field.code] ?? '') !== (from ?? ''))
        return invalidateRecordSearches(client);
      await updateRecord(record.id, {
        expected_updated_at: latest.updatedAt,
        ...fieldSaveRequest(
          [field.attribute],
          { [field.code]: to },
          latest.savedFields,
          savedIn,
        ),
      });
    },
    // The card shows in its new column while the save runs.
    onMutate: async ({ record, from, to }) => {
      const source = columnKey(from);
      const target = columnKey(to);
      await Promise.all(
        [source, target].map((queryKey) => client.cancelQueries({ queryKey })),
      );
      const before = [source, target].map(
        (queryKey) =>
          [queryKey, client.getQueryData<CardsPage>(queryKey)] as const,
      );
      const change = (
        queryKey: typeof source,
        items: (items: RecordItem[]) => RecordItem[],
        count: number,
      ) =>
        client.setQueryData<CardsPage>(
          queryKey,
          (page) =>
            page && {
              ...page,
              items: items(page.items),
              ...(page.total_count != null && {
                total_count: page.total_count + count,
              }),
            },
        );
      change(source, (items) => items.filter(({ id }) => id !== record.id), -1);
      change(target, (items) => [record, ...items], 1);
      return { before };
    },
    onError: (_error, _move, context) => {
      for (const [queryKey, page] of context?.before ?? [])
        client.setQueryData(queryKey, page);
    },
    // Only the two columns the card was in can have changed; other searches
    // are marked stale with the record.
    onSettled: async (_saved, _error, { record, from, to }) => {
      await invalidateRecord(client, record.id);
      await Promise.all(
        [from, to].map((value) =>
          client.refetchQueries({ queryKey: columnKey(value) }),
        ),
      );
    },
  });
  const columns = useMemo(
    () => new Map(field.options.map((option) => [columnId(option), option])),
    [field.options],
  );
  // dnd-kit announces IDs in English by default; announce the column the
  // card is over in the user's language instead.
  const plugins = useMemo(() => {
    const announced = dragAnnouncementPlugins({
      // A card over no column it can go to stays in its own.
      describe: (_id, targetId) => ({
        column:
          (targetId && columns.get(targetId)?.label) ??
          t('explorer.board.ownColumn'),
      }),
      messages: {
        cancel: 'explorer.board.cardDragCancel',
        end: 'explorer.board.cardDragEnd',
        instructions: 'explorer.board.cardDragInstructions',
        over: 'explorer.board.cardDragOver',
        start: 'explorer.board.cardDragStart',
      },
      t,
    });
    // A dropped card leaves its column at once, and dnd-kit never finishes
    // the drag of a card that goes while it animates back.
    return <T,>(defaults: T[]) =>
      announced(defaults).map((plugin) =>
        plugin === Feedback
          ? (Feedback.configure({ dropAnimation: null }) as T)
          : plugin,
      );
  }, [columns, t]);
  // An arrow key takes the card one column over.
  const columnStep =
    boardColumnWidth + Number.parseFloat(theme.spacing(boardColumnGap));
  const sensors = useMemo(
    () =>
      <T,>(defaults: T[]) =>
        defaults.map((sensor) =>
          sensor === KeyboardSensor
            ? (KeyboardSensor.configure({
                offset: { x: columnStep, y: 0 },
              }) as T)
            : sensor,
        ),
    [columnStep],
  );
  return (
    <>
      <ApiErrorAlert error={move.error} sx={{ m: 2, mb: 0 }} />
      <DragDropProvider<CardMove>
        onDragStart={() => move.reset()}
        onDragEnd={({ canceled, operation: { source, target } }) => {
          const to = target && columns.get(String(target.id))?.code;
          if (!canceled && source?.data && to)
            move.mutate({ ...source.data, to });
        }}
        plugins={plugins}
        sensors={sensors}
      >
        <Box
          aria-label={t('explorer.board.label', { field: field.label })}
          component="section"
          sx={{
            // Columns are as tall as the tallest, so a card dragged
            // sideways from far down a long column still lands in a short one.
            alignItems: 'stretch',
            display: 'flex',
            gap: boardColumnGap,
            overflowX: 'auto',
            p: 2,
          }}
        >
          {([...field.options, unsetGroup] satisfies Group[]).map((group) => (
            <BoardColumn
              contextCodes={contextCodes}
              contextId={contextId}
              field={field}
              group={group}
              key={columnId(group)}
              onOpenPanel={onOpenPanel}
              scope={scope}
            />
          ))}
        </Box>
      </DragDropProvider>
    </>
  );
};
