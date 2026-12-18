import { useQuery } from '@tanstack/react-query';
import {
  Alert,
  Box,
  LinearProgress,
  MenuItem,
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
import { useMemo, useState, type ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import { getAgentUsage, type AgentUsage, type AgentUsageCounts } from './api';
import { recentUsageMonths } from './agentUsageMonths';
import {
  agentBudgetWarningPercent,
  agentUsageMonthFieldWidth,
  agentUsageMonthsShown,
} from './constants';
import { workspaceQueryKeys } from './queryKeys';
import { ApiErrorAlert } from '../../components/ApiErrorAlert';
import { Detail, DetailList } from '../../components/DetailList';
import { EmptyState } from '../../components/EmptyState';
import { LoadingState } from '../../components/LoadingState';
import { percentOf } from '../../components/percentOf';
import { personName } from '../../components/personName';
import { AgentIcon } from '../../components/systemIcons';
import { useNumberFormat } from '../../numbers/useNumberFormat';
import { formatCalendarMonth } from '../../time/instantFormat';
import { useInstantFormat } from '../../time/useInstantFormat';

const BudgetProgress = ({ usage }: { usage: AgentUsage }) => {
  const { t } = useTranslation();
  const { format } = useNumberFormat();
  if (usage.budget_tokens === null)
    return (
      <Typography color="textSecondary" variant="body2">
        {t('workspace.agentUsage.noBudget')}
      </Typography>
    );
  const percent = percentOf(usage.used_tokens, usage.budget_tokens);
  const reached = usage.used_tokens >= usage.budget_tokens;
  return (
    <Stack spacing={1}>
      <Typography id="agent-token-budget" variant="body2">
        {t('workspace.agentUsage.budget', {
          used: format(usage.used_tokens, { style: 'count' }),
          budget: format(usage.budget_tokens, { style: 'count' }),
        })}
      </Typography>
      <LinearProgress
        aria-label={t('workspace.agentUsage.budgetLabel')}
        aria-describedby="agent-token-budget"
        color={
          reached
            ? 'error'
            : percent >= agentBudgetWarningPercent
              ? 'warning'
              : 'primary'
        }
        value={percent}
        variant="determinate"
      />
      {reached ? (
        <Alert severity="error">
          {t('workspace.agentUsage.budgetReached')}
        </Alert>
      ) : (
        percent >= agentBudgetWarningPercent && (
          <Alert severity="warning">
            {t('workspace.agentUsage.budgetNearlyReached')}
          </Alert>
        )
      )}
    </Stack>
  );
};

/** One row of usage counts, after its leading cell. */
const CountCells = ({ counts }: { counts: AgentUsageCounts }) => {
  const { format } = useNumberFormat();
  const count = (value: number) => format(value, { style: 'count' });
  return (
    <>
      <TableCell align="right">{count(counts.runs)}</TableCell>
      <TableCell align="right">{count(counts.model_calls)}</TableCell>
      <TableCell align="right">{count(counts.input_tokens)}</TableCell>
      <TableCell align="right">{count(counts.output_tokens)}</TableCell>
      <TableCell align="right">{count(counts.tool_calls)}</TableCell>
    </>
  );
};

const UsageTable = ({
  caption,
  heading,
  rows,
}: {
  caption: string;
  heading: string;
  rows: { key: string; label: ReactNode; counts: AgentUsageCounts }[];
}) => {
  const { t } = useTranslation();
  return (
    <Paper sx={{ overflowX: 'auto' }} variant="outlined">
      <Table aria-label={caption} size="small">
        <TableHead>
          <TableRow>
            <TableCell>{heading}</TableCell>
            <TableCell align="right">
              {t('workspace.agentUsage.runs')}
            </TableCell>
            <TableCell align="right">
              {t('workspace.agentUsage.modelCalls')}
            </TableCell>
            <TableCell align="right">
              {t('workspace.agentUsage.inputTokens')}
            </TableCell>
            <TableCell align="right">
              {t('workspace.agentUsage.outputTokens')}
            </TableCell>
            <TableCell align="right">
              {t('workspace.agentUsage.toolCalls')}
            </TableCell>
          </TableRow>
        </TableHead>
        <TableBody>
          {rows.map((row) => (
            <TableRow key={row.key}>
              <TableCell sx={{ overflowWrap: 'anywhere' }}>
                {row.label}
              </TableCell>
              <CountCells counts={row.counts} />
            </TableRow>
          ))}
        </TableBody>
      </Table>
    </Paper>
  );
};

const UsageReport = ({
  current,
  usage,
}: {
  /** Whether the report is of this month, which the budget applies to. */
  current: boolean;
  usage: AgentUsage;
}) => {
  const { t } = useTranslation();
  const { format } = useNumberFormat();
  const count = (value: number) => format(value, { style: 'count' });
  const { totals } = usage;
  return (
    <Stack spacing={2.5}>
      {current && <BudgetProgress usage={usage} />}
      {totals.runs === 0 && totals.model_calls === 0 ? (
        <Paper variant="outlined">
          <EmptyState
            icon={AgentIcon}
            title={t('workspace.agentUsage.empty')}
          />
        </Paper>
      ) : (
        <>
          <DetailList>
            <Detail label={t('workspace.agentUsage.runs')}>
              {count(totals.runs)}
            </Detail>
            <Detail label={t('workspace.agentUsage.modelCalls')}>
              {count(totals.model_calls)}
              {totals.failed_model_calls > 0 && (
                <Typography
                  color="textSecondary"
                  component="span"
                  sx={{ ml: 1 }}
                  variant="body2"
                >
                  {t('workspace.agentUsage.failedModelCalls', {
                    count: totals.failed_model_calls,
                  })}
                </Typography>
              )}
            </Detail>
            <Detail label={t('workspace.agentUsage.inputTokens')}>
              {count(totals.input_tokens)}
            </Detail>
            <Detail label={t('workspace.agentUsage.outputTokens')}>
              {count(totals.output_tokens)}
            </Detail>
            <Detail label={t('workspace.agentUsage.totalTokens')}>
              {count(usage.used_tokens)}
            </Detail>
            <Detail label={t('workspace.agentUsage.toolCalls')}>
              {count(totals.tool_calls)}
            </Detail>
          </DetailList>
          <Typography component="h3" variant="subtitle1">
            {t('workspace.agentUsage.byMember')}
          </Typography>
          <UsageTable
            caption={t('workspace.agentUsage.byMember')}
            heading={t('workspace.agentUsage.member')}
            rows={usage.users.map((user) => ({
              key: user.user_id,
              label: personName(
                user.display_name,
                user.email ?? t('workspace.agentUsage.unknownMember'),
              ),
              counts: user,
            }))}
          />
          <Typography component="h3" variant="subtitle1">
            {t('workspace.agentUsage.byModel')}
          </Typography>
          <UsageTable
            caption={t('workspace.agentUsage.byModel')}
            heading={t('workspace.agentUsage.model')}
            rows={usage.models.map((model) => ({
              key: model.model,
              label: model.model,
              counts: model,
            }))}
          />
        </>
      )}
    </Stack>
  );
};

/** The agent's monthly usage and token budget, for agent managers. */
export const WorkspaceAgentUsage = () => {
  const { t } = useTranslation();
  const { locale } = useInstantFormat();
  const months = useMemo(() => recentUsageMonths(agentUsageMonthsShown), []);
  const [month, setMonth] = useState(months[0]);
  const usage = useQuery({
    queryKey: workspaceQueryKeys.agentUsage(month),
    queryFn: () => getAgentUsage(month),
  });
  return (
    <Stack component="section" spacing={2} sx={{ mt: 5 }}>
      <Typography component="h2" variant="h6">
        {t('workspace.agentUsage.title')}
      </Typography>
      <Typography color="textSecondary">
        {t('workspace.agentUsage.description')}
      </Typography>
      <Box sx={{ pt: 1 }}>
        <TextField
          label={t('workspace.agentUsage.month')}
          onChange={(event) => setMonth(event.target.value)}
          select
          size="small"
          sx={{ width: agentUsageMonthFieldWidth }}
          value={month}
        >
          {months.map((option) => (
            <MenuItem key={option} value={option}>
              {formatCalendarMonth(option, locale)}
            </MenuItem>
          ))}
        </TextField>
      </Box>
      {usage.isPending && (
        <LoadingState>{t('workspace.agentUsage.loading')}</LoadingState>
      )}
      <ApiErrorAlert error={usage.error} />
      {usage.data && (
        <UsageReport current={month === months[0]} usage={usage.data} />
      )}
    </Stack>
  );
};
