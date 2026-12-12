import { Button } from '@mui/material';
import type { UseNavigateResult } from '@tanstack/react-router';
import { toast } from '../../components/toast';
import i18n from '../../i18n';
import { failedRunCount, failedRunResults, type ExtensionRun } from './schemas';
import { useRunWatchStore } from './runWatchStore';
import { extensionRunPagePath, extensionRunStatuses } from './constants';

type Navigate = UseNavigateResult<string>;

// Toasts render outside the router, so actions navigate through a function
// captured by a component that is inside it.
const viewRunAction = (runId: string, navigate: Navigate) => (
  <Button
    color="inherit"
    onClick={() =>
      void navigate({
        to: extensionRunPagePath,
        params: { runId },
      })
    }
    size="small"
  >
    {i18n.t('extensionRuns.viewRun')}
  </Button>
);

/** Tracks a newly started run and tells the user where to follow it. */
export const notifyRunStarted = (
  runId: string,
  navigate: Navigate,
  recordIds: readonly string[] = [],
) => {
  useRunWatchStore.getState().watch(runId, recordIds);
  toast.info(i18n.t('extensionRuns.started'), {
    action: viewRunAction(runId, navigate),
  });
};

/** Announces a watched run's terminal execution status. */
export const notifyRunFinished = (run: ExtensionRun, navigate: Navigate) => {
  const action = viewRunAction(run.id, navigate);
  if (run.status === extensionRunStatuses.completed) {
    // A completed run can still have failed some of its records.
    const failed = failedRunCount(run.progress);
    const reason = failedRunResults(run.progress).find(
      (result) => result.message,
    )?.message;
    if (failed === 0)
      toast.success(i18n.t('extensionRuns.finished'), { action });
    else if (reason)
      toast.warning(
        i18n.t('extensionRuns.finishedWithFailuresReason', {
          count: failed,
          reason,
        }),
        { action },
      );
    else
      toast.warning(
        i18n.t('extensionRuns.finishedWithFailures', { count: failed }),
        { action },
      );
  } else if (run.status === extensionRunStatuses.cancelled)
    toast.info(i18n.t('extensionRuns.cancelledNotice'), { action });
  // The extension's own explanation is shown as it wrote it.
  else if (run.failure_message)
    toast.error(
      i18n.t('extensionRuns.failedNoticeWithReason', {
        reason: run.failure_message,
      }),
      { action },
    );
  else toast.error(i18n.t('extensionRuns.failedNotice'), { action });
};
