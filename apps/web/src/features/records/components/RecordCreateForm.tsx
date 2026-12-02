import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import {
  forwardRef,
  useImperativeHandle,
  useMemo,
  useRef,
  useState,
} from 'react';
import type { ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import { findDefaultContextId } from '../../contexts/defaultContext';
import {
  QueuedFileUploadsContext,
  useQueuedFileUploads,
  type QueuedFiles,
} from '../../files/queuedFileUploads';
import { ApiRequestError } from '../../../api/request';
import {
  createRecord,
  createRecords,
  type BlueprintWithAttributes,
  type RecordBatchCreate,
  type ViewDefinition,
} from '../api';
import {
  failedRelatedOperation,
  useStagedIncoming,
} from '../useStagedIncoming';
import { StagedIncomingContext } from '../../views/stagedIncoming';
import { RecordForm, type RecordFormHandle } from './RecordForm';
import { invalidateRecordSearches } from '../invalidateRecord';
import { relationshipValueInputs } from '../relationshipFormValues';
import { invalidFileReferencesCode } from '../../files/constants';
import { useToast } from '../../../components/useToast';
import { blueprintByCodeOptions } from '../queryOptions';
import { contextListOptions } from '../../contexts/queryOptions';
import { recordBatchOperations } from '../constants';
import { draftEditors } from '../../drafts/constants';

/** The record the API returns after creating it. */
export type CreatedRecord = Awaited<ReturnType<typeof createRecord>>;

/** Whether a batch save failed on one of the related records, not the new one. */
const relatedFailure = (error: unknown) =>
  failedRelatedOperation(error) !== undefined;

export type RecordCreateFormHandle = {
  /** Empties the form for the next record, keeping the blueprint. */
  reset: () => void;
};

type RecordCreateFormProps = {
  /** The blueprint to create a record of; undefined lets the user choose. */
  blueprintCode?: string;
  /** The user may choose another blueprint; called with undefined to go back. */
  onBlueprintCodeChange?: (code: string | undefined) => void;
  lockedBlueprint?: boolean;
  /** Values the form starts with, as the form holds them, by attribute code. */
  initialValues?: Record<string, string>;
  /** Places the fields instead of the blueprint's detail view. */
  layout?: ViewDefinition;
  /** Keeps a session draft of the entered values, as the create page does. */
  keepDraft?: boolean;
  guardUnsavedChanges?: boolean;
  addAnotherLabel?: string;
  submitLabel?: string;
  /** Shown above the fields, inside the form. */
  children?: ReactNode;
  /** Extra buttons placed before Cancel in the form's action bar. */
  extraActions?: ReactNode;
  /** The created record; the form has cleared its draft and staged rows. */
  onCreated: (record: CreatedRecord, options: { addAnother: boolean }) => void;
  onCancel: () => void;
  /** A failed save, such as a unique value another record already holds. */
  onCreateError?: (error: Error) => void;
  /** Overrides the loaded blueprint, such as one the caller already has. */
  blueprint?: BlueprintWithAttributes;
};

/**
 * Enters and creates a new record: uploads its queued files, creates the
 * records staged to link to it in the same batch, and refreshes searches.
 * The create page and the quick-create drawer share it.
 */
export const RecordCreateForm = forwardRef<
  RecordCreateFormHandle,
  RecordCreateFormProps
>(
  (
    {
      blueprintCode,
      onBlueprintCodeChange,
      lockedBlueprint = false,
      initialValues,
      layout,
      keepDraft = false,
      guardUnsavedChanges = false,
      addAnotherLabel,
      submitLabel,
      children,
      extraActions,
      onCreated,
      onCancel,
      onCreateError,
      blueprint: givenBlueprint,
    },
    ref,
  ) => {
    const { t } = useTranslation();
    const client = useQueryClient();
    const { show } = useToast();
    const recordFormRef = useRef<RecordFormHandle>(null);
    // A new key starts an empty form for the next record.
    const [formKey, setFormKey] = useState(0);
    const loaded = useQuery({
      ...blueprintByCodeOptions(blueprintCode ?? ''),
      enabled: Boolean(blueprintCode) && !givenBlueprint,
    });
    const blueprint = givenBlueprint
      ? { data: givenBlueprint, error: null, isLoading: false }
      : loaded;
    // Another blueprint or version may not have the same file attributes.
    const queuedFiles = useQueuedFileUploads(
      blueprint.data &&
        `${blueprint.data.blueprint.id}:${blueprint.data.blueprint.version}`,
    );
    const contexts = useQuery(contextListOptions());
    const defaultContextId = findDefaultContextId(contexts.data) ?? undefined;
    const create = useMutation({
      // Callers say which record was created instead of the generic notice.
      meta: { toast: false },
      mutationFn: async ({
        values,
        relationships,
        files,
        recordId,
        related,
      }: {
        values: Parameters<typeof createRecord>[0]['values'];
        relationships: {
          attribute_code: string;
          target_record_ids: string[];
        }[];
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
              {
                op: recordBatchOperations.create,
                record_id: recordId,
                ...input,
              },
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
        onCreateError?.(error);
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
        if (addAnother) reset();
        onCreated(record, { addAnother });
      },
    });
    const stagedIncoming = useStagedIncoming({
      blueprint: blueprint.data,
      contextId: defaultContextId ?? null,
      disabled: create.isPending,
      error: create.error,
    });
    const reset = () => {
      queuedFiles.clear();
      setFormKey((key) => key + 1);
    };
    useImperativeHandle(ref, () => ({ reset }));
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
      <QueuedFileUploadsContext value={queuedFiles.queue}>
        <StagedIncomingContext value={stagedIncoming.value}>
          <RecordForm
            addAnotherLabel={addAnotherLabel}
            blueprint={blueprint.data}
            contextId={defaultContextId}
            draft={
              keepDraft && blueprint.data
                ? {
                    editor: draftEditors.recordCreate,
                    resource: [blueprint.data.blueprint.id],
                    source: String(blueprint.data.blueprint.version),
                  }
                : undefined
            }
            defaultContextId={defaultContextId}
            // A related record's failure is shown on its row.
            error={
              blueprint.error ??
              (relatedFailure(create.error) ? null : create.error)
            }
            extraActions={extraActions}
            guardUnsavedChanges={guardUnsavedChanges}
            initialValues={initialValues}
            key={formKey}
            // A background refresh must not disable the fields being filled in.
            isLoadingBlueprint={blueprint.isLoading}
            isSubmitting={create.isPending}
            layout={layout}
            lockedBlueprint={lockedBlueprint}
            onCancel={onCancel}
            onChangeBlueprint={
              onBlueprintCodeChange &&
              (() => {
                // The values and files chosen for the old blueprint are discarded.
                queuedFiles.clear();
                stagedIncoming.reset();
                setFormKey((key) => key + 1);
                onBlueprintCodeChange(undefined);
              })
            }
            onLoadBlueprint={onBlueprintCodeChange}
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
                ? (submitLabel ?? t('records.createRecord'))
                : t('records.loadBlueprint')
            }
          >
            {children}
          </RecordForm>
        </StagedIncomingContext>
      </QueuedFileUploadsContext>
    );
  },
);
