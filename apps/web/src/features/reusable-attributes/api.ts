import { z } from 'zod';
import { request, jsonRequest, requestNoContent } from '../../api/request';
import { itemsResponseSchema } from '../../api/listResponse';
import {
  createReusableAttributeGroupSchema,
  createReusableAttributeSchema,
  reusableAttributeGroupSchema,
  reusableAttributeSchema,
  updateReusableAttributeGroupSchema,
  type CreateReusableAttribute,
  type ReusableAttribute,
  type ReusableAttributeGroup,
} from './schemas';
import { uuidSegment } from '../../api/pathSegments';

export type { ReusableAttribute, ReusableAttributeGroup } from './schemas';

export const listReusableAttributes = (
  includeDrafts = false,
  signal?: AbortSignal,
) =>
  request(
    `/api/reusable-attributes${includeDrafts ? '?include_drafts=true' : ''}`,
    itemsResponseSchema(reusableAttributeSchema),
    { signal },
  );

/**
 * The reusable attributes the Explorer offers as filters on a blueprint:
 * searchable and facetable ones attached to its current-version records.
 */
export const listBlueprintFilterReusableAttributes = (
  blueprint: string,
  signal?: AbortSignal,
) =>
  request(
    `/api/records/reusable-attributes?${new URLSearchParams({ blueprint })}`,
    itemsResponseSchema(reusableAttributeSchema),
    { signal },
  );

export const createReusableAttribute = (input: CreateReusableAttribute) =>
  request(
    '/api/reusable-attributes',
    reusableAttributeSchema,
    jsonRequest('POST', createReusableAttributeSchema.parse(input)),
  );

export const createReusableAttributeRevision = (
  definitionId: string,
  input: CreateReusableAttribute,
) =>
  request(
    `/api/reusable-attributes/${uuidSegment(definitionId)}/versions`,
    reusableAttributeSchema,
    jsonRequest('POST', createReusableAttributeSchema.parse(input)),
  );

/**
 * Runs every check that saving would, without storing anything. With an id it
 * checks the next revision of that reusable attribute.
 */
export const validateReusableAttribute = (
  input: CreateReusableAttribute,
  definitionId?: string,
  signal?: AbortSignal,
) =>
  request(
    definitionId === undefined
      ? '/api/reusable-attributes/validate'
      : `/api/reusable-attributes/${uuidSegment(definitionId)}/versions/validate`,
    reusableAttributeSchema,
    {
      ...jsonRequest('POST', createReusableAttributeSchema.parse(input)),
      signal,
    },
  );

export const publishReusableAttributeRevision = (
  revisionId: string,
): Promise<ReusableAttribute> =>
  request(
    `/api/reusable-attribute-revisions/${uuidSegment(revisionId)}/publish`,
    reusableAttributeSchema,
    { method: 'POST' },
  );

export const listReusableAttributeGroups = (signal?: AbortSignal) =>
  request(
    '/api/reusable-attribute-groups',
    itemsResponseSchema(reusableAttributeGroupSchema),
    { signal },
  );

export const createReusableAttributeGroup = (input: {
  code: string;
  name: string;
  position: number;
  reusable_attribute_codes: string[];
}): Promise<ReusableAttributeGroup> =>
  request(
    '/api/reusable-attribute-groups',
    reusableAttributeGroupSchema,
    jsonRequest('POST', createReusableAttributeGroupSchema.parse(input)),
  );

export const updateReusableAttributeGroup = (
  groupId: string,
  input: {
    name: string;
    position: number;
    reusable_attribute_codes: string[];
  },
): Promise<ReusableAttributeGroup> =>
  request(
    `/api/reusable-attribute-groups/${uuidSegment(groupId)}`,
    reusableAttributeGroupSchema,
    jsonRequest('PATCH', updateReusableAttributeGroupSchema.parse(input)),
  );

export const deleteReusableAttributeGroup = (groupId: string) =>
  requestNoContent(`/api/reusable-attribute-groups/${uuidSegment(groupId)}`, {
    method: 'DELETE',
  });

export const attachReusableAttribute = (recordId: string, revisionId: string) =>
  request(
    `/api/records/${uuidSegment(recordId)}/reusable-attributes`,
    z.unknown(),
    jsonRequest('POST', {
      reusable_attribute_revision_id: z.uuid().parse(revisionId),
    }),
  );

export const attachReusableAttributeGroup = (
  recordId: string,
  groupId: string,
) =>
  request(
    `/api/records/${uuidSegment(recordId)}/reusable-attribute-groups/${uuidSegment(groupId)}`,
    itemsResponseSchema(z.unknown()),
    { method: 'POST' },
  );
