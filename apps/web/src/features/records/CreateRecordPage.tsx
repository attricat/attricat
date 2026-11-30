import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { Button } from '@mui/material';
import { useMemo, useRef, useState } from 'react';
import { useCanGoBack, useNavigate, useRouter } from '@tanstack/react-router';
import { useTranslation } from 'react-i18next';
import { findDefaultContextId } from '../contexts/defaultContext';
import { draftEditors } from '../drafts/constants';
import {
  QueuedFileUploadsContext,
  useQueuedFileUploads,
  type QueuedFiles,
} from '../files/queuedFileUploads';
import { ApiRequestError } from '../../api/request';
import { createRecord, createRecords, type RecordBatchCreate } from './api';
import { recordBatchErrorDetailsSchema } from './schemas';
import { useStagedIncoming } from './useStagedIncoming';
import { StagedIncomingContext } from '../views/stagedIncoming';
import { RecordForm, type RecordFormHandle } from './components/RecordForm';
import { RecordPage } from './components/RecordPage';
import { invalidateRecordSearches } from './invalidateRecord';
import { relationshipValueInputs } from './recordForm';
import { invalidFileReferencesCode } from '../files/constants';
import { useToast } from '../../components/useToast';
import { blueprintByCodeOptions } from './queryOptions';
import { contextListOptions } from '../contexts/queryOptions';
import { RELATIONSHIP_ID_JOINER, relationshipPickerModes } from './constants';
import { addPickerCreatedRecord } from '../explorer/relationshipPickerStorage';

/** Whether a batch save failed on one of the related records, not the new one. */
const relatedFailure = (error: unknown) => {
  if (!(error instanceof ApiRequestError)) return false;
  const details = recordBatchErrorDetailsSchema.safeParse(error.details);
  return details.success && details.data.operation_index > 0;
};

