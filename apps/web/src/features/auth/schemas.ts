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
      agents_manage: z.boolean().default(false),
      workspace_manage: z.boolean().default(false),
      extensions_read: z.boolean(),
      extensions_manage: z.boolean(),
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
});

export type Session = z.infer<typeof sessionSchema>;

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

/** Seeded per-role accounts sharing one password; `null` unless configured. */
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
