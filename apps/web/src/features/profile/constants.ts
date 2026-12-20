/** Marks a preset that grants every permission the user can grant. */
export const allTokenPermissions = 'all';

/**
 * Permissions the support preset leaves out: each lets its holder keep or
 * widen access after the token is revoked, by minting tokens, adding or
 * promoting accounts, changing sign-in, or installing extensions that keep
 * running.
 */
const supportAccessExcludedPermissions = [
  'tokens.manage',
  'members.manage',
  'roles.manage',
  'roles.grant',
  'workspace.manage',
  'extensions.manage',
  'solution_packs.manage',
] as const;

/** How long a support token lasts unless its creator picks another expiry. */
const supportAccessTokenDays = 7;

export type TokenPermissionPreset = {
  nameKey: string;
  descriptionKey: string;
  permissions: readonly string[] | typeof allTokenPermissions;
  /** Left out of an `allTokenPermissions` preset. */
  excludedPermissions?: readonly string[];
  /** Filled into an empty expiry when the preset is picked. */
  expiresInDays?: number;
};

export const tokenPermissionPresets: readonly TokenPermissionPreset[] = [
  {
    nameKey: 'profile.catalogGenerator',
    descriptionKey: 'profile.catalogGeneratorDescription',
    permissions: [
      'blueprints.read',
      'blueprints.write',
      'blueprints.publish',
      'contexts.read',
      'contexts.write',
      'records.read',
      'records.write',
      'records.publish',
    ],
  },
  {
    nameKey: 'profile.readOnlyCatalog',
    descriptionKey: 'profile.readOnlyCatalogDescription',
    permissions: ['blueprints.read', 'contexts.read', 'records.read'],
  },
  {
    nameKey: 'profile.recordImporter',
    descriptionKey: 'profile.recordImporterDescription',
    permissions: ['blueprints.read', 'contexts.read', 'records.write'],
  },
  {
    nameKey: 'profile.supportAccess',
    descriptionKey: 'profile.supportAccessDescription',
    permissions: allTokenPermissions,
    excludedPermissions: supportAccessExcludedPermissions,
    expiresInDays: supportAccessTokenDays,
  },
];

/** The longest token label the API accepts. */
export const tokenLabelMaxLength = 120;
export const profileTabIndex = {
  account: 0,
  personalTokens: 1,
  extensionRuns: 2,
} as const;
export const timeZonePickerMaxWidth = 480;
export const numberFormatPickerMaxWidth = timeZonePickerMaxWidth;
/** Shows a format's group and decimal separators. */
export const numberFormatSample = 1_234_567.89;
/** Shows that four-digit numbers such as years stay ungrouped. */
export const numberFormatYearSample = 1990;
/** How often the time zone preview clock advances. */
export const previewRefreshMilliseconds = 30_000;
export const profileAvatarSize = 48;
/** Placeholder widths while the session loads. */
export const profileSkeletonWidth = 180;
export const profileValueSkeletonWidth = 240;
export const tokenSkeletonCount = 2;
export const tokenSkeletonHeight = 176;
export const tokensPath = '/profile/personal-access-tokens';
/** Forms keep a readable column inside the wider settings page. */
export const tokenFormMaxWidth = 720;
/** Mirrors the API's display name rules; the API remains authoritative. */
export const displayNameMinLength = 2;
export const displayNameMaxLength = 64;
/** Letters and digits in words separated by spaces. */
export const displayNameCharacters = /^[\p{Alphabetic}\p{N} ]*$/u;
/** Mirrors the API's avatar upload rules; the API remains authoritative. */
export const avatarMimeTypes = ['image/png', 'image/jpeg'];
export const avatarMaxBytes = 10 * 1024 * 1024;
export const avatarMaxMegabytes = avatarMaxBytes / (1024 * 1024);
/** The API's refusal to delete an account that pays for a workspace. */
export const accountBillingContactCode = 'account_billing_contact';
/** The API's refusal to delete an account that alone owns a workspace. */
export const accountSoleOwnerCode = 'account_sole_owner';
/** How often the session refreshes while an uploaded avatar is processed. */
export const avatarPollMilliseconds = 1_000;
