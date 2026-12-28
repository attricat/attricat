import { z } from 'zod';
import {
  request,
  requestBlob,
  requestNoContent,
  jsonRequest,
} from '../../api/request';
import type { DataQualityFilter } from '../rules/constants';
import type {
  DefaultValuesRequest,
  NewAttributeValue,
  RecordSearchFilter,
  RelationshipTreeFacetChildrenRequest,
  SystemTagFacetRequest,
} from './schemas';
import {
  CSV_SEPARATOR_PARAM,
  recordBatchOperations,
  RECORD_CHANGES_PAGE_SIZE,
  RECORD_SEARCH_PAGE_SIZE,
  type RelationshipMatch,
} from './constants';
import {
  blueprintSchema,
  blueprintWithAttributesSchema,
  defaultValuesResponseSchema,
  duplicatePreviewSchema,
  duplicatedRecordSchema,
  recordLabelsResponseSchema,
  createRecordRequestSchema,
  recordHierarchySchema,
  recordFormResponseSchema,
  recordMigrationPreviewSchema,
  recordSchema,
  recordSearchResponseSchema,
  recordSearchPageSchema,
  relationshipTreeFacetChildrenRequestSchema,
  relationshipTreeFacetChildrenResponseSchema,
  systemTagFacetRequestSchema,
  systemTagFacetResponseSchema,
  blueprintSelectorSchema,
  resolvedRecordPreviewSchema,
  searchRecordsRequestSchema,
  migrateRecordRequestSchema,
  updateRecordRequestSchema,
  recordPublicationStatusSchema,
  recordPublicationReadinessSchema,
  recordApprovalSchema,
  retentionHoldSchema,
  statusTransitionAccessSchema,
  uuidSchema,
  recordChangesPageSchema,
  recordsPublicationsResponseSchema,
  recordBatchCreateRequestSchema,
  recordBatchCreateResponseSchema,
  recordBatchDeleteRequestSchema,
  recordBatchDeleteResponseSchema,
} from './schemas';

import { uuidSegment, versionSegment } from '../../api/pathSegments';
import {
  cursorPageSchema,
  cursorParam,
  cursorQuery,
  itemsResponseSchema,
} from '../../api/listResponse';
export { viewBlockTypes } from '../views/schemas';
export type {
  ComponentReference,
  EditorReference,
  ViewDefinition,
  ViewNode,
} from '../views/schemas';
export type {
  ApprovalCause,
  Attribute,
  Blueprint,
  BlueprintWithAttributes,
  AttricatRecord,
  DefaultValuesRequest,
  RecordApproval,
  RecordAuditChange,
  RecordFormResponse,
  RecordMigrationPreview,
  RecordPublicationReadiness,
  RecordPublicationStatus,
  FormAttributeValue,
  RecordItem,
  RecordSearchResponse,
  JsonSchema,
  NewAttributeValue,
  NewFileAttributeValue,
  RecordBatchCreate,
  RelationshipTargets,
  RelationshipTreeFacetChild,
  RelationshipTreeFacetChildrenRequest,
  SystemTagCount,
  SystemTagFacetRequest,
  SystemTagFacetResponse,
  ResolvedRecordPreview,
  RetentionHold,
  StatusTransitionAccess,
} from './schemas';

export { ApiRequestError } from '../../api/request';

/** Path of one record in the versioned record API. */
const recordPath = (id: string) => `/api/records/${uuidSegment(id)}`;
/** The record's change stream, read with `EventSource`. */
export const recordEventsUrl = (id: string) =>
  `/api/records/${uuidSegment(id)}/events`;

type SearchRecordsOptions = {
  blueprint: string;
  /** Context whose values filters, sorting and table values resolve. */
  contextCode?: string;
  cursor?: string | null;
  filters?: RecordSearchFilter[];
  includeTotal?: boolean;
  /** Defaults to `RECORD_SEARCH_PAGE_SIZE`. */
  pageSize?: number;
  query?: string;
  relationshipFilters?: {
    field: string;
    selected_target_ids: string[];
    match?: RelationshipMatch;
  }[];
  /** Relationship selections that also match descendants of each target. */
  relationshipTreeFacets?: {
    source_relationship_field?: string;
    hierarchy_field?: string;
    context_id: string;
    selected_target_ids: string[];
  }[];
  signal?: AbortSignal;
  sort?: { field: string; direction: 'asc' | 'desc'; context_code?: string };
  version?: number;
  /** Only records with this export status at one destination. */
  exportStatus?: {
    extension_id: string;
    connection?: string;
    status: string;
  };
  /** Only records that carry every one of these system tags. */
  systemTags?: string[];
  /** Only records with these unresolved findings; needs `rules.read`. */
  dataQuality?: DataQualityFilter;
  /** Only records pinned to an older blueprint revision. */
  outdated?: boolean;
};

