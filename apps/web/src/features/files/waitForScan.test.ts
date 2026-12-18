// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { httpStatus } from '../../api/httpStatus';
import { ApiRequestError } from '../../api/request';
import {
  fileInfectedCode,
  fileScanPendingCode,
  MAX_SCAN_WAIT,
  SCAN_WAIT_INTERVAL,
} from './constants';
import { retryWhileScanning, scanErrorFileId } from './waitForScan';

const pending = (fileId: string) =>
  new ApiRequestError(httpStatus.conflict, 'scanning', fileScanPendingCode, {
    file_id: fileId,
  });

beforeEach(() => vi.useFakeTimers());
afterEach(() => vi.useRealTimers());

describe('retryWhileScanning', () => {
  it('tries again while a file is checked, naming each file waited for', async () => {
    const attempt = vi
      .fn<() => Promise<string>>()
      .mockRejectedValueOnce(pending('a'))
      .mockRejectedValueOnce(pending('b'))
      .mockResolvedValueOnce('done');
    const waiting: (string | null)[] = [];
    const result = retryWhileScanning(attempt, (fileId) =>
      waiting.push(fileId),
    );
    await vi.advanceTimersByTimeAsync(2 * SCAN_WAIT_INTERVAL);
    await expect(result).resolves.toBe('done');
    expect(attempt).toHaveBeenCalledTimes(3);
    expect(waiting).toEqual(['a', 'b', null]);
  });

  it('gives up after the longest wait', async () => {
    const error = pending('a');
    const result = retryWhileScanning(() => Promise.reject(error));
    result.catch(() => {});
    await vi.advanceTimersByTimeAsync(MAX_SCAN_WAIT + SCAN_WAIT_INTERVAL);
    await expect(result).rejects.toBe(error);
  });

  it('does not retry other failures', async () => {
    const infected = new ApiRequestError(
      httpStatus.unprocessableEntity,
      'malware',
      fileInfectedCode,
      { file_id: 'a' },
    );
    const attempt = vi.fn(() => Promise.reject(infected));
    await expect(retryWhileScanning(attempt)).rejects.toBe(infected);
    expect(attempt).toHaveBeenCalledTimes(1);
    expect(scanErrorFileId(infected, fileInfectedCode)).toBe('a');
    expect(scanErrorFileId(new Error('x'), fileInfectedCode)).toBeNull();
  });
});
