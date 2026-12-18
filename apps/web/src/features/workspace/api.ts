import { z } from 'zod';
import i18n from 'i18next';
import {
  nullWhenNotFound,
  request,
  requestNoContent,
  jsonRequest,
} from '../../api/request';
import { uuidSegment } from '../../api/pathSegments';
import { scopeTypes } from './constants';
import {
  uuid,
  scopeTypeSchema,
  memberSchema,
  invitationSchema,
  roleSchema,
  permissionSchema,
  grantTargetSchema,
  exploreNavigationConfigurationSchema,
  exploreNavigationItemSchema,
  grantInputSchema,
  invitationInputSchema,
  roleInputSchema,
  createdUserSchema,
  createUserInputSchema,
  agentSettingsSchema,
  agentUsageSchema,
  identityProviderSchema,
  roleCodeSchema,
  workspaceExportSchema,
  type GrantTarget,
  type GrantInput,
  type ScopeType,
  type AgentSettings,
} from './schemas';
export type {
  AgentSettings,
  AgentUsage,
  AgentUsageCounts,
  ExploreNavigationEntry,
  ScopeType,
  WorkspaceRole,
} from './schemas';

export const selectedScopeTarget = (
  scopeType: ScopeType,
  scopeTargetId: string,
  workspaceId: string | undefined,
) => (scopeType === scopeTypes.workspace ? (workspaceId ?? '') : scopeTargetId);

export const ensureActiveScopeTarget = (
  input: GrantInput,
  workspaceId: string | undefined,
  targets: readonly GrantTarget[] | undefined,
) => {
  const parsed = grantInputSchema.parse(input);
  if (parsed.scope_type === scopeTypes.workspace) {
    if (!workspaceId || parsed.scope_target_id !== uuid.parse(workspaceId)) {
      throw new Error(i18n.t('errors.workspaceScopeMismatch'));
    }
    return parsed;
  }
  if (!targets?.some((target) => target.id === parsed.scope_target_id)) {
    throw new Error(i18n.t('errors.scopeTargetRequired'));
  }
  return parsed;
};

/** A role grant from a form's fields, for a target that is still active. */
export const grantInputFromForm = (
  value: {
    role_id: string;
    scope_type: ScopeType;
    scope_target_id: string;
  },
  workspaceId: string | undefined,
  activeTargets: Parameters<typeof ensureActiveScopeTarget>[2],
) =>
  ensureActiveScopeTarget(
    {
      role_id: value.role_id,
      scope_type: value.scope_type,
      scope_target_id: selectedScopeTarget(
        value.scope_type,
        value.scope_target_id,
        workspaceId,
      ),
    },
    workspaceId,
    activeTargets,
  );

export const listMembers = () =>
  request('/api/workspace/members', z.array(memberSchema));
export const grantMemberRole = (memberId: string, input: GrantInput) =>
  request(
    `/api/workspace/members/${uuidSegment(memberId)}/grants`,
    z.object({ id: uuid }),
    jsonRequest('POST', grantInputSchema.parse(input)),
  );
export const unlinkMemberIdentity = (memberId: string) =>
  requestNoContent(`/api/workspace/members/${uuidSegment(memberId)}/identity`, {
    method: 'DELETE',
  });
export const revokeMemberRole = (memberId: string, grantId: string) =>
  requestNoContent(
    `/api/workspace/members/${uuidSegment(memberId)}/grants/${uuidSegment(grantId)}`,
    { method: 'DELETE' },
  );
export const transferOwnership = (id: string) =>
  requestNoContent(
    `/api/workspace/members/${uuidSegment(id)}/transfer-ownership`,
    {
      method: 'POST',
    },
  );

export const createWorkspaceUser = (
  input: z.input<typeof createUserInputSchema>,
) =>
  request(
    '/api/workspace/users',
    createdUserSchema,
    jsonRequest('POST', createUserInputSchema.parse(input)),
  );
export const completeOnboarding = (input: {
  invitation_secret: string;
  onboarding_secret: string;
  password: string;
}) =>
  request(
    '/api/onboarding/complete',
    z.object({ membership_id: uuid }),
    jsonRequest('POST', input),
  );

export const listInvitations = () =>
  request('/api/workspace/invitations', z.array(invitationSchema));
export const createInvitation = (
  input: z.input<typeof invitationInputSchema>,
) =>
  request(
    '/api/workspace/invitations',
    invitationSchema,
    jsonRequest('POST', invitationInputSchema.parse(input)),
  );
export const revokeInvitation = (id: string) =>
  requestNoContent(`/api/workspace/invitations/${uuidSegment(id)}`, {
    method: 'DELETE',
  });
