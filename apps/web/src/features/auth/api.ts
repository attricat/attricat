import {
  ApiRequestError,
  nullWhenNotFound,
  request,
  requestNoContent,
  requestUpload,
  jsonRequest,
} from '../../api/request';
import { httpStatus } from '../../api/httpStatus';
import type { AccessTargetKind } from './capabilities';
import {
  ownAvatarSchema,
  sessionSchema,
  discoverySchema,
  sampleLoginsSchema,
  singleSignOnStartSchema,
  invitationOptionsSchema,
  identityLinkStatusSchema,
  passwordResetAccountSchema,
  type UserPreferences,
  accessSchema,
  signInResultSchema,
  accountWorkspacesSchema,
  twoStepStatusSchema,
  totpEnrolmentSchema,
  recoveryCodesSchema,
} from './schemas';
export type { Session, SampleLogins } from './schemas';

/** The deployment's sample accounts, or with an identifier, the sample
 * accounts that workspace's sign-in page offers. */
export const fetchSampleLogins = async (loginIdentifier?: string) =>
  request(
    loginIdentifier === undefined
      ? '/api/auth/sample-logins'
      : `/api/auth/sample-logins?${new URLSearchParams({ login_identifier: loginIdentifier })}`,
    sampleLoginsSchema,
  );

export const discoverWorkspace = async (loginIdentifier: string) => {
  return request(
    '/api/auth/discover',
    discoverySchema,
    jsonRequest('POST', { login_identifier: loginIdentifier }),
  );
};

/**
 * Proves the password. Without `loginIdentifier`, the account's workspaces
 * are offered once every step is done, unless it has only one.
 */
export const login = async ({
  email,
  invitationSecret,
  loginIdentifier,
  password,
}: {
  email: string;
  invitationSecret?: string;
  loginIdentifier?: string;
  password: string;
}) =>
  request(
    '/api/auth/login',
    signInResultSchema,
    jsonRequest('POST', {
      ...(loginIdentifier ? { login_identifier: loginIdentifier } : {}),
      email,
      password,
      invitation_secret: invitationSecret,
    }),
  );

/** The second step: an authenticator or recovery code. */
export const submitTwoStepCode = (ticket: string, code: string) =>
  request(
    '/api/auth/login/two-step',
    signInResultSchema,
    jsonRequest('POST', { ticket, code }),
  );

/** The workspace a sign-in that passed every other step enters. */
export const chooseSignInWorkspace = (ticket: string, workspaceId: string) =>
  request(
    '/api/auth/login/workspace',
    sessionSchema,
    jsonRequest('POST', { ticket, workspace_id: workspaceId }),
  );

/** The signed-in account's workspaces. */
export const fetchAccountWorkspaces = () =>
  request('/api/auth/workspaces', accountWorkspacesSchema);

/** Moves this browser's session to another of the account's workspaces. */
export const switchWorkspace = (workspaceId: string) =>
  request(
    '/api/auth/workspaces/switch',
    sessionSchema,
    jsonRequest('POST', { workspace_id: workspaceId }),
  );

export const fetchTwoStepStatus = () =>
  request('/api/auth/two-step', twoStepStatusSchema);

/** A new authenticator secret, active once a code from it is confirmed. */
export const beginTotpEnrolment = () =>
  request(
    '/api/auth/two-step/totp',
    totpEnrolmentSchema,
    jsonRequest('POST', {}),
  );

/** Turns two-step login on; the recovery codes are shown only now. */
export const confirmTotpEnrolment = (code: string) =>
  request(
    '/api/auth/two-step/totp/confirm',
    recoveryCodesSchema,
    jsonRequest('POST', { code }),
  );

export const regenerateRecoveryCodes = (code: string) =>
  request(
    '/api/auth/two-step/recovery-codes',
    recoveryCodesSchema,
    jsonRequest('POST', { code }),
  );

export const disableTwoStep = (code: string, password?: string) =>
  requestNoContent(
    '/api/auth/two-step/disable',
    jsonRequest('POST', { code, ...(password ? { password } : {}) }),
  );

/** Proves a code for this session, which its workspace may require. */
export const verifySessionTwoStep = (code: string) =>
  request(
    '/api/auth/two-step/verify',
    sessionSchema,
    jsonRequest('POST', { code }),
  );

