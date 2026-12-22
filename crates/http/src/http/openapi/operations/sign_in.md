# Sign-in and account

Browser sessions, two-step login, single sign-on, personal API tokens, and your own account and preferences.

`POST /auth/login` sets an HttpOnly `attricat_session` cookie and a readable `attricat_csrf` cookie. Every unsafe request made with the cookie must also send `X-Attricat-Csrf` with the CSRF cookie's value. Integrations should use a personal API token instead.

## POST /auth/discover

Look up a workspace's sign-in methods

Resolves a workspace identifier and returns its display `name` and sign-in methods. Rate-limited.

## POST /auth/login

Sign in with a password

Takes `email` and `password`. An optional `login_identifier` names the workspace, and an optional `invitation_secret` accepts that workspace's invitation in the same step.

Returns the session and sets the cookies, or `{"sign_in_step": "two_step" | "choose_workspace", "ticket", "expires_at"}` (with `workspaces` for a choice) when another step follows. Wrong or unknown credentials and unknown identifiers return the same `401 invalid_credentials`. Too many attempts return `429 rate_limited`.

## POST /auth/login/two-step

Finish a sign-in with a two-step code

`{"ticket", "code"}`: an authenticator or recovery code for a sign-in that asked for one. Returns the session or the workspace choice; `422 two_step_code_invalid`, or `410 sign_in_expired` once the ticket is spent, expired or out of tries.

## POST /auth/login/workspace

Finish a sign-in by choosing a workspace

`{"ticket", "workspace_id"}`: the workspace the sign-in enters. `404` for a workspace the account is not in, `410 sign_in_expired` for a spent ticket.

## POST /auth/renew

Renew the session

## POST /auth/logout

Sign out

Signing out works in a suspended workspace too.

## GET /auth/session

Read your identity and capabilities

## GET /auth/workspaces

List your workspaces

The signed-in account's active workspaces, with `current` and `switchable`. Browser sessions only.

## POST /auth/workspaces/switch

Switch workspace

`{"workspace_id"}`: moves this password session to another of the account's workspaces; returns the new session with new cookies, and the sign-in's age carries over. `404` for a workspace the account is not in, `409 workspace_switch_requires_sign_in` for single sign-on sessions or workspaces that restrict passwords.

## GET /auth/two-step

Read your two-step login

Your [two-step login](/operate/workspaces/#two-step-login): `available`, `enabled`, `recovery_codes_remaining`, `required`.

## POST /auth/two-step/totp

Start setting up an authenticator

Returns `secret` and `otpauth_uri`. Browser sessions only.

## POST /auth/two-step/totp/confirm

Turn two-step login on

`{"code"}` turns two-step login on and returns the ten `recovery_codes` once. Browser sessions only.

## POST /auth/two-step/recovery-codes

Replace your recovery codes

Takes `{"code"}`.

## POST /auth/two-step/disable

Turn two-step login off

Takes `{"code", "password"}`. `409 two_step_required` while a workspace of the account requires it.

## POST /auth/two-step/verify

Pass the second step for this session

`{"code"}`: passes the second step for this session in a workspace that requires it. Returns the session.

## POST /auth/password

Change your password

Changes your own password from a signed-in browser, `{"current_password", "new_password"}`. Ends your other browser sessions, keeps personal API tokens, and returns the replacement session.

## POST /auth/password-reset

Request a password reset link

Takes `{"email"}`. A reset for a demo account answers like any other but sends no email.

## POST /auth/password-reset/inspect

Read whose password a reset link changes

Returns `{"email"}` of the account a reset link's `{"token"}` would change, without using the link up. An unusable link returns `422 password_reset_invalid`.

## POST /auth/password-reset/confirm

Set a password from a reset link

Takes `{"token", "password"}`.

## POST /auth/account/delete

Delete your account

Deletes your own account in every workspace from a signed-in browser, with `{"current_password"}` if the account has a password. `409 account_billing_contact` while you are a workspace's billing contact, and `409 account_sole_owner` while you are its only owner. It cannot be undone; see [Deleting your account](/operate/workspaces/#deleting-your-account).

## POST /onboarding/complete

Set a new user's password

Sets a new user's password from their onboarding link: `{"invitation_secret", "onboarding_secret", "password"}`.

## PATCH /auth/preferences

Change your display preferences

`time_zone` (an IANA name such as `Europe/Warsaw`), `language` (`en` or `pl`), `color_mode` (`light` or `dark`) and `format_locale` (a locale such as `pl-PL` whose conventions format numbers). A field you leave out keeps its value; `null` clears it. Returns the session.

## PUT /auth/display-name

Set your display name

`{"display_name"}` with 2 to 64 letters, digits, and spaces. Returns the session.

## DELETE /auth/display-name

Clear your display name

Returns the session.

## PUT /auth/avatar

Upload your avatar

`multipart/form-data` with one `file` part.

## DELETE /auth/avatar

Remove your avatar

## POST /auth/access

Check your permissions on resources

Which of the named records, blueprints or contexts (`kind`, `ids`, at most 500) the caller holds a `permission` on, counting record, blueprint-family and context-subtree grants.

## POST /auth/oidc/start

Start a single sign-on

Starts a sign-in through the workspace's identity provider and returns `authorization_url`. Takes `invitation_secret` to accept an invitation.

## GET /auth/oidc/callback/{workspace_id}

Finish a single sign-on

Where the identity provider sends the browser back. It sets the session and redirects to the web app.

## POST /auth/oidc/invitation

Read how an invitation can be accepted

From an invitation's `secret`, its `login_identifier`, provider `display_name`, and `password_allowed`: whether `POST /auth/login` with `invitation_secret` can accept it.

## GET /auth/oidc/link

Read whether your account is linked to the provider

## POST /auth/oidc/link

Start linking your account to the provider

## POST /auth/cli-login/requests

Start a command-line login

What `acli login` calls first, with the digest of a verifier it keeps, a client name and, when it listens on a loopback port, that port. Returns a user code and the `verification_url` of the web page that approves it. The request expires after ten minutes.

## GET /auth/cli-login/requests/{user_code}

Read a command-line login request

What the approval page shows: the client name and code.

## POST /auth/cli-login/requests/{user_code}/approve

Approve a command-line login

Needs a browser session, not a token, and `tokens.manage`.

## POST /auth/cli-login/requests/{user_code}/deny

Deny a command-line login

Needs a browser session, not a token.

## POST /auth/cli-login/token

Redeem a command-line login

Takes the approved request once, with its verifier, and issues a personal API token that holds the permissions the person has in the workspace at that moment. A client that polls is told `cli_login_pending` until a decision.

## GET /personal-access-tokens

List your personal API tokens

## POST /personal-access-tokens

Create a personal API token

The secret is returned once.

## DELETE /personal-access-tokens/{token_id}

Revoke a personal API token