export const acceptInvitation = (secret: string) =>
  request(
    '/api/workspace/invitations/accept',
    z.object({ membership_id: uuid }),
    jsonRequest('POST', { secret: z.string().min(1).parse(secret) }),
  );

export const listRoles = () =>
  request('/api/workspace/roles', z.array(roleSchema));
export const listExploreNavigation = () =>
  request('/api/workspace/navigation', exploreNavigationConfigurationSchema);
export const listSidebarExploreNavigation = () =>
  request(
    '/api/workspace/navigation/sidebar',
    z.array(exploreNavigationItemSchema),
  );
export const updateExploreNavigation = (
  configuration: z.input<typeof exploreNavigationConfigurationSchema>,
) =>
  requestNoContent(
    '/api/workspace/navigation',
    jsonRequest(
      'PUT',
      exploreNavigationConfigurationSchema.parse(configuration),
    ),
  );
export const getAgentSettings = () =>
  request('/api/workspace/agent-settings', agentSettingsSchema);
export const updateAgentSettings = (settings: AgentSettings) =>
  request(
    '/api/workspace/agent-settings',
    agentSettingsSchema,
    jsonRequest('PUT', agentSettingsSchema.parse(settings)),
  );
/** The agent's usage in a `YYYY-MM` month in UTC. */
export const getAgentUsage = (month: string) =>
  request(
    `/api/workspace/agent-usage?${new URLSearchParams({ month }).toString()}`,
    agentUsageSchema,
  );
/** The workspace's identity provider, or `null` without one. */
const twoStepRequirementSchema = z.object({
  required: z.boolean(),
  /** Active members who sign in with a password but have no second step. */
  members_without_two_step: z.number().int(),
});

export const getTwoStepRequirement = () =>
  request('/api/workspace/two-step-requirement', twoStepRequirementSchema);

/** Owners only; an owner must use two-step login to require it. */
export const putTwoStepRequirement = (required: boolean) =>
  request(
    '/api/workspace/two-step-requirement',
    twoStepRequirementSchema,
    jsonRequest('PUT', { required }),
  );

export const getIdentityProvider = () =>
  nullWhenNotFound(
    request('/api/workspace/identity-provider', identityProviderSchema),
  );
export const putIdentityProvider = (input: {
  issuer: string;
  client_id: string;
  client_secret?: string;
  display_name: string;
}) =>
  request(
    '/api/workspace/identity-provider',
    identityProviderSchema,
    jsonRequest('PUT', input),
  );
export const updateIdentityProviderState = (input: {
  enabled?: boolean;
  password_sign_in?: string;
}) =>
  request(
    '/api/workspace/identity-provider',
    identityProviderSchema,
    jsonRequest('PATCH', input),
  );
export const deleteIdentityProvider = () =>
  requestNoContent('/api/workspace/identity-provider', { method: 'DELETE' });
export const listAssignableRoles = () =>
  request('/api/workspace/assignable-roles', z.array(roleSchema));
export const listPermissions = () =>
  request('/api/workspace/permissions', z.array(permissionSchema));
export const listGrantTargets = (scope: ScopeType) =>
  request(
    `/api/workspace/grant-targets/${scopeTypeSchema.parse(scope)}`,
    z.array(grantTargetSchema),
  );
export const createRole = (input: z.input<typeof roleInputSchema>) =>
  request(
    '/api/workspace/roles',
    z.object({ id: uuid }),
    jsonRequest('POST', roleInputSchema.parse(input)),
  );
export const updateRole = (
  id: string,
  input: z.input<typeof roleInputSchema>,
) =>
  requestNoContent(
    `/api/workspace/roles/${uuidSegment(id)}`,
    jsonRequest('PUT', roleInputSchema.parse(input)),
  );
export const duplicateRole = (id: string, code: string) =>
  request(
    `/api/workspace/roles/${uuidSegment(id)}/duplicate`,
    z.object({ id: uuid }),
    jsonRequest('POST', {
      code: roleCodeSchema.parse(code),
    }),
  );
export const retireRole = (id: string, replacement_role_id?: string) =>
  requestNoContent(
    `/api/workspace/roles/${uuidSegment(id)}/retire`,
    jsonRequest('POST', {
      ...(replacement_role_id
        ? { replacement_role_id: uuid.parse(replacement_role_id) }
        : {}),
    }),
  );

/** The workspace's most recent full exports, newest first (owners only). */
export const listWorkspaceExports = () =>
  request('/api/workspace/exports', z.array(workspaceExportSchema));

/** Starts a full export, or returns the one already running. */
export const startWorkspaceExport = () =>
  request('/api/workspace/exports', workspaceExportSchema, jsonRequest('POST'));

/** Where a finished export's archive downloads from. */
export const workspaceExportDownloadUrl = (exportId: string) =>
  `/api/workspace/exports/${uuidSegment(exportId)}/download`;
