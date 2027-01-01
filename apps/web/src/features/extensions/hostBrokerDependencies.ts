import type { UseNavigateResult } from '@tanstack/react-router';
import { downloadUrl } from '../../components/downloadUrl';
import { notifyRunStarted } from '../extension-runs/runNotifications';
import { useActionDialogStore } from './actionDialogStore';
import type { BrokerDependencies } from './extensionBroker';

/** Downloads through a host-owned link; the frame never receives the URL. */
export const downloadArtifact = (url: string) => downloadUrl(url);

/**
 * What the host gives an extension's requests, whether it runs in a frame
 * or as native UI. The caller adds how to read the current context.
 */
export const hostBrokerDependencies = ({
  contribution,
  initialContext,
  navigate,
  queryClient,
}: Pick<
  BrokerDependencies,
  'contribution' | 'initialContext' | 'queryClient'
> & {
  navigate: UseNavigateResult<string>;
}): Omit<BrokerDependencies, 'currentContext'> => ({
  contribution,
  initialContext,
  navigateToRecord: (recordId, tab) =>
    navigate({
      to: '/records/$recordId',
      params: { recordId },
      search: { tab },
    }),
  queryClient,
  actionSearch: useActionDialogStore.getState().dialog?.search,
  closeActionDialog: useActionDialogStore.getState().close,
  onRunStarted: (runId, recordIds) =>
    notifyRunStarted(runId, navigate, recordIds),
  downloadArtifact,
});
