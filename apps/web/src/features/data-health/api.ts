import { request, requestNoContent } from '../../api/request';
import { itemsResponseSchema } from '../../api/listResponse';
import {
  blueprintHealthSchema,
  completenessHealthSchema,
  contextHealthSchema,
  dataHealthSummarySchema,
  freshnessBandSchema,
  relationshipHealthSchema,
  storageHealthSchema,
} from './schemas';

export const getDataHealthSummary = (staleAfterDays: number) =>
  request(
    `/api/data-health/summary?stale_after_days=${staleAfterDays}`,
    dataHealthSummarySchema,
  );
export const getDataHealthBlueprints = (staleAfterDays: number) =>
  request(
    `/api/data-health/blueprints?stale_after_days=${staleAfterDays}`,
    itemsResponseSchema(blueprintHealthSchema),
  );
export const getDataHealthFreshness = () =>
  request(
    '/api/data-health/freshness',
    itemsResponseSchema(freshnessBandSchema),
  );
export const getDataHealthCompleteness = () =>
  request(
    '/api/data-health/completeness',
    itemsResponseSchema(completenessHealthSchema),
  );
export const getDataHealthContexts = () =>
  request(
    '/api/data-health/contexts',
    itemsResponseSchema(contextHealthSchema),
  );
export const getDataHealthRelationships = () =>
  request(
    '/api/data-health/relationships',
    itemsResponseSchema(relationshipHealthSchema),
  );
export const getDataHealthStorage = () =>
  request('/api/data-health/storage', itemsResponseSchema(storageHealthSchema));

export const refreshDataHealth = () =>
  requestNoContent('/api/data-health/refresh', { method: 'POST' });
