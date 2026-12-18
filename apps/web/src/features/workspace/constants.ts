import {
  millisecondsPerDay,
  millisecondsPerSecond,
} from '../../time/durations';
/** What a role grant applies to: the whole workspace or one part of it. */
export const scopeTypes = {
  workspace: 'workspace',
  blueprintFamily: 'blueprint_family',
  record: 'record',
  contextSubtree: 'context_subtree',
} as const;
export const ownerRoleCode = 'owner';
/** How long a new invitation stays open unless the inviter changes it. */
export const defaultInvitationLifetimeMilliseconds = 7 * millisecondsPerDay;
/** A custom role code: lowercase, starting with a letter. */
export const roleCodePattern = /^[a-z][a-z0-9_-]*$/;
export const activeMemberState = 'active';
/** Width of a shortcut's visible roles select. */
export const navigationRolesWidth = 220;
/** Widest a section name field grows. */
export const navigationSectionNameMaxWidth = 360;
/** The longest Explore navigation section label the API accepts. */
export const exploreNavigationSectionMaxLength = 64;
/** Fits the longest color name with its swatch. */
export const tagColorSelectMinWidth = 180;
/** How the agent's bulk value edits are approved; see the API's settings. */
export const bulkEditPolicies = ['per_proposal', 'per_record'] as const;
/** The highest per-edit record limit a workspace may set. */
export const maxBulkEditMaxRecords = 5_000;
/** Width of the bulk edit limit field. */
export const bulkEditLimitFieldWidth = 220;
/** How many months, this one included, the agent usage report offers. */
export const agentUsageMonthsShown = 12;
/** Width of the agent usage month select. */
export const agentUsageMonthFieldWidth = 220;
/** The share of the token budget, in percent, past which usage shows a warning. */
export const agentBudgetWarningPercent = 80;

/** The longest team name the API accepts, in characters. */
export const teamNameMaxLength = 200;
/** The longest team code the API accepts; codes are ASCII, so bytes. */
export const teamCodeMaxLength = 128;

/** Who may sign in with a password once a workspace has a provider. */
export const passwordSignInPolicies = {
  all: 'all',
  owners: 'owners',
} as const;

/** What the role dialog does to a custom role. */
export const roleDialogActions = {
  duplicate: 'duplicate',
  rename: 'rename',
  retire: 'retire',
} as const;

/** The states of a full workspace export; see the API's workspace exports. */
export const workspaceExportStatuses = {
  queued: 'queued',
  running: 'running',
  ready: 'ready',
  failed: 'failed',
  expired: 'expired',
} as const;
/** Who started a workspace export. */
export const workspaceExportRequesters = {
  member: 'member',
  operator: 'operator',
} as const;
/** How often a queued or running export's progress is refreshed. */
export const workspaceExportPollMilliseconds = 2 * millisecondsPerSecond;