export const startSingleSignOn = (
  loginIdentifier: string,
  invitationSecret?: string,
) =>
  request(
    '/api/auth/oidc/start',
    singleSignOnStartSchema,
    jsonRequest('POST', {
      login_identifier: loginIdentifier,
      ...(invitationSecret ? { invitation_secret: invitationSecret } : {}),
    }),
  );

/** Signs on through the provider the operator routed the email's domain to. */
export const startSingleSignOnByEmail = (email: string) =>
  request(
    '/api/auth/oidc/start',
    singleSignOnStartSchema,
    jsonRequest('POST', { email }),
  );

/** How an invitation can be accepted, or `null` for an unusable secret. */
export const getInvitationOptions = async (secret: string) => {
  try {
    return await request(
      '/api/auth/oidc/invitation',
      invitationOptionsSchema,
      jsonRequest('POST', { secret }),
    );
  } catch (error) {
    if (
      error instanceof ApiRequestError &&
      error.status === httpStatus.unprocessableEntity
    )
      return null;
    throw error;
  }
};

/** Starts linking the signed-in account to the workspace's provider. */
export const startIdentityLink = () =>
  request(
    '/api/auth/oidc/link',
    singleSignOnStartSchema,
    jsonRequest('POST', {}),
  );

/** The caller's link to the workspace's provider, or `null` without one. */
export const getIdentityLinkStatus = () =>
  nullWhenNotFound(request('/api/auth/oidc/link', identityLinkStatusSchema));

export const requestPasswordReset = async (email: string) => {
  return requestNoContent(
    '/api/auth/password-reset',
    jsonRequest('POST', { email }),
  );
};

/** The account a reset link would change; the link stays usable. */
export const inspectPasswordReset = (token: string) =>
  request(
    '/api/auth/password-reset/inspect',
    passwordResetAccountSchema,
    jsonRequest('POST', { token }),
  );

export const confirmPasswordReset = async (token: string, password: string) => {
  return requestNoContent(
    '/api/auth/password-reset/confirm',
    jsonRequest('POST', { token, password }),
  );
};

/** The most targets one access check may name. */
export const maxAccessTargets = 500;

/** Which of `ids` the caller holds `permission` on. */
export const checkAccess = (
  permission: string,
  kind: AccessTargetKind,
  ids: readonly string[],
) =>
  request(
    '/api/auth/access',
    accessSchema,
    jsonRequest('POST', { permission, kind, ids }),
  );

export const currentSession = async () => {
  try {
    return await request('/api/auth/session', sessionSchema);
  } catch (error) {
    if (
      error instanceof ApiRequestError &&
      error.status === httpStatus.unauthorized
    )
      return null;
    throw error;
  }
};

/** Changes the named preferences and returns the updated session. */
export const updatePreferences = (preferences: Partial<UserPreferences>) =>
  request(
    '/api/auth/preferences',
    sessionSchema,
    jsonRequest('PATCH', preferences),
  );

export const updateDisplayName = (displayName: string) =>
  request(
    '/api/auth/display-name',
    sessionSchema,
    jsonRequest('PUT', { display_name: displayName }),
  );

/** Replaces the session: every other browser of the account signs out. */
export const changePassword = (currentPassword: string, newPassword: string) =>
  request(
    '/api/auth/password',
    sessionSchema,
    jsonRequest('POST', {
      current_password: currentPassword,
      new_password: newPassword,
    }),
  );

/**
 * Deletes the signed-in person's account, in every workspace. An account
 * with a password proves it again.
 */
export const deleteAccount = (currentPassword?: string) =>
  requestNoContent(
    '/api/auth/account/delete',
    jsonRequest('POST', { current_password: currentPassword }),
  );

export const clearDisplayName = () =>
  request('/api/auth/display-name', sessionSchema, { method: 'DELETE' });

export const uploadAvatar = (
  file: File,
  onProgress?: (progress: number) => void,
) => {
  const data = new FormData();
  data.append('file', file);
  return requestUpload(
    '/api/auth/avatar',
    data,
    ownAvatarSchema,
    onProgress,
    'PUT',
  );
};

export const removeAvatar = () =>
  requestNoContent('/api/auth/avatar', { method: 'DELETE' });

export const logout = () =>
  requestNoContent('/api/auth/logout', { method: 'POST' });
