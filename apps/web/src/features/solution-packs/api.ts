import { jsonRequest, request } from '../../api/request';
import { itemsResponseSchema } from '../../api/listResponse';
import { installedListLimit } from './constants';
import {
  applicationSchema,
  applicationSummarySchema,
  catalogEntrySchema,
  installSchema,
  planSchema,
  undoPreviewSchema,
} from './schemas';

const solutionPacksPath = '/api/solution-packs';
const installPath = (id: string) =>
  `${solutionPacksPath}/installs/${encodeURIComponent(id)}`;
const applicationPath = (id: string) =>
  `${solutionPacksPath}/applications/${encodeURIComponent(id)}`;

export const solutionPackCatalog = () =>
  request(
    `${solutionPacksPath}/catalog`,
    itemsResponseSchema(catalogEntrySchema),
  );
/** The icon the registry names for a listed pack, for an `img` to load. */
export const catalogIconUrl = (packId: string) =>
  `${solutionPacksPath}/catalog/${encodeURIComponent(packId)}/icon`;

export type InstallOptions = {
  pack_id: string;
  /** Prefixes by pack ID; a pack without one uses its default. */
  prefixes: Record<string, string>;
  include_sample_data: boolean;
};

/** Plans an install for review; nothing in the workspace changes yet. */
export const reviewInstall = (options: InstallOptions) =>
  request(
    `${solutionPacksPath}/installs`,
    installSchema,
    jsonRequest('POST', options),
  );
export const getInstall = (id: string) =>
  request(installPath(id), installSchema);
/** Starts a reviewed install, or a failed one again. */
export const startInstall = (id: string) =>
  request(`${installPath(id)}/start`, installSchema, jsonRequest('POST'));

export const getPlan = (id: string) =>
  request(`${solutionPacksPath}/plans/${encodeURIComponent(id)}`, planSchema);

export const listApplications = () =>
  request(
    `${solutionPacksPath}/applications?limit=${installedListLimit}`,
    itemsResponseSchema(applicationSummarySchema),
  );
export const getApplication = (id: string) =>
  request(applicationPath(id), applicationSchema);

export const previewUndo = (id: string, includePrerequisites: boolean) =>
  request(
    `${applicationPath(id)}/undo?include_prerequisites=${includePrerequisites}`,
    undoPreviewSchema,
  );
/** Removes exactly what the preview with `fingerprint` showed. */
export const undoApplication = ({
  fingerprint,
  id,
  includePrerequisites,
}: {
  fingerprint: string;
  id: string;
  includePrerequisites: boolean;
}) =>
  request(
    `${applicationPath(id)}/undo`,
    undoPreviewSchema,
    jsonRequest('POST', {
      fingerprint,
      include_prerequisites: includePrerequisites,
    }),
  );