const searchRecordsPayload = (
  {
    blueprint,
    contextCode,
    cursor = null,
    filters = [],
    includeTotal = false,
    pageSize = RECORD_SEARCH_PAGE_SIZE,
    query = '',
    relationshipFilters = [],
    relationshipTreeFacets = [],
    sort,
    version,
    exportStatus,
    systemTags = [],
    dataQuality,
    outdated = false,
  }: SearchRecordsOptions,
  include: { include_blueprint?: boolean; include_previews?: boolean } = {},
) =>
  searchRecordsRequestSchema.parse({
    blueprint: {
      code: blueprint,
      ...(version === undefined ? {} : { version }),
    },
    query,
    filters,
    ...(relationshipFilters.length
      ? { relationship_filters: relationshipFilters }
      : {}),
    ...(relationshipTreeFacets.length
      ? { relationship_tree_facets: relationshipTreeFacets }
      : {}),
    ...(exportStatus ? { export_status: exportStatus } : {}),
    ...(systemTags.length ? { system_tags: systemTags } : {}),
    ...(dataQuality ? { data_quality: dataQuality } : {}),
    ...(outdated ? { outdated: true } : {}),
    sort,
    ...(contextCode === undefined ? {} : { context_code: contextCode }),
    ...(includeTotal ? { include_total: true } : {}),
    ...include,
    page: { size: pageSize, cursor },
  });

const searchRecordsInit = (
  { signal, ...options }: SearchRecordsOptions,
  include?: { include_blueprint?: boolean; include_previews?: boolean },
): RequestInit => ({
  ...jsonRequest('POST', searchRecordsPayload(options, include)),
  ...(signal === undefined ? {} : { signal }),
});

export const searchRecords = (options: SearchRecordsOptions) =>
  request(
    '/api/records/search',
    recordSearchResponseSchema,
    searchRecordsInit(options),
  );

/**
 * A results page for a table: later pages leave out the blueprint the first
 * page carried, and rows carry previews and related records only when an
 * extension cell renderer needs them.
 */
export const searchRecordTablePage = (options: SearchRecordsOptions) =>
  request(
    '/api/records/search',
    recordSearchPageSchema,
    searchRecordsInit(options, {
      include_blueprint: options.cursor == null,
      include_previews: false,
    }),
  );

/**
 * The first records of a search as cards: without the blueprint, previews or
 * related records, which a card does not show.
 */
export const searchRecordCards = (options: SearchRecordsOptions) =>
  request(
    '/api/records/search',
    recordSearchPageSchema,
    searchRecordsInit(options, {
      include_blueprint: false,
      include_previews: false,
    }),
  );

/** The search's options without what only one results page needs. */
export type RecordSearchScope = Omit<
  SearchRecordsOptions,
  'cursor' | 'includeTotal' | 'pageSize' | 'signal'
>;

/** A search as the request body that runs all of it on the server. */
export const searchRecordsRequest = (scope: RecordSearchScope) =>
  searchRecordsPayload(scope);
export type SearchRecordsRequest = ReturnType<typeof searchRecordsRequest>;

/**
 * Every record the search finds, as the CSV file an import reads. The
 * server pages through the search itself.
 */
export const exportRecordsCsv = (scope: RecordSearchScope, separator: string) =>
  requestBlob(
    `/api/records/export?${new URLSearchParams({ [CSV_SEPARATOR_PARAM]: separator })}`,
    searchRecordsInit(scope),
  );

/** One page of a relationship facet's root nodes or of one node's children. */
export const getRelationshipTreeFacetChildren = (
  input: RelationshipTreeFacetChildrenRequest,
  signal?: AbortSignal,
) =>
  request(
    '/api/records/facets/relationship-tree/children',
    relationshipTreeFacetChildrenResponseSchema,
    {
      ...jsonRequest(
        'POST',
        relationshipTreeFacetChildrenRequestSchema.parse(input),
      ),
      ...(signal === undefined ? {} : { signal }),
    },
  );

/** The system tags a blueprint's records carry, most used first. */
export const getSystemTagFacet = (
  input: SystemTagFacetRequest,
  signal?: AbortSignal,
) =>
  request('/api/records/facets/system-tags', systemTagFacetResponseSchema, {
    ...jsonRequest('POST', systemTagFacetRequestSchema.parse(input)),
    ...(signal === undefined ? {} : { signal }),
  });

