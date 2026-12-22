import {
  jsonRequest,
  nullWhenNotFound,
  request,
  requestNoContent,
  requestText,
} from '../../api/request';
import { cursorQuery, itemsResponseSchema } from '../../api/listResponse';
import {
  extensionArchiveMediaType,
  manualQuarantineDiagnosticCode,
  type GrantKind,
} from './constants';
import {
  detailSchema,
  lifecyclePageSchema,
  discoveredSchema,
  extensionUpdateSchema,
  installationSchema,
  registryDetailsSchema,
  workspaceExtensionAllowlistSchema,
  workspaceExtensionLayoutSchema,
  extensionSecretSchema,
  contributionDescriptorSchema,
  type WorkspaceExtensionLayout,
} from './schemas';
import { extensionsApiPath, extensionPath } from './apiPaths';

export type {
  DiscoveredRelease,
  ExtensionDetail,
  ExtensionInstallation,
} from './schemas';

export const discoverExtensions = () =>
  request(
    '/api/extension-registries/discover',
    itemsResponseSchema(discoveredSchema),
  );
export const extensionUpdates = () =>
  request(
    '/api/extension-registries/updates',
    itemsResponseSchema(extensionUpdateSchema),
  );
const registryExtensionPath = (owner: string, repository: string) =>
  `/api/extension-registries/extensions/${encodeURIComponent(owner)}/${encodeURIComponent(repository)}`;
export const registryDetails = (owner: string, repository: string) =>
  request(registryExtensionPath(owner, repository), registryDetailsSchema);
/** The icon a registry names for the extension, for an `img` to load. */
export const registryIconUrl = (owner: string, repository: string) =>
  `${registryExtensionPath(owner, repository)}/icon`;
export const installedExtensions = () =>
  request(extensionsApiPath, itemsResponseSchema(installationSchema));
/**
 * The extension IDs the deployment operator lets this workspace use, or
 * `null` when it sets no allowlist.
 */
export const workspaceExtensionAllowlist = () =>
  request(
    '/api/workspace/extension-allowlist',
    workspaceExtensionAllowlistSchema,
  );
export const workspaceExtensionLayout = () =>
  request('/api/workspace/extension-layout', workspaceExtensionLayoutSchema);
export const updateWorkspaceExtensionLayout = (
  layout: WorkspaceExtensionLayout,
) =>
  requestNoContent(
    '/api/workspace/extension-layout',
    jsonRequest('PUT', layout),
  );
const extensionSecretsPath = (extensionId: string) =>
  `${extensionPath(extensionId)}/secrets`;
const extensionSecretPath = (extensionId: string, name: string) =>
  `${extensionSecretsPath(extensionId)}/${encodeURIComponent(name)}`;
/** The secrets the extension declares and those set for it, without values. */
export const extensionSecrets = (extensionId: string) =>
  request(
    extensionSecretsPath(extensionId),
    itemsResponseSchema(extensionSecretSchema),
  );
/** Creates the secret, or replaces the value of one with the same name. */
export const putExtensionSecret = ({
  extensionId,
  name,
  value,
}: {
  extensionId: string;
  name: string;
  value: string;
}) =>
  requestNoContent(
    extensionSecretPath(extensionId, name),
    jsonRequest('PUT', { value }),
  );
export const deleteExtensionSecret = ({
  extensionId,
  name,
}: {
  extensionId: string;
  name: string;
}) =>
  requestNoContent(extensionSecretPath(extensionId, name), {
    method: 'DELETE',
  });
export const extensionDetail = (id: string) =>
  request(extensionPath(id), detailSchema);

/** A page of the installation's lifecycle records, newest first. */
export const extensionLifecycle = (id: string, cursor?: string) =>
  request(
    `${extensionPath(id)}/lifecycle${cursorQuery(cursor)}`,
    lifecyclePageSchema,
  );
export const installExtension = (input: ExtensionReleaseReference) =>
  request(extensionsApiPath, installationSchema, jsonRequest('POST', input));
export const sideloadExtension = (archive: File) =>
  request(`${extensionsApiPath}/sideload`, installationSchema, {
    method: 'POST',
    headers: { 'Content-Type': extensionArchiveMediaType },
    body: archive,
  });
export type ExtensionReleaseReference = {
  owner: string;
  repository: string;
  release_id: number;
};

export type ExtensionLifecycleAction = 'enable' | 'disable' | 'quarantine';

export const upgradeExtension = (
  id: string,
  input: ExtensionReleaseReference,
) =>
  request(
    `${extensionPath(id)}/upgrade`,
    installationSchema,
    jsonRequest('POST', input),
  );
export const upgradeExtensionFromArchive = (id: string, archive: File) =>
  request(`${extensionPath(id)}/upgrade-archive`, installationSchema, {
    method: 'POST',
    headers: { 'Content-Type': extensionArchiveMediaType },
    body: archive,
  });
/** The installation's configuration editor, or null when it has none. */
export const extensionConfigurationEditor = (id: string) =>
  nullWhenNotFound(
    request(
      `${extensionPath(id)}/configuration-editor`,
      contributionDescriptorSchema,
    ),
  );
/** The configuration editor's native Worker bundle. */
export const extensionConfigurationEditorArtifact = (id: string) =>
  requestText(`${extensionPath(id)}/configuration-editor-artifact`);
export const configureExtension = (id: string, configuration: unknown) =>
  request(
    `${extensionPath(id)}/configuration`,
    installationSchema,
    jsonRequest('PUT', { configuration }),
  );
/** Grants a permission; `destination` approves a private or configured host. */
export const grantExtension = (
  id: string,
  grant_kind: GrantKind,
  grant_id: string,
  destination?: string,
) =>
  requestNoContent(
    `${extensionPath(id)}/grants`,
    jsonRequest('POST', { grant_kind, grant_id, destination }),
  );
export const revokeExtensionGrant = (
  id: string,
  kind: GrantKind,
  grant: string,
) =>
  requestNoContent(
    `${extensionPath(id)}/grants/${encodeURIComponent(kind)}/${encodeURIComponent(grant)}`,
    { method: 'DELETE' },
  );
export const lifecycleExtension = (
  id: string,
  action: ExtensionLifecycleAction,
) =>
  request(
    `${extensionPath(id)}/${action}`,
    installationSchema,
    action === 'quarantine'
      ? jsonRequest('POST', { diagnostic_code: manualQuarantineDiagnosticCode })
      : { method: 'POST' },
  );
export const removeExtension = (id: string) =>
  requestNoContent(extensionPath(id), {
    method: 'DELETE',
  });
