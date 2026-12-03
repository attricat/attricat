import { expect, it } from 'vitest';
import { httpStatus } from './httpStatus';
import { ApiRequestError, nullWhenNotFound } from './request';

it('answers null only for a missing resource', async () => {
  const refused = (status: number) =>
    Promise.reject(new ApiRequestError(status, 'refused'));
  await expect(nullWhenNotFound(Promise.resolve('found'))).resolves.toBe(
    'found',
  );
  await expect(
    nullWhenNotFound(refused(httpStatus.notFound)),
  ).resolves.toBeNull();
  await expect(
    nullWhenNotFound(refused(httpStatus.forbidden)),
  ).rejects.toMatchObject({ status: httpStatus.forbidden });
});
