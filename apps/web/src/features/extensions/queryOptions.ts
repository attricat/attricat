import { queryOptions } from '@tanstack/react-query';
import {
  extensionConfigurationEditor,
  extensionSecrets,
  installedExtensions,
  registryDetails,
  workspaceExtensionAllowlist,
} from './managementApi';
import { extensionManagementQueryKeys } from './managementQueryKeys';

/** The secrets one installed extension declares and has set, without values. */
export const extensionSecretsOptions = (extensionId: string) =>
  queryOptions({
    queryKey: extensionManagementQueryKeys.secrets(extensionId),
    queryFn: () => extensionSecrets(extensionId),
  });

/** The installation's configuration editor, or null when it has none. */
export const extensionConfigurationEditorOptions = (extensionId: string) =>
  queryOptions({
    queryKey: extensionManagementQueryKeys.configurationEditor(extensionId),
    queryFn: () => extensionConfigurationEditor(extensionId),
  });

/** The extensions installed in the workspace. */
export const installedExtensionsOptions = () =>
  queryOptions({
    queryKey: extensionManagementQueryKeys.installed(),
    queryFn: installedExtensions,
  });

/** A registry extension's details and its reviewed releases. */
export const registryDetailsOptions = (owner: string, repository: string) =>
  queryOptions({
    queryKey: extensionManagementQueryKeys.registry(owner, repository),
    queryFn: () => registryDetails(owner, repository),
  });

/** The operator's extension allowlist for the workspace. */
export const extensionAllowlistOptions = () =>
  queryOptions({
    queryKey: extensionManagementQueryKeys.allowlist(),
    queryFn: workspaceExtensionAllowlist,
  });
