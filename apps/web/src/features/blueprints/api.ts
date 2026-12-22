import { z } from 'zod';
import { request, jsonRequest } from '../../api/request';
import { itemsResponseSchema } from '../../api/listResponse';
import type { RemovalDisposition } from './constants';
import {
  blueprintRecordPublicationSummarySchema,
  blueprintMigrationBatchSchema,
  blueprintMigrationBatchStatusSchema,
  blueprintMigrationImpactSchema,
  blueprintSchema,
  blueprintWithAttributesSchema,
  publishedBlueprintSchema,
  type Blueprint,
  type BlueprintWithAttributes,
  type PublishedBlueprint,
} from './schemas';
import { uuidSegment, versionSegment } from '../../api/pathSegments';

export type { Blueprint, BlueprintWithAttributes } from './schemas';

export const listBlueprints = (): Promise<Blueprint[]> =>
  request('/api/blueprints/catalog', itemsResponseSchema(blueprintSchema));

/**
 * Archives a record blueprint, which stops offering it while its records
 * keep working, or restores it.
 */
export const setBlueprintArchived = (
  id: string,
  archived: boolean,
): Promise<Blueprint> =>
  request(
    `/api/blueprints/${uuidSegment(id)}/${archived ? 'archive' : 'restore'}`,
    blueprintSchema,
    jsonRequest('POST'),
  );

export const listBlueprintRevisions = (
  id: string,
  signal?: AbortSignal,
): Promise<Blueprint[]> =>
  request(
    `/api/blueprints/${uuidSegment(id)}/versions`,
    itemsResponseSchema(blueprintSchema),
    { signal },
  );

export const getBlueprintRevision = (
  id: string,
  version: number,
  signal?: AbortSignal,
): Promise<BlueprintWithAttributes> =>
  request(
    `/api/blueprints/${uuidSegment(id)}/versions/${versionSegment(version)}`,
    blueprintWithAttributesSchema,
    { signal },
  );

export const createBlueprint = (
  definition: string,
): Promise<BlueprintWithAttributes> =>
  request(
    '/api/blueprints',
    blueprintWithAttributesSchema,
    jsonRequest('POST', { definition }),
  );

export const createBlueprintRevision = (
  id: string,
  definition: string,
): Promise<BlueprintWithAttributes> =>
  request(
    `/api/blueprints/${uuidSegment(id)}/versions`,
    blueprintWithAttributesSchema,
    jsonRequest('POST', { definition }),
  );

/**
 * Runs every check that saving would, without storing anything. With an id it
 * checks the next revision of that blueprint.
 */
export const validateBlueprint = (
  definition: string,
  id?: string,
  signal?: AbortSignal,
): Promise<BlueprintWithAttributes> =>
  request(
    id === undefined
      ? '/api/blueprints/validate'
      : `/api/blueprints/${uuidSegment(id)}/versions/validate`,
    blueprintWithAttributesSchema,
    {
      ...jsonRequest('POST', { definition }),
      signal,
    },
  );

export const listBlueprintMigrationBatches = (id: string) =>
  request(
    `/api/blueprints/${uuidSegment(id)}/migration-batches`,
    itemsResponseSchema(blueprintMigrationBatchStatusSchema),
  );

export const getSafeBlueprintMigrationImpact = (id: string, version: number) =>
  request(
    `/api/blueprints/${uuidSegment(id)}/versions/${versionSegment(version)}/safe-migration-impact`,
    blueprintMigrationImpactSchema,
  );

export const startSafeBlueprintMigrationBatch = (
  id: string,
  version: number,
  removalDisposition?: RemovalDisposition,
) =>
  request(
    `/api/blueprints/${uuidSegment(id)}/versions/${versionSegment(version)}/safe-migration-batches`,
    blueprintMigrationBatchSchema,
    removalDisposition
      ? jsonRequest('POST', { removal_disposition: removalDisposition })
      : { method: 'POST' },
  );

export const publishBlueprintRecords = (
  id: string,
  version: number,
  contextId: string,
) =>
  request(
    `/api/blueprints/${uuidSegment(id)}/versions/${versionSegment(version)}/record-publications`,
    blueprintRecordPublicationSummarySchema,
    jsonRequest('POST', { context_id: z.uuid().parse(contextId) }),
  );

export const publishBlueprintRecordsAllChannels = (
  id: string,
  version: number,
) =>
  request(
    `/api/blueprints/${uuidSegment(id)}/versions/${versionSegment(version)}/record-publications/publish-all`,
    blueprintRecordPublicationSummarySchema,
    { method: 'POST' },
  );

/** Publishes a revision; enabled rules it no longer fits come back as warnings. */
export const publishBlueprintRevision = (
  id: string,
  version: number,
): Promise<PublishedBlueprint> =>
  request(
    `/api/blueprints/${uuidSegment(id)}/versions/${versionSegment(version)}/publish`,
    publishedBlueprintSchema,
    { method: 'POST' },
  );
