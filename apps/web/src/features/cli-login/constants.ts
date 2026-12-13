/** The page that approves `acli login`, as the server's `CLI_LOGIN_URL` names it. */
export const cliLoginPath = '/cli-login';

/** How long the token an approved login issues lasts, as the server sets it. */
export const cliLoginTokenLifetimeDays = 30;

/** Two groups of four Crockford base32 digits, as `acli` shows the code. */
export const userCodeLength = 9;
export const userCodePlaceholder = 'ABCD-EFGH';

/**
 * Where a listening `acli` waits for the browser. The page leaves only for
 * this address, whatever the server answered.
 */
export const loopbackCallbackOrigin = 'http://127.0.0.1:';

export const cliLoginDecisions = {
  approved: 'approved',
  denied: 'denied',
} as const;

export const cliLoginFormMaxWidth = 560;
