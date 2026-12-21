import { z } from 'zod';
import { tagColorSchema } from '../tag-colors/schemas';
import i18n from 'i18next';
import {
  bulkEditPolicies,
  exploreNavigationSectionMaxLength,
  maxBulkEditMaxRecords,
  roleCodePattern,
  scopeTypes,
  workspaceExportRequesters,
  workspaceExportStatuses,
} from './constants';

export const uuid = z.uuid();
export const scopeTypeSchema = z.enum(scopeTypes);
const grantSchema = z.object({
  id: uuid,
  role_id: uuid,
  role_code: z.string(),
  scope_type: scopeTypeSchema,
  scope_target_id: uuid,
});
export const memberSchema = z.object({
  id: uuid,
  user_id: uuid,
  email: z.string(),
  display_name: z.string().nullable(),
  /** The member's ready avatar in this workspace. */
  avatar_file_id: uuid.nullable().default(null),
  state: z.enum(['active', 'inactive']),
  identity_linked: z.boolean().default(false),
  created_at: z.string(),
  updated_at: z.string(),
  grants: z.array(grantSchema),
});
export const invitationSchema = z.object({
  id: uuid,
  invitee_email: z.string(),
  inviter_user_id: uuid,
  inviter_email: z.string(),
  role_id: uuid,
  role_code: z.string(),
  scope_type: scopeTypeSchema,
  scope_target_id: uuid,
  expires_at: z.string(),
  accepted_at: z.string().nullable(),
  accepted_by_user_id: uuid.nullable(),
  revoked_at: z.string().nullable(),
  created_at: z.string(),
});
export const roleSchema = z.object({
  id: uuid,
  code: z.string(),
  is_system: z.boolean(),
  permissions: z.array(z.string()),
  created_at: z.string(),
});
export const permissionSchema = z.object({
  code: z.string(),
  description: z.string(),
});
export const grantTargetSchema = z.object({ id: uuid, label: z.string() });
export const exploreNavigationEntrySchema = z.object({
  blueprint_code: z.string().min(1),
  visible_to_role_codes: z.array(z.string()).default([]),
  section: z.string().min(1).max(exploreNavigationSectionMaxLength).optional(),
});
/** Shortcuts with the sections they may name, in sidebar order. */
export const exploreNavigationConfigurationSchema = z.object({
  explore_navigation: z.array(exploreNavigationEntrySchema),
  sections: z.array(z.string().min(1).max(exploreNavigationSectionMaxLength)),
});
export const exploreNavigationItemSchema = exploreNavigationEntrySchema
  .pick({
    blueprint_code: true,
  })
  .extend({
    blueprint_name: z.string(),
    color: tagColorSchema.optional(),
    section: z.string().optional(),
  });

export const permissionCodesSchema = z
  .array(z.string())
  .refine((permissions) => new Set(permissions).size === permissions.length, {
    error: () => i18n.t('errors.permissionsUnique'),
  });
export const grantInputSchema = z.object({
  role_id: uuid,
  scope_type: scopeTypeSchema,
  scope_target_id: uuid,
});
export const invitationInputSchema = grantInputSchema.extend({
  email: z.string(),
  expires_at: z.string().datetime({ offset: true }),
});
export const roleCodeSchema = z.string().regex(roleCodePattern);
export const roleInputSchema = z.object({
  code: roleCodeSchema,
  permissions: permissionCodesSchema,
});

export type WorkspaceRole = z.infer<typeof roleSchema>;
export type Invitation = z.infer<typeof invitationSchema>;
export type GrantTarget = z.infer<typeof grantTargetSchema>;
export type ScopeType = z.infer<typeof scopeTypeSchema>;
export type GrantInput = z.infer<typeof grantInputSchema>;
export type ExploreNavigationConfiguration = z.infer<
  typeof exploreNavigationConfigurationSchema
>;
export type ExploreNavigationItem = z.infer<typeof exploreNavigationItemSchema>;
export type ExploreNavigationEntry = z.infer<
  typeof exploreNavigationEntrySchema
>;

export const createdUserSchema = z.object({
  user_id: uuid,
  invitation: invitationSchema.nullable(),
});
export const createUserInputSchema = invitationInputSchema.extend({
  display_name: z.string().min(1).optional(),
});

/** Whether the workspace requires two-step login, and who lacks it. */
export const twoStepRequirementSchema = z.object({
  required: z.boolean(),
  /** Active members who sign in with a password but have no second step. */
  members_without_two_step: z.number().int(),
});
export const identityProviderSchema = z.object({
  issuer: z.string(),
  client_id: z.string(),
  display_name: z.string(),
  verified_at: z.string().nullable(),
  enabled: z.boolean(),
  password_sign_in: z.string(),
  redirect_uri: z.string().nullable(),
  updated_at: z.string(),
});
export type IdentityProvider = z.infer<typeof identityProviderSchema>;
export const agentSettingsSchema = z.object({
  bulk_edits: z.enum(bulkEditPolicies),
  bulk_edit_max_records: z.number().int().min(1).max(maxBulkEditMaxRecords),
});
export type AgentSettings = z.infer<typeof agentSettingsSchema>;
const agentUsageCountsSchema = z.object({
  runs: z.number().int(),
  model_calls: z.number().int(),
  failed_model_calls: z.number().int(),
  input_tokens: z.number().int(),
  output_tokens: z.number().int(),
  tool_calls: z.number().int(),
});
export type AgentUsageCounts = z.infer<typeof agentUsageCountsSchema>;
export const agentUsageSchema = z.object({
  month: z.string(),
  budget_tokens: z.number().int().nullable(),
  used_tokens: z.number().int(),
  totals: agentUsageCountsSchema,
  models: z.array(agentUsageCountsSchema.extend({ model: z.string() })),
  users: z.array(
    agentUsageCountsSchema.extend({
      user_id: z.string(),
      display_name: z.string().nullable(),
      email: z.string().nullable(),
    }),
  ),
});
export type AgentUsage = z.infer<typeof agentUsageSchema>;
export type WorkspaceMember = z.infer<typeof memberSchema>;

const instant = z.string().datetime({ offset: true });
export const workspaceExportSchema = z.object({
  id: uuid,
  status: z.enum(workspaceExportStatuses),
  requested_by: z.enum(workspaceExportRequesters),
  requested_by_user_id: uuid.nullable(),
  records_total: z.number(),
  records_done: z.number(),
  files_total: z.number(),
  files_done: z.number(),
  bytes_written: z.number(),
  byte_size: z.number().nullable(),
  failure_code: z.string().nullable(),
  created_at: instant,
  started_at: instant.nullable(),
  completed_at: instant.nullable(),
  expires_at: instant.nullable(),
});
export type WorkspaceExport = z.infer<typeof workspaceExportSchema>;
