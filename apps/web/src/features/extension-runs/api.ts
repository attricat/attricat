import { z } from 'zod';
import {
  jsonRequest,
  request,
  requestNoContent,
  requestUpload,
} from '../../api/request';
import { itemsResponseSchema } from '../../api/listResponse';
import { extensionRunScopes, extensionRunsPath } from './constants';
import {
  extensionRunDetailSchema,
  extensionRunSchema,
  startedExtensionRunSchema,
} from './schemas';
import { uuidSegment } from '../../api/pathSegments';
import { contributionPath } from '../extensions/apiPaths';
import type { SearchRecordsRequest } from '../records/api';

type StartExtensionRunInput = {
  release_id: string;
  operation_id: string;
  input: Record<string, unknown>;
  idempotency_key: string;
  selection: {
    blueprint_id: string;
    blueprint_version: number;
    context_id: string | null;
    record_ids: string[];
    /** The search an operation of scope `search` runs on, with no records. */
    search?: SearchRecordsRequest;
  };
  input_file_id?: string;
};

/**
 * `own` limits a request to runs the signed-in user started, even for an
 * operator who may see every run. Extension frames always use it.
 */
type ExtensionRunScope =
  (typeof extensionRunScopes)[keyof typeof extensionRunScopes];

const runPath = (runId: string) => `${extensionRunsPath}/${uuidSegment(runId)}`;

const scoped = (path: string, scope: ExtensionRunScope) =>
  scope === extensionRunScopes.own ? `${path}?scope=${scope}` : path;

/** Starts an interactive operation from a selection-aware contribution. */
export const startExtensionRun = (
  extensionId: string,
  contributionId: string,
  input: StartExtensionRunInput,
) =>
  request(
    `${contributionPath(extensionId, contributionId)}/operations`,
    startedExtensionRunSchema,
    jsonRequest('POST', input),
  );

/**
 * Uploads the file an action asked for. It stays bound to the signed-in user
 * and this extension until a run takes it as its input.
 */
export const uploadExtensionRunInput = (
  extensionId: string,
  contributionId: string,
  file: File,
) => {
  const data = new FormData();
  data.append('file', file);
  return requestUpload(
    `${contributionPath(extensionId, contributionId)}/input-uploads`,
    data,
    z.object({ file: z.object({ id: z.uuid() }) }),
  );
};

export const listExtensionRuns = (extensionId?: string) =>
  request(
    extensionId
      ? `${extensionRunsPath}?extension_id=${encodeURIComponent(extensionId)}`
      : extensionRunsPath,
    itemsResponseSchema(extensionRunSchema),
  );

export const getExtensionRun = (
  runId: string,
  scope: ExtensionRunScope = extensionRunScopes.visible,
) => request(scoped(runPath(runId), scope), extensionRunDetailSchema);

export const cancelExtensionRun = (
  runId: string,
  scope: ExtensionRunScope = extensionRunScopes.visible,
  extensionId?: string,
) => {
  const path = scoped(`${runPath(runId)}/cancel`, scope);
  const owned = extensionId
    ? `${path}${path.includes('?') ? '&' : '?'}${new URLSearchParams({ extension_id: extensionId })}`
    : path;
  return requestNoContent(owned, { method: 'POST' });
};

export const extensionRunArtifactUrl = (
  runId: string,
  artifactId: string,
  scope: ExtensionRunScope = extensionRunScopes.visible,
) =>
  scoped(
    `${runPath(runId)}/artifacts/${uuidSegment(artifactId)}/download`,
    scope,
  );