/**
 * Every record blueprint, archived ones included so their records still show
 * their blueprint; choices leave archived ones out with `offeredBlueprints`.
 */
export const listRecordBlueprints = (signal?: AbortSignal) =>
  request(
    '/api/blueprints?include_archived=true',
    itemsResponseSchema(blueprintSchema),
    {
      signal,
    },
  );
export const getRecordLabels = (
  recordIds: readonly string[],
  signal?: AbortSignal,
) =>
  request('/api/records/labels', recordLabelsResponseSchema, {
    ...jsonRequest('POST', {
      record_ids: z.array(uuidSchema).parse(recordIds),
    }),
    ...(signal === undefined ? {} : { signal }),
  });
/**
 * The values `default_from` attributes of a blueprint revision would copy,
 * and the values its layout's suffix paths would show, when `relationship`
 * links to `targetRecordId` in `contextId`.
 */
export const getDefaultValues = (
  input: DefaultValuesRequest,
  signal?: AbortSignal,
) =>
  request('/api/records/default-values', defaultValuesResponseSchema, {
    ...jsonRequest('POST', {
      blueprint_id: uuidSchema.parse(input.blueprintId),
      blueprint_version: input.blueprintVersion,
      context_id: input.contextId,
      relationship: input.relationship,
      target_record_id: uuidSchema.parse(input.targetRecordId),
    }),
    ...(signal === undefined ? {} : { signal }),
  });
export const getResolvedRecordPreview = (id: string, contextId: string) =>
  request(
    `/api/records/${uuidSegment(id)}/resolved-preview?context_id=${uuidSegment(contextId)}`,
    resolvedRecordPreviewSchema,
  );
export const getRecordHierarchy = (
  id: string,
  contextId: string,
  field: string,
) =>
  request(
    `/api/records/${uuidSegment(id)}/hierarchy?context_id=${uuidSegment(contextId)}&field=${encodeURIComponent(field)}`,
    recordHierarchySchema,
  );
export const getBlueprintByCode = (
  code: string,
  version?: number,
  signal?: AbortSignal,
) => {
  const input = blueprintSelectorSchema.parse({ code, version });
  const path = `/api/blueprints/by-code/${encodeURIComponent(input.code)}${input.version === undefined ? '' : `/versions/${input.version}`}`;
  return request(path, blueprintWithAttributesSchema, { signal });
};
export const getBlueprintRevision = (id: string, version: number) =>
  request(
    `/api/blueprints/${uuidSegment(id)}/versions/${versionSegment(version)}`,
    blueprintWithAttributesSchema,
  );
export const getCurrentBlueprint = (id: string) =>
  request(`/api/blueprints/${uuidSegment(id)}`, blueprintWithAttributesSchema);
export const getRecordChanges = (id: string, cursor?: string) =>
  request(
    `/api/records/${uuidSegment(id)}/changes?${new URLSearchParams({
      limit: String(RECORD_CHANGES_PAGE_SIZE),
      ...(cursor === undefined ? {} : { [cursorParam]: cursor }),
    })}`,
    recordChangesPageSchema,
  );
export const getRecordForm = (id: string, signal?: AbortSignal) =>
  request(recordPath(id), recordFormResponseSchema, { signal });
export const createRecord = (
  input: z.input<typeof createRecordRequestSchema>,
) => {
  const payload = createRecordRequestSchema.parse(input);
  return request('/api/records', recordSchema, jsonRequest('POST', payload));
};
export const createRecords = (
  input: z.input<typeof recordBatchCreateRequestSchema>,
) => {
  const payload = recordBatchCreateRequestSchema.parse(input);
  return request(
    '/api/records/batch',
    recordBatchCreateResponseSchema,
    jsonRequest('POST', payload),
  );
};
/** Deletes several records at once: either all of them, or none. */
export const deleteRecords = (ids: readonly string[]) =>
  request(
    '/api/records/batch',
    recordBatchDeleteResponseSchema,
    jsonRequest(
      'POST',
      recordBatchDeleteRequestSchema.parse({
        operations: ids.map((record_id) => ({
          op: recordBatchOperations.delete,
          record_id,
        })),
      }),
    ),
  );
export const deleteRecord = (id: string) =>
  requestNoContent(`/api/records/${uuidSegment(id)}`, {
    method: 'DELETE',
  });

/**
 * Copies the record; `values` give the copy the unique key values it leaves
 * out, in the default context.
 */
