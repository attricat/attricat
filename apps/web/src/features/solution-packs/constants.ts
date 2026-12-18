/** How often a running install is read again. */
export const installPollInterval = 1_500;

/** How many applied packs the solutions page lists. */
export const installedListLimit = 100;

/** The longest prefix the server accepts. */
export const maximumPrefixLength = 32;

/** Prefixes as the server accepts them for a pack's codes. */
export const prefixPattern = /^[a-z](?:[a-z0-9_]*[a-z0-9])?$/;

/** A needed extension the plan can neither use nor install. */
export const blockedExtensionStatus = 'blocked';

/** A needed extension is installed with settings other than the pack's. */
export const configurationMismatchReason = 'configuration_mismatch';
