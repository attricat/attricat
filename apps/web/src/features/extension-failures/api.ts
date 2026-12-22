import { request } from '../../api/request';
import { cursorParam } from '../../api/listResponse';
import { deliveryFailurePageSchema, runFailurePageSchema } from './schemas';

/** Failures of every extension, or of one named by `extensionIdParam`. */
const failuresPath = '/api/extension-failures';
const extensionIdParam = 'extension_id';

/** The query for one extension's failures, or every extension's without an ID. */
const failuresQuery = (extensionId?: string, cursor?: string) => {
  const params = new URLSearchParams();
  if (extensionId) params.set(extensionIdParam, extensionId);
  if (cursor) params.set(cursorParam, cursor);
  return params.size > 0 ? `?${params}` : '';
};

export const listRunFailures = (extensionId?: string, cursor?: string) =>
  request(
    `${failuresPath}/runs${failuresQuery(extensionId, cursor)}`,
    runFailurePageSchema,
  );

export const listDeliveryFailures = (extensionId?: string, cursor?: string) =>
  request(
    `${failuresPath}/deliveries${failuresQuery(extensionId, cursor)}`,
    deliveryFailurePageSchema,
  );