export const CreateRecordPage = ({
  search,
}: {
  search: {
    blueprint?: string;
    locked?: boolean;
    relationshipPicker?: string;
    relationshipPickerMode?: (typeof relationshipPickerModes)[keyof typeof relationshipPickerModes];
    values?: Record<string, string[]>;
  };
}) => {
  const { t } = useTranslation();
  const client = useQueryClient();
  const navigate = useNavigate({ from: '/records/new' });
  const router = useRouter();
  const canGoBack = useCanGoBack();
  const { show } = useToast();
  const recordFormRef = useRef<RecordFormHandle>(null);
  // A new key starts an empty form for the next record.
  const [formKey, setFormKey] = useState(0);
  // The chosen blueprint lives in the URL so a refresh reloads the same form
  // and can offer its saved draft.
  const blueprintCode = search.blueprint;
  // Opened from a relationship picker's Explorer tab: the new record is
  // selected there, and the form starts from the picker's facet values.
  const pickerToken = search.relationshipPicker;
  const initialValues = useMemo(
    () =>
      Object.fromEntries(
        Object.entries(search.values ?? {}).map(([code, ids]) => [
          code,
          ids.join(RELATIONSHIP_ID_JOINER),
        ]),
      ),
    [search.values],
  );
  const returnToPicker = () => {
    if (canGoBack) {
      router.history.back();
      return;
    }
    void navigate({
      to: '/',
      search: {
        blueprint: blueprintCode,
        locked: true,
        relationshipPicker: pickerToken,
        relationshipPickerMode:
          search.relationshipPickerMode ?? relationshipPickerModes.many,
      },
    });
  };
  const blueprint = useQuery({
    ...blueprintByCodeOptions(blueprintCode ?? ''),
    enabled: Boolean(blueprintCode),
  });
  // Another blueprint or version may not have the same file attributes.
  const queuedFiles = useQueuedFileUploads(
    blueprint.data &&
      `${blueprint.data.blueprint.id}:${blueprint.data.blueprint.version}`,
  );
  const contexts = useQuery(contextListOptions());
  const defaultContextId = findDefaultContextId(contexts.data) ?? undefined;
  const create = useMutation({
    // Says which record was created instead of the generic notice.
    meta: { toast: false },
    mutationFn: async ({
      values,
      relationships,
      files,
      recordId,
      related,
    }: {
      values: Parameters<typeof createRecord>[0]['values'];
      relationships: { attribute_code: string; target_record_ids: string[] }[];
      files: QueuedFiles;
      addAnother: boolean;
      /** The ID the staged related records link to. */
      recordId: string;
      /** Records linking to the new one, created with it. */
      related: RecordBatchCreate[];
    }) => {
      const resolved = blueprint.data;
      if (!resolved) throw new Error(t('records.chooseBeforeCreate'));
      if (!defaultContextId)
        throw new Error(t('records.defaultContextUnavailable'));
      // Files upload first, so a record whose schema requires a file is
      // created with it. If any fails, nothing is created and the queue
      // keeps each file to retry or remove.
      const staged = await queuedFiles.stageQueued(
        files,
        resolved.blueprint.id,
        defaultContextId,
      );
      if (staged.failed.length > 0)
        throw new Error(
          t('files.uploadBeforeCreateFailed', {
            count: staged.failed.length,
            files: staged.failed
              .map(({ filename, message }) =>
                message ? `${filename} (${message})` : filename,
              )
              .join(', '),
          }),
        );
      const input = {
        blueprint: {
          code: resolved.blueprint.code,
          version: resolved.blueprint.version,
        },
        values: [
          ...values.map((value) => ({
            ...value,
            context_id: defaultContextId,
          })),
          ...relationshipValueInputs(relationships, defaultContextId),
        ],
        files: staged.staged,
      };
      try {
        if (related.length === 0) return await createRecord(input);
        // One transaction: the record and the records linking to it are
        // created together, or none is.
        const result = await createRecords({
          operations: [
            { op: 'create', record_id: recordId, ...input },
            ...related,
          ],
        });
        return result.operations[0].record;
      } catch (error) {
        // Staged files that can no longer be claimed, such as after their
        // upload expired, upload again on the next attempt.
        if (
          error instanceof ApiRequestError &&
          error.code === invalidFileReferencesCode
        )
          queuedFiles.forgetStaged();
        throw error;
      }
    },
    onError: (error) => {
      // The failing row may be out of sight, such as in another tab.
      if (relatedFailure(error))
        show({
          message: t('records.stagedRowsNeedAttention'),
          severity: 'error',
        });
    },
    onSuccess: (record, { addAnother }) => {
      recordFormRef.current?.clearDraft();
      stagedIncoming.reset();
      void invalidateRecordSearches(client);
      if (pickerToken) {
        addPickerCreatedRecord(pickerToken, record.id);
        show({
          message: t('records.recordCreatedForPicker'),
          severity: 'success',
        });
        if (addAnother) {
          queuedFiles.clear();
          setFormKey((key) => key + 1);
        } else returnToPicker();
        return;
      }
      const openRecord = () =>
        void navigate({
          to: '/records/$recordId',
          params: { recordId: record.id },
        });
      if (!addAnother) {
        show({ message: t('records.recordCreated'), severity: 'success' });
        openRecord();
        return;
      }
      queuedFiles.clear();
      setFormKey((key) => key + 1);
      show({
        action: (
          <Button color="inherit" onClick={openRecord} size="small">
            {t('records.openRecord')}
          </Button>
        ),
        message: t('records.recordCreated'),
        severity: 'success',
      });
    },
  });
  const stagedIncoming = useStagedIncoming({
    blueprint: blueprint.data,
    contextId: defaultContextId ?? null,
    disabled: create.isPending,
    error: create.error,
  });
  const relatedDraft = useMemo(
    () => ({ value: stagedIncoming.draft, restore: stagedIncoming.restore }),
    [stagedIncoming.draft, stagedIncoming.restore],
  );
  // Finds the first row needing attention and focuses its first cell.
  const revealStagedRow = (rowKey: string) =>
    requestAnimationFrame(() => {
      const row = document.querySelector<HTMLElement>(
        `[data-staged-row="${CSS.escape(rowKey)}"]`,
      );
      row?.scrollIntoView?.({ block: 'center' });
      row?.querySelector<HTMLElement>('input:not([type="hidden"])')?.focus();
    });
  return (
    <RecordPage
      blueprint={blueprint.data?.blueprint}
      fullWidth
      title={t('records.createRecord')}
    >
      <QueuedFileUploadsContext value={queuedFiles.queue}>
        <StagedIncomingContext value={stagedIncoming.value}>
          <RecordForm
            addAnotherLabel={t('records.createAndAddAnother')}
            blueprint={blueprint.data}
            contextId={defaultContextId}
            draft={
              blueprint.data && {
                editor: draftEditors.recordCreate,
                resource: [blueprint.data.blueprint.id],
                source: String(blueprint.data.blueprint.version),
              }
            }
            defaultContextId={defaultContextId}
            // A related record's failure is shown on its row.
            error={
              blueprint.error ??
              (relatedFailure(create.error) ? null : create.error)
            }
            guardUnsavedChanges
            initialValues={initialValues}
            key={formKey}
            // A background refresh must not disable the fields being filled in.
            isLoadingBlueprint={blueprint.isLoading}
            isSubmitting={create.isPending}
            lockedBlueprint={search.locked}
            onChangeBlueprint={() => {
              // The values and files chosen for the old blueprint are discarded.
              queuedFiles.clear();
              stagedIncoming.reset();
              setFormKey((key) => key + 1);
              void navigate({
                replace: true,
                search: { ...search, blueprint: undefined },
              });
            }}
            onCancel={() =>
              pickerToken
                ? returnToPicker()
                : canGoBack
                  ? router.history.back()
                  : void navigate({ to: '/' })
            }
            onLoadBlueprint={(code) =>
              void navigate({
                replace: true,
                search: { ...search, blueprint: code },
              })
            }
            onSubmit={({ values, relationships, addAnother }) => {
              let related: ReturnType<typeof stagedIncoming.creates>;
              try {
                related = stagedIncoming.creates();
              } catch {
                show({
                  message: t('views.incomingTable.stagedUnavailable'),
                  severity: 'error',
                });
                return;
              }
              if ('invalidRowKey' in related) {
                show({
                  message: t('records.stagedRowsNeedAttention'),
                  severity: 'error',
                });
                revealStagedRow(related.invalidRowKey);
                return;
              }
              create.mutate({
                values,
                relationships,
                files: queuedFiles.queue.pending,
                addAnother,
                recordId: stagedIncoming.parentId,
                related: related.operations,
              });
            }}
            relatedDraft={relatedDraft}
            ref={recordFormRef}
            submitLabel={
              blueprint.data
                ? t('records.createRecord')
                : t('records.loadBlueprint')
            }
          />
        </StagedIncomingContext>
      </QueuedFileUploadsContext>
    </RecordPage>
  );
};
