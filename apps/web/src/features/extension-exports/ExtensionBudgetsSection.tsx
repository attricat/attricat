import {
  Button,
  Paper,
  Stack,
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableRow,
  TextField,
  Typography,
} from '@mui/material';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { clearBudget, listBudgets, setBudget } from './api';
import { extensionExportQueryKeys } from './queryKeys';
import type { HostPermissionBudget } from './schemas';
import { ActionsHeaderCell } from '../../components/ActionsHeaderCell';
import { isUnavailable } from '../../api/queryRetries';
import { ApiErrorAlert } from '../../components/ApiErrorAlert';
import { EmptyValue } from '../../components/EmptyValue';

const BudgetRow = ({
  budget,
  canManage,
  extensionId,
}: {
  budget: HostPermissionBudget;
  canManage: boolean;
  extensionId: string;
}) => {
  const { t } = useTranslation();
  const client = useQueryClient();
  const declared = budget.declared;
  const [requests, setRequests] = useState(
    String(budget.lowered?.requests ?? declared?.requests ?? ''),
  );
  const [perSeconds, setPerSeconds] = useState(
    String(budget.lowered?.per_seconds ?? declared?.per_seconds ?? ''),
  );
  const refresh = () =>
    client.invalidateQueries({
      queryKey: extensionExportQueryKeys.budgets(extensionId),
    });
  const save = useMutation({
    mutationFn: () =>
      setBudget(extensionId, budget.host_permission_id, {
        requests: Number(requests),
        per_seconds: Number(perSeconds),
      }),
    onSuccess: refresh,
  });
  const reset = useMutation({
    mutationFn: () => clearBudget(extensionId, budget.host_permission_id),
    onSuccess: () => {
      // The inputs go back to the declared budget the reset restores.
      setRequests(String(declared?.requests ?? ''));
      setPerSeconds(String(declared?.per_seconds ?? ''));
      return refresh();
    },
  });
  // Each mutation keeps its last failure, so clear the other one's before
  // one runs and only the newest failure is shown.
  const lower = () => {
    reset.reset();
    save.mutate();
  };
  const restoreDeclared = () => {
    save.reset();
    reset.mutate();
  };
  const describe = (limit: { requests: number; per_seconds: number }) =>
    t('extensionExports.budgetRate', {
      requests: limit.requests,
      seconds: limit.per_seconds,
    });
  return (
    <TableRow>
      <TableCell>{budget.host_permission_id}</TableCell>
      <TableCell>
        {declared ? describe(declared) : t('extensionExports.sharedBudget')}
      </TableCell>
      <TableCell>
        {budget.lowered ? describe(budget.lowered) : <EmptyValue />}
        <ApiErrorAlert error={save.error ?? reset.error} sx={{ mt: 1 }} />
      </TableCell>
      <TableCell>
        {canManage && declared && (
          <Stack
            component="form"
            direction="row"
            spacing={1}
            onSubmit={(event) => {
              event.preventDefault();
              lower();
            }}
          >
            <TextField
              label={t('extensionExports.requests')}
              type="number"
              value={requests}
              onChange={(event) => setRequests(event.target.value)}
            />
            <TextField
              label={t('extensionExports.perSeconds')}
              type="number"
              value={perSeconds}
              onChange={(event) => setPerSeconds(event.target.value)}
            />
            <Button disabled={save.isPending} type="submit">
              {t('extensionExports.lower')}
            </Button>
            {budget.lowered && (
              <Button disabled={reset.isPending} onClick={restoreDeclared}>
                {t('extensionExports.resetBudget')}
              </Button>
            )}
          </Stack>
        )}
      </TableCell>
    </TableRow>
  );
};

/** Request budgets of the extension's host permissions; operators may lower them. */
export const ExtensionBudgetsSection = ({
  canManage,
  extensionId,
}: {
  canManage: boolean;
  extensionId: string;
}) => {
  const { t } = useTranslation();
  const budgets = useQuery({
    queryKey: extensionExportQueryKeys.budgets(extensionId),
    queryFn: () => listBudgets(extensionId),
  });
  if (isUnavailable(budgets)) return <ApiErrorAlert error={budgets.error} />;
  if (!budgets.data?.length) return null;
  return (
    <Paper sx={{ p: 4 }}>
      <Typography component="h2" variant="h6">
        {t('extensionExports.budgets')}
      </Typography>
      <Typography color="textSecondary" sx={{ mb: 1 }} variant="body2">
        {t('extensionExports.budgetsDescription')}
      </Typography>
      <Table size="small">
        <TableHead>
          <TableRow>
            <TableCell>{t('extensionExports.hostPermission')}</TableCell>
            <TableCell>{t('extensionExports.declaredBudget')}</TableCell>
            <TableCell>{t('extensionExports.loweredBudget')}</TableCell>
            <ActionsHeaderCell />
          </TableRow>
        </TableHead>
        <TableBody>
          {budgets.data.map((budget) => (
            <BudgetRow
              budget={budget}
              canManage={canManage}
              extensionId={extensionId}
              // A release declaring another budget starts its inputs over.
              key={`${budget.host_permission_id}:${budget.declared?.requests}:${budget.declared?.per_seconds}`}
            />
          ))}
        </TableBody>
      </Table>
    </Paper>
  );
};
