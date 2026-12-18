import { z } from 'zod';
import { colorModes } from '../../app/theme';
import { supportedLanguages } from '../../i18n';
import { FILE_STATUS_VALUES } from '../files/constants';

export const ownAvatarSchema = z.object({
  file_id: z.uuid(),
  status: z.enum(FILE_STATUS_VALUES),
});

export const sessionSchema = z.object({
  user_id: z.uuid(),
  display_name: z.string().nullable(),
  email: z.string(),
  /** IANA zone for rendering instants; `null` follows the browser zone. */
  time_zone: z.string().nullable().default(null),
  /**
   * The interface language; `null` follows the installation default, then
   * the browser. A language this build lacks counts as no preference.
   */
  language: z.enum(supportedLanguages).nullable().default(null).catch(null),
  /** The color mode; `null` follows the device. */
  color_mode: z.enum(colorModes).nullable().default(null).catch(null),
  /**
   * BCP 47 locale whose conventions format numbers; `null` follows the
   * interface language.
   */
  format_locale: z.string().nullable().default(null),
  /** The caller's avatar in this workspace, including one still processing. */
  avatar: ownAvatarSchema.nullable().default(null),
  workspace_id: z.uuid(),
  login_identifier: z.string(),
  workspace_name: z.string(),
  /** The account has a password it may change in this workspace. */
  password_change_available: z.boolean().default(false),
  capabilities: z
    .object({
      audit_read: z.boolean(),
      data_health_read: z.boolean().default(false),
      members_manage: z.boolean(),
      roles_manage: z.boolean(),
      roles_grant: z.boolean().default(false),
      tokens_manage: z.boolean(),
      workspace_navigation_manage: z.boolean(),
      tag_colors_manage: z.boolean().default(false),
      usage_read: z.boolean().default(false),
      agents_manage: z.boolean().default(false),
      workspace_manage: z.boolean().default(false),
      extensions_read: z.boolean(),
      extensions_manage: z.boolean(),
      solution_packs_manage: z.boolean().default(false),
      workflows_read: z.boolean().default(false),
      workflows_manage: z.boolean().default(false),
      rules_read: z.boolean().default(false),
      rules_manage: z.boolean().default(false),
      records_publish: z.boolean().default(false),
      records_unlock: z.boolean().default(false),
      records_delete: z.boolean().default(false),
      blueprints_write: z.boolean().default(false),
      records_write: z.boolean().default(false),
      records_read: z.boolean().default(false),
      blueprints_publish: z.boolean().default(false),
      contexts_write: z.boolean().default(false),
      agents_run: z.boolean().default(false),
    })
    .optional(),
  agents_configured: z.boolean().default(false),
  /** `false` while the deployment operator has agents off for the workspace. */
  agents_enabled: z.boolean().default(true),
  /**
   * The workspace requires two-step login and this session has not passed
   * it: until it does, it may only set two-step login up or prove it.
   */
  two_step_pending: z.boolean().default(false),
});

export type Session = z.infer<typeof sessionSchema>;

/** The steps a password sign-in can need before it has a session. */
export const signInSteps = {
  twoStep: 'two_step',
  chooseWorkspace: 'choose_workspace',
} as const;

/** A workspace the signed-in account belongs to. */
export const accountWorkspaceSchema = z.object({
  id: z.uuid(),
  name: z.string(),
  login_identifier: z.string(),
  /** Otherwise the account signs in there through its provider. */
  password_allowed: z.boolean(),
  oidc: z.object({ display_name: z.string() }).nullable().default(null),
});

export type AccountWorkspace = z.infer<typeof accountWorkspaceSchema>;

const pendingSignInSchema = z.discriminatedUnion('sign_in_step', [
  z.object({
    sign_in_step: z.literal(signInSteps.twoStep),
    ticket: z.string(),
    expires_at: z.string(),
  }),
  z.object({
    sign_in_step: z.literal(signInSteps.chooseWorkspace),
    ticket: z.string(),
    expires_at: z.string(),
    workspaces: z.array(accountWorkspaceSchema),
  }),
]);

export type PendingSignIn = z.infer<typeof pendingSignInSchema>;

/** What a sign-in step answers: a session, or the next step. */
export const signInResultSchema = z.union([pendingSignInSchema, sessionSchema]);

export type SignInResult = z.infer<typeof signInResultSchema>;

export const isPendingSignIn = (
  result: SignInResult,
): result is PendingSignIn => 'sign_in_step' in result;

export const accountWorkspacesSchema = z.object({
  workspaces: z.array(
    accountWorkspaceSchema.extend({
      current: z.boolean(),
      /** The session can move there without signing in again. */
      switchable: z.boolean(),
    }),
  ),
});

export const twoStepStatusSchema = z.object({
  /** The deployment can offer two-step login. */
  available: z.boolean(),
  enabled: z.boolean(),
  recovery_codes_remaining: z.number().int(),
  /** A workspace of the account requires it, so it cannot be turned off. */
  required: z.boolean(),
});

export const totpEnrolmentSchema = z.object({
  secret: z.string(),
  otpauth_uri: z.string(),
});

export const recoveryCodesSchema = z.object({
  recovery_codes: z.array(z.string()),
});

/**
 * The account's display preferences. A change names only the ones it sets;
 * `null` clears one.
 */
export type UserPreferences = Pick<
  Session,
  'time_zone' | 'language' | 'color_mode' | 'format_locale'
>;

export const discoverySchema = z.object({
  login_identifier: z.string(),
  /** The workspace's display name, shown on its sign-in page. */
  name: z.string(),
  sign_in_methods: z.array(z.string()),
  oidc: z.object({ display_name: z.string() }).nullable().default(null),
  password_restricted: z.boolean().default(false),
});

/** Where to send the browser to sign in at the identity provider. */
export const singleSignOnStartSchema = z.object({
  authorization_url: z.string(),
});

/** How someone holding an invitation's secret can accept it. */
export const invitationOptionsSchema = z.object({
  login_identifier: z.string(),
  display_name: z.string().nullable(),
  password_allowed: z.boolean(),
});

export const passwordResetAccountSchema = z.object({ email: z.string() });

export const identityLinkStatusSchema = z.object({
  display_name: z.string(),
  linked: z.boolean(),
});

/** Seeded per-role accounts sharing one password, of the deployment or of a
 * demo workspace; `null` unless configured. `demo` marks shared visitor
 * accounts. */
export const sampleLoginsSchema = z
  .object({
    demo: z.boolean(),
    login_identifier: z.string(),
    password: z.string(),
    /** Ordered from least to most privileged. */
    accounts: z.array(z.object({ role: z.string(), email: z.string() })),
  })
  .nullable();

export type SampleLogins = NonNullable<z.infer<typeof sampleLoginsSchema>>;

export const accessSchema = z.object({ granted: z.array(z.uuid()) });
