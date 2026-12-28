import { describe, expect, it } from 'vitest';
import { z } from 'zod';
import { httpStatus } from './httpStatus';
import { isUnavailable, retryUnlessRefused } from './queryRetries';
import { ApiRequestError } from './request';

describe('retryUnlessRefused', () => {
  it('does not retry a refused request or a malformed ID', () => {
    expect(
      retryUnlessRefused(0, new ApiRequestError(httpStatus.notFound, 'gone')),
    ).toBe(false);
    expect(
      retryUnlessRefused(0, z.uuid().safeParse('not-a-uuid').error as Error),
    ).toBe(false);
  });

  it('retries unexpected failures and rate limits a few times', () => {
    expect(retryUnlessRefused(0, new Error('offline'))).toBe(true);
    expect(
      retryUnlessRefused(
        0,
        new ApiRequestError(httpStatus.tooManyRequests, 'slow down'),
      ),
    ).toBe(true);
    expect(retryUnlessRefused(3, new Error('offline'))).toBe(false);
  });
});

describe('isUnavailable', () => {
  const offline = new Error('offline');
  const deleted = new ApiRequestError(httpStatus.notFound, 'gone');

  it('keeps what loaded before when only a refresh failed', () => {
    expect(isUnavailable({ data: undefined, error: offline })).toBe(true);
    expect(isUnavailable({ data: [], error: offline })).toBe(false);
    expect(isUnavailable({ data: [], error: null })).toBe(false);
  });

  it('drops what loaded before once the API refuses it', () => {
    expect(isUnavailable({ data: [], error: deleted })).toBe(true);
  });
});
