import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { LoadingSpinner } from '../../components/LoadingState';
import { QueryErrorNotice } from '../../components/QueryErrorNotice';
import {
  cancelRecordImport,
  getRecordImport,
  getRecordImportOptions,
} from './api';
import {
  RECORD_IMPORT_POLL_MS,
  recordImportStatuses,
  workingRecordImportStatuses,
} from './constants';
import { recordImportQueryKeys } from './queryKeys';
import type { RecordImport } from './schemas';
import { RecordImportMappingSection } from './RecordImportMappingSection';
import { RecordImportProgressSection } from './RecordImportProgressSection';

/** One import: its mapping while it can change, then its progress and result. */
export const RecordImportDetail = ({
  blueprint,
  importId,
  onImportChange,
}: {
  blueprint: string;
  importId: string;
  onImportChange: (importId: string | undefined) => void;
}) => {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const recordImport = useQuery({
    queryKey: recordImportQueryKeys.detail(importId),
    queryFn: ({ signal }) => getRecordImport(importId, signal),
    // A worker moves it along; read it again until it settles.
    refetchInterval: (query) =>
      query.state.data &&
      workingRecordImportStatuses.includes(query.state.data.status)
        ? RECORD_IMPORT_POLL_MS
        : false,
  });
  const options = useQuery({
    queryKey: recordImportQueryKeys.options(blueprint),
    queryFn: ({ signal }) => getRecordImportOptions(blueprint, signal),
  });
  const update = (next: RecordImport) => {
    queryClient.setQueryData(recordImportQueryKeys.detail(next.id), next);
    void queryClient.invalidateQueries({
      queryKey: recordImportQueryKeys.list(blueprint),
    });
  };
  const cancel = useMutation({
    mutationFn: () => cancelRecordImport(importId),
    onSuccess: update,
  });
  const failed = recordImport.error ?? options.error;
  if (failed)
    return (
      <QueryErrorNotice
        error={failed}
        isRetrying={recordImport.isRefetching || options.isRefetching}
        onRetry={() => {
          void recordImport.refetch();
          void options.refetch();
        }}
      />
    );
  if (!recordImport.data || !options.data)
    return <LoadingSpinner label={t('recordImports.loading')} />;
  const current = recordImport.data;
  const mappingEditable =
    current.status === recordImportStatuses.uploaded ||
    current.status === recordImportStatuses.previewed;
  return (
    <>
      {mappingEditable && (
        <RecordImportMappingSection
          // A new preview's mapping restarts the draft.
          key={`${current.id}:${JSON.stringify(current.mapping)}`}
          // Discarding a file before it imports anything leaves the page.
          onCancel={() =>
            cancel.mutate(undefined, {
              onSuccess: () => onImportChange(undefined),
            })
          }
          onPreviewStarted={update}
          options={options.data}
          recordImport={current}
        />
      )}
      {!mappingEditable && !current.phase && (
        <RecordImportProgressSection
          cancelError={cancel.error}
          cancelling={cancel.isPending}
          onCancel={() => cancel.mutate()}
          onDone={() => onImportChange(undefined)}
          onStarted={update}
          recordImport={current}
        />
      )}
      {current.phase && (
        <RecordImportProgressSection
          cancelError={cancel.error}
          cancelling={cancel.isPending}
          onCancel={() => cancel.mutate()}
          onDone={() => onImportChange(undefined)}
          onStarted={update}
          recordImport={current}
        />
      )}
    </>
  );
};
