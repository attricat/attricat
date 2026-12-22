import { afterEach, describe, expect, it, vi } from 'vitest';
import {
  attachReusableAttribute,
  attachReusableAttributeGroup,
  createReusableAttribute,
  createReusableAttributeGroup,
  createReusableAttributeRevision,
  deleteReusableAttributeGroup,
  listReusableAttributes,
  publishReusableAttributeRevision,
  updateReusableAttributeGroup,
} from './api';

const id = '123e4567-e89b-12d3-a456-426614174000';
const attribute = {
  id,
  definition_id: id,
  namespace: 'catalog',
  code: 'material',
  name: 'Material',
  version: 1,
  value_type: 'string',
  value_schema: null,
  default_value: null,
  file_policy: null,
  target_blueprint_code: null,
  cardinality: null,
  target_cardinality: null,
  tags: [],
  context_fallback: 'default',
  context_editable: 'all',
  readonly: false,
  searchable: false,
  facetable: false,
  status: 'draft',
  published_at: null,
  definition: 'code: material\nname: Material\nvalue_type: string',
};
const input = {
  definition: 'code: material\nname: Material\nvalue_type: string',
};
const fetchMock = vi.fn();
vi.stubGlobal('fetch', fetchMock);
afterEach(() => fetchMock.mockReset());
const respond = (body: unknown) =>
  fetchMock.mockResolvedValue({ ok: true, json: () => Promise.resolve(body) });

describe('reusable attribute API client', () => {
  it('uses the revision and publication endpoint contracts', async () => {
    respond({ items: [attribute] });
    await listReusableAttributes(true);
    expect(fetchMock).toHaveBeenCalledWith(
      '/api/reusable-attributes?include_drafts=true',
      { signal: undefined },
    );

    respond(attribute);
    await createReusableAttribute(input);
    expect(fetchMock).toHaveBeenLastCalledWith('/api/reusable-attributes', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(input),
    });

    respond(attribute);
    await createReusableAttributeRevision(id, input);
    expect(fetchMock).toHaveBeenLastCalledWith(
      `/api/reusable-attributes/${id}/versions`,
      {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify(input),
      },
    );

    respond({
      ...attribute,
      status: 'published',
      published_at: '2026-01-01T00:00:00.000Z',
    });
    await publishReusableAttributeRevision(id);
    expect(fetchMock).toHaveBeenLastCalledWith(
      `/api/reusable-attribute-revisions/${id}/publish`,
      { method: 'POST' },
    );
  });

  it('creates groups and attaches published revisions to records', async () => {
    respond({
      id,
      code: 'dimensions',
      name: 'Dimensions',
      position: 0,
      reusable_attribute_codes: ['catalog:material'],
    });
    await createReusableAttributeGroup({
      code: 'dimensions',
      name: 'Dimensions',
      position: 0,
      reusable_attribute_codes: ['catalog:material'],
    });
    expect(fetchMock).toHaveBeenLastCalledWith(
      '/api/reusable-attribute-groups',
      {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({
          code: 'dimensions',
          name: 'Dimensions',
          position: 0,
          reusable_attribute_codes: ['catalog:material'],
        }),
      },
    );

    respond({
      id,
      code: 'dimensions',
      name: 'Sizes',
      position: 1,
      reusable_attribute_codes: [],
    });
    await updateReusableAttributeGroup(id, {
      name: 'Sizes',
      position: 1,
      reusable_attribute_codes: [],
    });
    expect(fetchMock).toHaveBeenLastCalledWith(
      `/api/reusable-attribute-groups/${id}`,
      {
        method: 'PATCH',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({
          name: 'Sizes',
          position: 1,
          reusable_attribute_codes: [],
        }),
      },
    );

    fetchMock.mockResolvedValue({ ok: true, status: 204 });
    await deleteReusableAttributeGroup(id);
    expect(fetchMock).toHaveBeenLastCalledWith(
      `/api/reusable-attribute-groups/${id}`,
      { method: 'DELETE' },
    );

    respond({});
    await attachReusableAttribute(id, id);
    expect(fetchMock).toHaveBeenLastCalledWith(
      `/api/records/${id}/reusable-attributes`,
      {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ reusable_attribute_revision_id: id }),
      },
    );

    respond({ items: [] });
    await attachReusableAttributeGroup(id, id);
    expect(fetchMock).toHaveBeenLastCalledWith(
      `/api/records/${id}/reusable-attribute-groups/${id}`,
      { method: 'POST' },
    );
  });
});
