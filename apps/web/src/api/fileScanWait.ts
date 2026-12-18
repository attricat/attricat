import { z } from 'zod';
import type { ApiErrorCode } from './errors';
import { ApiRequestError } from './request';

/** API error code for a file still waiting for its malware scan. */
export const fileScanPendingCode = 'file_scan_pending' satisfies ApiErrorCode;
/** API error code for a file the malware scan rejected. */
export const fileInfectedCode = 'file_infected' satisfies ApiErrorCode;
/** How often a save waiting for staged files' malware scans tries again. */
export const SCAN_WAIT_INTERVAL = 1_000;
/** How long a save waits for staged files' malware scans before failing. */
export const MAX_SCAN_WAIT = 120_000;

/** `details` of an error about one file held back by its malware scan. */
const scannedFileDetailsSchema = z.object({ file_id: z.string() });

/** The file an API error with `code` names, if it is such an error. */
export const scanErrorFileId = (error: unknown, code: string) => {
  if (!(error instanceof ApiRequestError) || error.code !== code) return null;
  return (
    scannedFileDetailsSchema.safeParse(error.details).data?.file_id ?? null
  );
};

const wait = (milliseconds: number) =>
  new Promise((resolve) => window.setTimeout(resolve, milliseconds));

/**
 * Runs `attempt`, and again every `SCAN_WAIT_INTERVAL` while the server says
 * a file it uses is still being checked for malware, for up to
 * `MAX_SCAN_WAIT`. `onWaiting` hears the file waited for, then `null` once
 * the wait ends, however it ends.
 */
export const retryWhileScanning = async <T>(
  attempt: () => Promise<T>,
  onWaiting?: (fileId: string | null) => void,
): Promise<T> => {
  const started = Date.now();
  let waitingFor: string | null = null;
  try {
    for (;;) {
      try {
        return await attempt();
      } catch (error) {
        const fileId = scanErrorFileId(error, fileScanPendingCode);
        if (!fileId || Date.now() - started >= MAX_SCAN_WAIT) throw error;
        if (fileId !== waitingFor) {
          waitingFor = fileId;
          onWaiting?.(fileId);
        }
        await wait(SCAN_WAIT_INTERVAL);
      }
    }
  } finally {
    if (waitingFor) onWaiting?.(null);
  }
};
