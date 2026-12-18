/** What a usage limit measures (`UsageMeter` on the server). */
export const usageMeters = {
  records: 'records',
  files: 'files',
} as const;
export type UsageMeterCode = (typeof usageMeters)[keyof typeof usageMeters];

/** Where a workspace stands against one limit (`UsageState` on the server). */
export const usageStates = {
  ok: 'ok',
  warning: 'warning',
  overLimit: 'over_limit',
  blocked: 'blocked',
} as const;
export type UsageStateCode = (typeof usageStates)[keyof typeof usageStates];

/** How long usage stays fresh; creating records changes it gradually. */
export const usageStaleTimeMs = 5 * 60_000;

/** The full bar of a usage meter. */
export const fullUsagePercent = 100;

/** Session storage key of the banner state a person dismissed. */
export const dismissedUsageBannerKey = 'attricat.usage-banner.dismissed';

export const workspaceUsagePath = '/api/workspace/usage';
export const usageSettingsRoute = '/manage/workspace/usage';
