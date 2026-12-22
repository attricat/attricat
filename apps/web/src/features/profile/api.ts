import { z } from 'zod';
import i18n from 'i18next';
import { request, requestNoContent, jsonRequest } from '../../api/request';
import { itemsResponseSchema } from '../../api/listResponse';
import { uuidSegment } from '../../api/pathSegments';
import { permissionSchema } from '../workspace/schemas';
import { tokenSchema, tokenInputSchema } from './schemas';
export type { PersonalToken } from './schemas';

export const listTokens = () =>
  request('/api/personal-access-tokens', itemsResponseSchema(tokenSchema));
export const listTokenPermissions = () =>
  request(
    '/api/workspace/token-permissions',
    itemsResponseSchema(permissionSchema),
  );
export const createToken = (input: z.input<typeof tokenInputSchema>) => {
  const parsed = tokenInputSchema.parse(input);
  if (parsed.expires_at && new Date(parsed.expires_at) <= new Date()) {
    throw new Error(i18n.t('errors.tokenExpiryFuture'));
  }
  return request(
    '/api/personal-access-tokens',
    tokenSchema.extend({ secret: z.string().startsWith('cat_pat_') }),
    jsonRequest('POST', parsed),
  );
};
export const revokeToken = (id: string) =>
  requestNoContent(`/api/personal-access-tokens/${uuidSegment(id)}`, {
    method: 'DELETE',
  });
