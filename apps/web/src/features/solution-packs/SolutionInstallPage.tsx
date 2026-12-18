import {
  Alert,
  AlertTitle,
  Box,
  Button,
  LinearProgress,
  Stack,
  Typography,
} from '@mui/material';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import {
  CircleCheckIcon,
  CircleDashedIcon,
  CircleSlashIcon,
  CircleXIcon,
  LoaderCircleIcon,
  PackagePlusIcon,
  RotateCcwIcon,
  Undo2Icon,
} from 'lucide-react';
import { useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { apiErrorText, type ApiErrorCode } from '../../api/errors';
import { ApiErrorAlert } from '../../components/ApiErrorAlert';
import { LoadingState } from '../../components/LoadingState';
import { PageContainer } from '../../components/PageContainer';
import { PageHeader } from '../../components/PageHeader';
import { percentOf } from '../../components/percentOf';
import { QueryErrorNotice } from '../../components/QueryErrorNotice';
import { RouterButton } from '../../components/RouterLink';
import { SectionPaper } from '../../components/SectionPaper';
import { StatusChip, type StatusChipStyle } from '../../components/StatusChip';
import { SolutionPackIcon } from '../../components/systemIcons';
import { startInstall } from './api';
import { solutionPackQueryKeys } from './queryKeys';
import { installOptions, isInstalling, planOptions } from './queryOptions';
import type { Install, InstallPack } from './schemas';
import {
  blockedExtensionStatus,
  configurationMismatchReason,
} from './constants';
import { SolutionPlanSummary } from './SolutionPlanSummary';
import { UndoSolutionDialog } from './UndoSolutionDialog';

const packStateStyles: Record<InstallPack['state'], StatusChipStyle> = {
  completed: { color: 'success', icon: CircleCheckIcon },
  failed: { color: 'error', icon: CircleXIcon },
  installing: { color: 'info', icon: LoaderCircleIcon },
  pending: { color: 'default', icon: CircleDashedIcon },
  skipped: { color: 'default', icon: CircleSlashIcon },
  undone: { color: 'default', icon: Undo2Icon },
};

/** A later pack brings extensions nobody has seen the permissions of yet. */
const reviewNeededErrorCode =
  'solution_pack_install_review_needed' satisfies ApiErrorCode;

const PackProgress = ({
  pack,
  state = pack.state,
}: {
  pack: InstallPack;
  state?: InstallPack['state'];
}) => {
  const { t } = useTranslation();
  const label = t('solutions.progressOf', { name: pack.name });
  return (
    <Box component="li" sx={{ py: 1.5 }}>
      <Stack
        direction="row"
        spacing={2}
        sx={{ alignItems: 'center', justifyContent: 'space-between' }}
      >
        <Typography>{pack.name}</Typography>
        <StatusChip
          label={t(`solutions.packStates.${state}`)}
          size="small"
          style={packStateStyles[state]}
        />
      </Stack>
      {state === 'installing' && (
        <LinearProgress
          aria-label={label}
          sx={{ mt: 1 }}
          value={percentOf(pack.completed_steps, pack.total_steps)}
          // Until it is planned, how much there is to do is unknown.
          variant={pack.total_steps > 0 ? 'determinate' : 'indeterminate'}
        />
      )}
    </Box>
  );
};

/** The plan a person accepts by installing, or why it cannot go ahead. */
const InstallReview = ({
  install,
  onStart,
  startError,
  starting,
}: {
  install: Install;
  onStart: () => void;
  startError: Error | null;
  starting: boolean;
}) => {
  const { t } = useTranslation();
  const [first, ...later] = install.packs;
  const plan = useQuery({
    ...planOptions(first?.plan_id ?? ''),
    enabled: Boolean(first?.plan_id),
  });
  const target = install.packs.at(-1);
  if (plan.isPending)
    return <LoadingState delayed>{t('solutions.loading')}</LoadingState>;
  if (!plan.data || !target)
    return (
      <QueryErrorNotice
        error={plan.error}
        isRetrying={plan.isFetching}
        onRetry={() => void plan.refetch()}
      />
    );
  const unmetExtensions = plan.data.extension_requirements.filter(
    ({ status }) => status === blockedExtensionStatus,
  );
  const changeOptions = (
    <RouterButton
      params={{ packId: target.pack_id }}
      to="/manage/solutions/$packId"
    >
      {t('solutions.changeOptions')}
    </RouterButton>
  );
  if (!plan.data.ready)
    return (
      <SectionPaper>
        <Alert severity="error">
          <AlertTitle>{t('solutions.conflictTitle')}</AlertTitle>
          {t('solutions.conflictDescription', { prefix: first?.prefix })}
          <Box component="ul" sx={{ mb: 0, mt: 1, pl: 3 }}>
            {plan.data.conflicts.map(({ logical_key, resource_kind }) => (
              <li key={`${resource_kind}:${logical_key}`}>{logical_key}</li>
            ))}
            {unmetExtensions.map(({ extension_id, reason_code }) => (
              <li key={extension_id}>
                {t(
                  reason_code === configurationMismatchReason
                    ? 'solutions.extensionConfigured'
                    : 'solutions.extensionUnmet',
                  { extension: extension_id },
                )}
              </li>
            ))}
          </Box>
        </Alert>
        <Box sx={{ mt: 2 }}>{changeOptions}</Box>
      </SectionPaper>
    );
  return (
    <SectionPaper>
      {later.length > 0 && (
        <Typography component="h2" sx={{ mb: 1 }} variant="h6">
          {first?.name}
        </Typography>
      )}
      <SolutionPlanSummary plan={plan.data} />
      {later.length > 0 && (
        <Typography sx={{ mt: 2 }}>
          {t('solutions.thenInstalls', {
            names: later.map(({ name }) => name).join(', '),
          })}
        </Typography>
      )}
      <Typography color="textSecondary" sx={{ mt: 2 }} variant="body2">
        {t('solutions.canUndo')}
      </Typography>
      <ApiErrorAlert error={startError} sx={{ mt: 2 }} />
      <Stack
        direction="row"
        spacing={1}
        sx={{ flexWrap: 'wrap', mt: 2.5, rowGap: 1 }}
      >
        <Button
          disabled={starting}
          onClick={onStart}
          startIcon={<PackagePlusIcon />}
          variant="contained"
        >
          {t('solutions.install')}
        </Button>
        {changeOptions}
      </Stack>
    </SectionPaper>
  );
};

/** What a later pack adds, shown once the packs before it are in place. */
const PausedPackReview = ({ planId }: { planId: string }) => {
  const { t } = useTranslation();
  const plan = useQuery(planOptions(planId));
  if (plan.data) return <SolutionPlanSummary plan={plan.data} />;
  if (plan.isPending)
    return <LoadingState delayed>{t('solutions.loading')}</LoadingState>;
  return (
    <QueryErrorNotice
      error={plan.error}
      isRetrying={plan.isFetching}
      onRetry={() => void plan.refetch()}
    />
  );
};

/** Reviews an install, follows it while it runs, and shows how it ended. */
export const SolutionInstallPage = ({ installId }: { installId: string }) => {
  const { t } = useTranslation();
  const client = useQueryClient();
  const query = useQuery(installOptions(installId));
  const start = useMutation({
    mutationFn: startInstall,
    meta: { toast: false },
    onSuccess: (started) =>
      client.setQueryData(solutionPackQueryKeys.install(installId), started),
  });
  const [undoing, setUndoing] = useState(false);
  const install = query.data;
  const running = isInstalling(install);
  const finishedPacks = install?.packs.filter(
    ({ state }) => state === 'completed',
  ).length;
  // Each finished pack adds blueprints, navigation, and extensions, which
  // pages all over the app have cached.
  useEffect(() => {
    if (finishedPacks)
      void client.invalidateQueries({
        predicate: ({ queryKey }) =>
          queryKey[0] !== solutionPackQueryKeys.all[0],
      });
    if (finishedPacks && !running) {
      void client.invalidateQueries({
        queryKey: solutionPackQueryKeys.catalog(),
      });
      void client.invalidateQueries({
        queryKey: solutionPackQueryKeys.applications(),
      });
    }
  }, [client, finishedPacks, running]);
  const target = install?.packs.at(-1);
  const undone = install?.packs.some(({ state }) => state === 'undone');
  // The last pack that got anywhere; undoing it takes the others along.
  const undoTarget = install?.packs
    .filter(({ application_id, state }) => application_id && state !== 'undone')
    .at(-1)?.application_id;
  const pausedPack =
    install?.diagnostic_code === reviewNeededErrorCode && !undone
      ? install.packs.find(
          ({ plan_id, application_id }) => plan_id && !application_id,
        )
      : undefined;
  const undoButton = undoTarget && !running && (
    <Button
      onClick={() => setUndoing(true)}
      startIcon={<Undo2Icon />}
      variant="outlined"
    >
      {t('solutions.undo')}
    </Button>
  );
  return (
    <PageContainer maxWidth="md">
      <PageHeader
        actions={
          <RouterButton to="/manage/solutions">
            {t('solutions.backToSolutions')}
          </RouterButton>
        }
        icon={SolutionPackIcon}
        title={target?.name ?? t('solutions.title')}
      />
      <Box sx={{ mt: 3 }}>
        <QueryErrorNotice
          error={query.error}
          isRetrying={query.isFetching}
          onRetry={() => void query.refetch()}
        />
        {query.isPending && (
          <LoadingState delayed>{t('solutions.loading')}</LoadingState>
        )}
      </Box>
      {install?.state === 'review' && (
        <InstallReview
          install={install}
          onStart={() => start.mutate(install.id)}
          startError={start.error}
          starting={start.isPending}
        />
      )}
      {install && install.state !== 'review' && (
        <SectionPaper>
          <Box role="status">
            <Typography component="h2" variant="h6">
              {t(
                undone
                  ? 'solutions.undoneTitle'
                  : pausedPack
                    ? 'solutions.waitingForReview'
                    : `solutions.installStates.${install.state}`,
              )}
            </Typography>
          </Box>
          {running && (
            <Typography color="textSecondary">
              {t('solutions.canLeave')}
            </Typography>
          )}
          <Box component="ul" sx={{ listStyle: 'none', m: 0, p: 0 }}>
            {install.packs.map((pack) => (
              <PackProgress
                key={pack.pack_id}
                pack={pack}
                state={pack === pausedPack ? 'pending' : undefined}
              />
            ))}
          </Box>
          {install.diagnostic_code && !undone && (
            <Alert
              severity={running || pausedPack ? 'warning' : 'error'}
              sx={{ mt: 1 }}
            >
              {apiErrorText({
                code: install.diagnostic_code,
                details: install.diagnostic_details,
                message: install.diagnostic_message ?? '',
              })}
              {running && ` ${t('solutions.retrying')}`}
            </Alert>
          )}
          {pausedPack?.plan_id && (
            <Box sx={{ mt: 2 }}>
              <PausedPackReview planId={pausedPack.plan_id} />
            </Box>
          )}
          <ApiErrorAlert error={start.error} sx={{ mt: 2 }} />
          {!running && !undone && (
            <Stack
              direction="row"
              spacing={1}
              sx={{ flexWrap: 'wrap', mt: 2, rowGap: 1 }}
            >
              {install.state === 'failed' && (
                <Button
                  disabled={start.isPending}
                  onClick={() => start.mutate(install.id)}
                  startIcon={
                    pausedPack ? <PackagePlusIcon /> : <RotateCcwIcon />
                  }
                  variant="contained"
                >
                  {t(
                    pausedPack
                      ? 'solutions.continueInstalling'
                      : 'solutions.tryAgain',
                  )}
                </Button>
              )}
              {install.state === 'completed' && (
                <RouterButton to="/explore" variant="contained">
                  {t('solutions.openExplorer')}
                </RouterButton>
              )}
              {install.state === 'completed' && target?.application_id && (
                <RouterButton
                  params={{ applicationId: target.application_id }}
                  to="/manage/solutions/installed/$applicationId"
                  variant="outlined"
                >
                  {t('solutions.nextSteps')}
                </RouterButton>
              )}
              {undoButton}
            </Stack>
          )}
        </SectionPaper>
      )}
      {undoTarget && undoing && (
        <UndoSolutionDialog
          applicationId={undoTarget}
          onClose={() => setUndoing(false)}
        />
      )}
    </PageContainer>
  );
};
