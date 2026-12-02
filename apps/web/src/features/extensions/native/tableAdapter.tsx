import {
  Box,
  Table,
  TableBody,
  TableCell,
  TableHead,
  TablePagination,
  TableRow,
  TableSortLabel,
  Typography,
} from '@mui/material';
import { useMemo, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { type AdapterProps, text } from './adapterSupport';

const tablePageSize = 50;

type Column = {
  key: string;
  label: string;
  align?: 'start' | 'end';
  sortable?: boolean;
};

type Row = { id: string; cells: Record<string, string | number | null> };

const compareCells = (left: unknown, right: unknown) => {
  if (left === right) return 0;
  if (left === null || left === undefined) return 1;
  if (right === null || right === undefined) return -1;
  if (typeof left === 'number' && typeof right === 'number')
    return left - right;
  return String(left).localeCompare(String(right));
};

/** Rows arrive as data, so the host sorts and pages them itself. */
export const TableAdapter = ({ props, emit, listens }: AdapterProps) => {
  const { t } = useTranslation();
  const columns = (props.columns as Column[] | undefined) ?? [];
  const rows = useMemo(
    () => (props.rows as Row[] | undefined) ?? [],
    [props.rows],
  );
  const [sort, setSort] = useState<{ key: string; descending: boolean }>();
  const [page, setPage] = useState(0);
  const sorted = useMemo(() => {
    if (!sort) return rows;
    const ordered = [...rows].sort((left, right) =>
      compareCells(left.cells[sort.key], right.cells[sort.key]),
    );
    return sort.descending ? ordered.reverse() : ordered;
  }, [rows, sort]);
  // A shorter list can end before the page the user was on.
  const shownPage = Math.min(
    page,
    Math.max(0, Math.ceil(sorted.length / tablePageSize) - 1),
  );
  const visible = sorted.slice(
    shownPage * tablePageSize,
    (shownPage + 1) * tablePageSize,
  );
  const interactive = listens('rowPress');
  return (
    <Box sx={{ overflowX: 'auto' }}>
      <Table aria-label={text(props.label)} size="small">
        <TableHead>
          <TableRow>
            {columns.map((column) => (
              <TableCell
                align={column.align === 'end' ? 'right' : 'left'}
                key={column.key}
              >
                {column.sortable ? (
                  <TableSortLabel
                    active={sort?.key === column.key}
                    direction={
                      sort?.key === column.key && sort.descending
                        ? 'desc'
                        : 'asc'
                    }
                    onClick={() =>
                      setSort((current) => ({
                        key: column.key,
                        descending:
                          current?.key === column.key && !current.descending,
                      }))
                    }
                  >
                    {column.label}
                  </TableSortLabel>
                ) : (
                  column.label
                )}
              </TableCell>
            ))}
          </TableRow>
        </TableHead>
        <TableBody>
          {visible.length === 0 ? (
            <TableRow>
              <TableCell colSpan={Math.max(columns.length, 1)}>
                <Typography color="textSecondary" variant="body2">
                  {text(props.emptyText) ?? t('extensions.native.tableEmpty')}
                </Typography>
              </TableCell>
            </TableRow>
          ) : (
            visible.map((row) => (
              <TableRow
                hover={interactive}
                key={row.id}
                onClick={
                  interactive
                    ? () => emit('rowPress', { id: row.id })
                    : undefined
                }
                onKeyDown={
                  interactive
                    ? (event) => {
                        if (event.key === 'Enter' || event.key === ' ') {
                          event.preventDefault();
                          emit('rowPress', { id: row.id });
                        }
                      }
                    : undefined
                }
                sx={interactive ? { cursor: 'pointer' } : undefined}
                tabIndex={interactive ? 0 : undefined}
              >
                {columns.map((column) => (
                  <TableCell
                    align={column.align === 'end' ? 'right' : 'left'}
                    key={column.key}
                  >
                    {row.cells[column.key] ?? ''}
                  </TableCell>
                ))}
              </TableRow>
            ))
          )}
        </TableBody>
      </Table>
      {sorted.length > tablePageSize && (
        <TablePagination
          component="div"
          count={sorted.length}
          onPageChange={(_, next) => setPage(next)}
          page={shownPage}
          rowsPerPage={tablePageSize}
          rowsPerPageOptions={[tablePageSize]}
        />
      )}
    </Box>
  );
};
