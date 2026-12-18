import {
  createContext,
  useCallback,
  useContext,
  useMemo,
  useState,
} from 'react';
import { useTranslation } from 'react-i18next';
import type { NewFileAttributeValue } from '../records/api';
import { ApiRequestError } from '../../api/request';
import { uploadStagedFiles } from './api';
import { invalidFileReferencesCode } from './constants';
import {
  fileInfectedCode,
  retryWhileScanning,
  scanErrorFileId,
} from '../../api/fileScanWait';
import type { PendingFile } from './usePendingFileUploads';
import { errorMessage } from '../../api/errors';

/** Files chosen before their record exists, keyed by attribute code. */
export type QueuedFiles = Readonly<Record<string, readonly PendingFile[]>>;

type QueuedFileUploads = {
  pending: QueuedFiles;
  update: (
    attributeCode: string,
    change: (items: PendingFile[]) => PendingFile[],
  ) => void;
};

/** Lets file editors queue files that upload when the record is created. */
export const QueuedFileUploadsContext = createContext<QueuedFileUploads | null>(
  null,
);

export const useQueuedFileUploadsContext = () =>
  useContext(QueuedFileUploadsContext);

const noQueuedFiles: Record<string, PendingFile[]> = {};

/**
 * Holds files queued for a record that does not exist yet. Changing `scope`,
 * such as choosing another blueprint, discards the queue.
 */
export const useQueuedFileUploads = (scope: string | undefined) => {
  const { t } = useTranslation();
  const uploadFailed = t('files.uploadFailed');
  const [state, setState] = useState<{
    scope: string | undefined;
    pending: Record<string, PendingFile[]>;
  }>({ scope, pending: {} });
  const pending = state.scope === scope ? state.pending : noQueuedFiles;
  const update = useCallback(
    (attributeCode: string, change: (items: PendingFile[]) => PendingFile[]) =>
      setState((current) => {
        const base = current.scope === scope ? current.pending : {};
        return {
          scope,
          pending: {
            ...base,
            [attributeCode]: change(base[attributeCode] ?? []),
          },
        };
      }),
    [scope],
  );
  const queue = useMemo(() => ({ pending, update }), [pending, update]);
  /**
   * Uploads each queued file that is not staged yet, one at a time, for the
   * blueprint whose record is about to be created. Staged files keep their
   * ID, so a later attempt does not upload them again; failed files keep
   * their error so they can be retried or removed. Returns the file lists to
   * create the record with and the files that failed, with why.
   */
  const stageQueued = async (
    files: QueuedFiles,
    blueprintId: string,
    contextId: string | null,
  ) => {
    const failed: { filename: string; message?: string }[] = [];
    const staged: NewFileAttributeValue[] = [];
    for (const [attributeCode, items] of Object.entries(files)) {
      const fileIds: string[] = [];
      const change = (id: string, next: Partial<PendingFile>) =>
        update(attributeCode, (queued) =>
          queued.map((item) => (item.id === id ? { ...item, ...next } : item)),
        );
      for (const item of items) {
        if (item.stagedFileId) {
          fileIds.push(item.stagedFileId);
          continue;
        }
        // Zero means "not started", so an upload never reports less than 1.
        change(item.id, { error: undefined, progress: 1 });
        try {
          const result = await uploadStagedFiles({
            blueprintId,
            attributeCode,
            contextId,
            files: [item.file],
            onProgress: (progress) =>
              change(item.id, { progress: Math.max(1, progress) }),
          });
          const stagedFileId = result.files[0].id;
          fileIds.push(stagedFileId);
          // Staged files read as ready again and can still be removed.
          change(item.id, { progress: 0, stagedFileId });
        } catch (error) {
          const message =
            error instanceof Error ? errorMessage(error) : undefined;
          failed.push({ filename: item.file.name, message });
          change(item.id, { error: message ?? uploadFailed, progress: 0 });
        }
      }
      if (fileIds.length > 0)
        staged.push({
          attribute_code: attributeCode,
          context_id: contextId,
          file_ids: fileIds,
        });
    }
    return { failed, staged };
  };
  /** Changes every queued item staged as `fileId`. */
  const updateStaged = (fileId: string, next: Partial<PendingFile>) =>
    setState((current) => ({
      ...current,
      pending: Object.fromEntries(
        Object.entries(current.pending).map(([code, items]) => [
          code,
          items.map((item) =>
            item.stagedFileId === fileId ? { ...item, ...next } : item,
          ),
        ]),
      ),
    }));
  /**
   * Saves with the staged files, waiting while the server still checks one
   * of them for malware. A file the check rejected keeps the error, so it
   * can be removed.
   */
  const saveOnceScanned = async <T>(
    staged: NewFileAttributeValue[],
    save: (staged: NewFileAttributeValue[]) => Promise<T>,
  ): Promise<T> => {
    let scanning: string | null = null;
    try {
      return await retryWhileScanning(
        () => save(staged),
        (fileId) => {
          if (scanning) updateStaged(scanning, { scanning: false });
          scanning = fileId;
          if (fileId) updateStaged(fileId, { scanning: true });
        },
      );
    } catch (error) {
      const infectedFileId = scanErrorFileId(error, fileInfectedCode);
      if (infectedFileId)
        updateStaged(infectedFileId, { error: errorMessage(error as Error) });
      throw error;
    }
  };
  /** Uploads every queued file again, such as after its staging expired. */
  const forgetStaged = () =>
    setState((current) => ({
      ...current,
      pending: Object.fromEntries(
        Object.entries(current.pending).map(([code, items]) => [
          code,
          items.map((item) => ({ ...item, stagedFileId: undefined })),
        ]),
      ),
    }));
  /**
   * Uploads the queued files, then saves the record claiming them. When any
   * upload fails nothing is saved, and the error says what `failureMessage`
   * makes of the failed files; the queue keeps each to retry or remove.
   */
  const saveWithQueued = async <T>({
    blueprintId,
    contextId,
    failureMessage,
    files,
    save,
  }: {
    blueprintId: string;
    contextId: string | null;
    failureMessage: (failed: { count: number; files: string }) => string;
    files: QueuedFiles;
    save: (staged: NewFileAttributeValue[]) => Promise<T>;
  }): Promise<T> => {
    const { failed, staged } = await stageQueued(files, blueprintId, contextId);
    if (failed.length > 0)
      throw new Error(
        failureMessage({
          count: failed.length,
          files: failed
            .map(({ filename, message }) =>
              message ? `${filename} (${message})` : filename,
            )
            .join(', '),
        }),
      );
    try {
      return await saveOnceScanned(staged, save);
    } catch (error) {
      // Staged files that can no longer be claimed, such as after their
      // upload expired, upload again on the next attempt.
      if (
        error instanceof ApiRequestError &&
        error.code === invalidFileReferencesCode
      )
        forgetStaged();
      throw error;
    }
  };
  /** Empties the queue, such as after its files were created with a record. */
  const clear = () => setState({ scope, pending: {} });
  return { queue, stageQueued, saveWithQueued, forgetStaged, clear };
};