export const duplicateRecord = (
  id: string,
  values: readonly NewAttributeValue[] = [],
) =>
  request(
    `${recordPath(id)}/duplicate`,
    duplicatedRecordSchema,
    jsonRequest('POST', { values }),
  );

/** What duplicating the record would copy along with it. */
export const getDuplicatePreview = (id: string, signal?: AbortSignal) =>
  request(`${recordPath(id)}/duplicate/preview`, duplicatePreviewSchema, {
    signal,
  });

export const updateRecord = (
  id: string,
  input: z.input<typeof updateRecordRequestSchema>,
) => {
  const path = recordPath(id);
  const payload = updateRecordRequestSchema.parse(input);
  return request(path, recordSchema, jsonRequest('PUT', payload));
};

export const getRecordPublications = (id: string, signal?: AbortSignal) =>
  request(
    `${recordPath(id)}/publications`,
    itemsResponseSchema(recordPublicationStatusSchema),
    { signal },
  );
/** Statuses of up to 100 records; unreadable and unknown records are left out. */
export const getRecordsPublications = (
  recordIds: string[],
  signal?: AbortSignal,
) =>
  request('/api/records/publications', recordsPublicationsResponseSchema, {
    ...jsonRequest('POST', { record_ids: recordIds }),
    ...(signal === undefined ? {} : { signal }),
  });
/** Whether the record passes each enabled channel's publication checks. */
export const getRecordPublicationReadiness = (
  id: string,
  signal?: AbortSignal,
) =>
  request(
    `${recordPath(id)}/publications/readiness`,
    itemsResponseSchema(recordPublicationReadinessSchema),
    { signal },
  );
export const publishRecord = (id: string, contextId: string) =>
  request(
    `${recordPath(id)}/publications`,
    recordPublicationStatusSchema,
    jsonRequest('POST', { context_id: uuidSchema.parse(contextId) }),
  );
/** Moves a locking status to `to` outside the declared transitions. */
export const unlockRecordStatus = (
  id: string,
  input: {
    attributeCode: string;
    contextId: string | null;
    to: string;
    expectedUpdatedAt: string;
  },
) =>
  request(
    `${recordPath(id)}/status-unlock`,
    recordSchema,
    jsonRequest('POST', {
      attribute_code: input.attributeCode,
      ...(input.contextId && { context_id: uuidSchema.parse(input.contextId) }),
      to: input.to,
      expected_updated_at: input.expectedUpdatedAt,
    }),
  );
export const publishRecordAllChannels = (id: string) =>
  request(
    `${recordPath(id)}/publications/publish-all`,
    itemsResponseSchema(recordPublicationStatusSchema),
    { method: 'POST' },
  );
export const unpublishRecord = (id: string, contextId: string) =>
  requestNoContent(
    `${recordPath(id)}/publications/unpublish`,
    jsonRequest('POST', { context_id: uuidSchema.parse(contextId) }),
  );
export const previewRecordMigration = (id: string) =>
  request(
    `${recordPath(id)}/blueprint-migration/preview`,
    recordMigrationPreviewSchema,
    { method: 'POST' },
  );

export const migrateRecord = (
  id: string,
  input: z.input<typeof migrateRecordRequestSchema>,
) => {
  const path = recordPath(id);
  const { expected_updated_at, ...payload } =
    migrateRecordRequestSchema.parse(input);
  const query = expected_updated_at
    ? `?${new URLSearchParams({ expected_updated_at })}`
    : '';
  return request(
    `${path}/blueprint-migration${query}`,
    recordSchema,
    jsonRequest('POST', payload),
  );
};

/** Declared edges from the saved status and whether the caller may take them. */
export const getStatusTransitions = (
  id: string,
  contextId: string | null,
  signal?: AbortSignal,
) =>
  request(
    `${recordPath(id)}/status-transitions${
      contextId ? `?context_id=${uuidSegment(contextId)}` : ''
    }`,
    itemsResponseSchema(statusTransitionAccessSchema),
    { signal },
  );

export const getRecordApprovals = (
  id: string,
  cursor?: string,
  signal?: AbortSignal,
) =>
  request(
    `${recordPath(id)}/approvals${cursorQuery(cursor)}`,
    cursorPageSchema(recordApprovalSchema),
    { signal },
  );

export const getRecordRetentionHolds = (
  id: string,
  cursor?: string,
  signal?: AbortSignal,
) =>
  request(
    `${recordPath(id)}/retention-holds${cursorQuery(cursor)}`,
    cursorPageSchema(retentionHoldSchema),
    { signal },
  );
