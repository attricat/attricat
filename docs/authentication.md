# Browser Authentication

Attricat keeps account identity separate from authentication providers. The `users` and
`workspace_memberships` tables contain no provider-specific identifier. People
sign in with a local password, or through their workspace's OpenID Connect
provider.

## OpenID Connect sign-in

A workspace has at most one provider, in `workspace_identity_providers`, managed
through [`/workspace/identity-provider`](api.md#identity-provider) or the operator
API. Attricat is a relying party using the authorization code flow with PKCE and a
confidential client. It validates the ID token (signature, issuer, audience,
expiry and nonce, accepting RS256 and ES256) and any `iss` on the callback, then
discards every provider token. The result is an ordinary browser session with
`auth_method = 'oidc'`, so session handling, CSRF, permissions and revocation work
as they do for a password. Client secrets are sealed with
`identity_provider_credential_key`.

`POST /auth/oidc/start` returns the provider URL and sets the `attricat_oidc`
cookie, which holds the PKCE verifier, nonce and a binding secret. Only digests of
those and of the state are stored in `oidc_login_requests`, for ten minutes.
`GET /auth/oidc/callback/{workspace_id}` takes the request once, and only if every
value matches, so a code or link sent to another browser does nothing and values from
another sign-in cannot be swapped in. It always redirects to `/oidc/complete`, naming
only an error code if it failed.

Workspace administrators may be strangers to each other, and one can run a malicious
provider. Three rules contain that:

- **A redirect URI per workspace.** A provider returns a code only to a URI registered
  for that client. With a shared URI, a malicious provider could relay a browser to
  another workspace's client and receive that code at its own token endpoint. This
  depends on the provider matching redirect URIs exactly, so a client must belong to
  one workspace and list only its URI, with no wildcards. The realms from
  `just keycloak` allow any URI and are for local use only.
- **Links per workspace.** The identity is the exact verified `(issuer, subject)` pair
  in `external_identities`, for one workspace and one `users.id`. It signs in only
  there, while that issuer is the workspace's enabled provider and the person is an
  active member. A person who uses the same provider in two workspaces links twice.
- **A secret stays with its client.** Changing the issuer or client ID requires a new
  client secret, because the token request sends the secret to the issuer.

The authorization URL must be HTTPS, like every other provider address.

An identity is never linked by email alone. It is linked in one of two ways:

- **An invitation.** `POST /auth/oidc/start` with `invitation_secret` accepts the
  invitation by signing in. Holding the secret authorizes the link. The provider's
  address, unless it says the address is unverified, must also match the invitee,
  which guards against a forwarded invitation. It creates the account if needed and
  retires any password onboarding link.
- **The signed-in account.** `POST /auth/oidc/link` needs a browser session, and the
  callback must arrive with that same session. When the account has
  `workspace.manage` this is also the test sign-in that sets `verified_at`, without
  which a provider cannot be enabled.

An identity linked to another account in the workspace is refused, never moved.
`DELETE /workspace/members/{id}/identity` (`workspace.manage`) removes a member's
links in this workspace and ends their OIDC sessions here.

Anyone can start a sign-in and the app sees no client address, so a workspace keeps
at most 10,000 pending requests and drops the oldest. Each start also fetches the
provider's metadata, so rate-limit `/api/auth/oidc/start` at your proxy.

Workspace administrators choose the issuer and the provider's metadata chooses the
other endpoints, so each provider request is checked: HTTPS only (HTTP also under
`ATTRICAT_DEVTOOLS`), no redirects or proxies, a bounded response, and only public
addresses unless the deployment lists the host in `OIDC_ALLOWED_PRIVATE_HOSTS`. The
connection is pinned to the addresses that passed the check.

### Email-domain routing

`POST /auth/oidc/start` accepts `{"email"}` instead of `{"login_identifier"}`.
The operator maps email domains to workspaces with
`PUT /operator/workspaces/{workspace_id}/sign-in-domains` `{"domains":[…]}`;
each domain belongs to at most one workspace. When the address's domain is
mapped to a workspace whose provider is enabled, the sign-in starts there and
the address is passed to the provider as `login_hint`. Any other domain, mapped
or not, gets the same `404 sign_in_domain_unknown`, and lookups of unmapped
domains are rate-limited like unknown identifiers. The answer depends only on
the domain, never on whether the address has an account. Attricat does not
verify that a workspace owns its domains; the operator must.

### Trying it locally

`just keycloak` starts Keycloak in the worktree's stack with two realms, so two
workspaces can have different issuers. Both have the client `attricat` with the
secret `attricat-dev-secret`. Sign in as `ada@acme.example` or
`grace@globex.example`, with the password `dev-password`. Use the issuer
`http://127.0.0.1:$KEYCLOAK_PORT/realms/acme` under **Manage → Workspace management
→ Sign-in**; plain HTTP is accepted only with `ATTRICAT_DEVTOOLS`. `just setup`
writes the local callback for `127.0.0.1`, so a browser on another address needs
`OIDC_CALLBACK_URL` set to match it.

### Restricting passwords

`password_sign_in = 'owners'` leaves a password only to active owners, as the way
back in if the provider fails. An owner who only signs in through the provider has
no such password; the operator's owner invitation is then the way back in. Anyone else gets `403 password_sign_in_disabled`, but
only after giving the correct password, so it reveals nothing to a stranger. New
non-owner invitees receive an acceptance link rather than a password setup link, and
an onboarding link issued earlier stops working. Passwords belong to the account, so
this applies only to signing in to that workspace.

Turning the restriction on ends the password sessions of everyone but active owners,
and so does losing ownership while it is on. Someone already signed in elsewhere
cannot accept a non-owner invitation to a restricted workspace from that session: it
gets the same `403` and the invitation stays pending, to be accepted through the
provider. Outside a restriction, someone with an account and no membership there
accepts by sending `invitation_secret` with `POST /auth/login`, which accepts and
signs in to the invited workspace in one transaction. Turning provider sign-in off for the deployment leaves a restriction in place with no provider
to use, so an owner must lift it before anyone else can sign in.

### Account-wide changes

The display name and time zone belong to the account, which every one of its
workspaces shows. A session from a workspace's provider proves only what that
provider says, and a personal token may have been issued by one, so when the account
is also an active member elsewhere, both get `403 account_change_refused`. A password
session can still make the change.

### Deleting an account

`POST /auth/account/delete` erases the signed-in person's own account, and
`POST /operator/accounts/erase` `{"email"}` does it for a person who cannot,
such as one who can no longer sign in. Workspace administrators cannot: an
account spans workspaces, so they deactivate a member instead.

The self-service route takes a browser session only and follows the rule for
account-wide changes above. An account with a password it may use in the
workspace also sends `current_password`; wrong ones spend the budget of
password changes. A demo account, and any account in a demo workspace, gets
`403 disabled_in_demo`.

What the person wrote and did belongs to the workspaces it happened in, and
keeps pointing at the account. So `erase_account`
(`crates/repository/src/repository/account_erasure.rs`) keeps the `users` row
and removes, in one transaction, everything that identifies the person or lets
the account in:

- The row's address becomes `deleted+<user id>@attricat.invalid`, which is
  under the reserved domain and so cannot be invited or sign in. The display
  name, time zone, language, color mode and number format are cleared, the
  state becomes `inactive`, and `erased_at` is set. The original address is
  free for a new account, which shares nothing with the erased one.
- The password, two-step login, recovery codes, provider links, browser
  sessions, remembered browsers, pending sign-ins and command-line logins,
  onboarding and reset links are deleted. Personal API tokens are revoked
  rather than deleted, because agent runs name the token that started them.
- Every membership becomes inactive and loses its roles, teams and avatar.
  The membership row stays so that assignments, comments and history still
  resolve to someone; the member list leaves erased accounts out, and such a
  membership cannot be reactivated.
- The person's notifications and private saved searches are deleted.
  Invitations to their address are revoked if pending and renamed to the
  placeholder address.

Records, comments, agent conversations, searches saved for the workspace and
audit entries stay, attributed to the placeholder, which the web app shows as
**Deleted user**. The text of audit entries and comments is not rewritten, so
an address someone typed there remains. The address a workspace was created
for (`owner_email` in the operator API) is cleared when it is the erased one.

Erasure is refused with `409 account_sole_owner` while the account is the only
active owner of a workspace that is not being deleted, since nobody could then
manage it. The owner transfers ownership first, or the operator deletes the
workspace, which removes an account that belongs nowhere else. System users
and demo sample accounts are not people's accounts and answer `404`.

Attricat bills nobody, but the operator can tell it who pays for a workspace:
`PUT /operator/workspaces/{id}/billing-contact` `{"email"}` stores that
address in `workspaces.billing_contact_email`, and a control plane sets it
again whenever billing changes hands. The address need not belong to a
member. While an account's address is a workspace's billing contact, the
person's own request is refused with `409 account_billing_contact`: the
subscription lives in another service and would go on charging somebody who
can no longer sign in. They hand billing over to someone else there, or close
the billing account, which is expected to delete the workspace through the
operator API. The operator's erasure is not refused, because the request may
come from someone who cannot do either; its response lists the workspaces the
address was the billing contact of, and the contact stays until the operator
changes it. A deployment that never sets a billing contact refuses nobody for
this reason.

With `ATTRICAT_BILLING_URL` set, the web app's dialog answers a refusal by
linking to the billing page of each workspace the person can settle there,
instead of repeating the generic message: every workspace they are the
billing contact of, and each one they alone own that has no billing contact
(`has_billing_contact` in the refusal's details), where closing the billing
account deletes the workspace. An only owner of a workspace somebody else
pays for gets the generic message, since that billing page is not theirs.

Each workspace the account belonged to records `auth.account_delete`, with the
account as actor, or `metadata.actor = "operator"` and no actor when the
operator erased it.

### Offboarding

Attricat is not told when a provider disables someone. New sign-ins stop at once,
but an existing session lasts until it expires, and renewal cannot keep it past 24
hours. Deactivate the member in Attricat to end access immediately: that revokes their
sessions and their personal API tokens in the workspace, and reactivating them does
not restore those tokens. Disabling someone only at the provider leaves their
personal API tokens working.

Sign-ins and sign-outs are audited as `auth.sign_in` and `auth.sign_out`, with
`metadata.method` on a sign-in, for both passwords and providers. Changing
one's own password is audited as `auth.password_change` in the workspace the
change was made from. Failed sign-ins go
to logs rather than the audit log.

## Local credentials

A user has at most one `local_password_credentials` row. It stores an Argon2id PHC
hash, timestamps, and a monotonically increasing credential version. Plaintext
passwords are accepted only by the account layer and must never be persisted,
serialized, traced, or logged.

The account layer generates 32-byte opaque lifecycle secrets for delivery and stores
only their SHA-256 digest. Secrets are URL-safe base64url values and are deliberately
not `Debug` or serializable application values.

## Email actions

`user_lifecycle_action_tokens` supports these one-time purposes:

- `email_verification`
- `password_setup`
- `password_reset`

Each action captures the account security version and credential version at issuance,
expires at a fixed timestamp, and can be consumed once. Issuing a newer action for
the same user and purpose revokes the prior one. Password setup and reset require a
verified, active email; setup requires no credential and reset requires an existing
credential.

Verification, password changes, user-state changes, and security-version changes
revoke outstanding lifecycle actions. Password changes also advance the credential
version. Consumers must atomically select and mark an action consumed so concurrent
requests cannot replay a link.

## Persistence boundary

The Rust account repository owns access to global `users`, credentials, and
action-token tables. It creates accounts, looks up password credentials, issues or
revokes lifecycle actions, and consumes valid verification or password actions in
explicit transactions. Adapters pass only password hashes and token digests to that
application layer; database migrations contain no authorization or lifecycle functions.

The SMTP delivery adapter uses Mailpit for local development and E2E testing.
It builds reset links from `PASSWORD_RESET_URL` and must not record opaque
secrets in logs, telemetry, database rows, or API responses. Mailpit's web UI
is for local inspection; E2E retrieves captured messages and URLs through its
REST API. Production uses a separately operated SMTP service with TLS; see
[Rotate secrets](../apps/docs/src/content/docs/operate/deployment.md#rotate-secrets).

## Workspace sign-in routing

Each workspace has an immutable, unique `login_identifier`. It is trimmed and
lowercased at the API boundary and must be a 3–253 character domain-like name;
it is a sign-in routing key only, so Attricat performs no DNS lookup, ownership
verification, or host routing. Existing bootstrap workspaces receive
`<slug>.local` during migration.

A sign-in does not need the identifier. `POST /auth/login` takes `email` and
`password`, and optionally `login_identifier` (or `invitation_secret`) to name the
workspace. Nothing about the account is revealed before the password is proven:
an unknown email, a wrong password and an unknown identifier all get the same
`401 invalid_credentials`. After the password the server answers with a session
when nothing else is needed: the sign-in named a workspace, or the account belongs
to exactly one workspace where it may use its password. Otherwise it answers
`200` with the next step and a sign-in ticket:

- `{"sign_in_step":"two_step","ticket":…,"expires_at":…}`: send an
  authenticator or recovery code to `POST /auth/login/two-step`
  `{"ticket","code"}` (see [Two-step login](#two-step-login)).
- `{"sign_in_step":"choose_workspace","ticket":…,"workspaces":[…]}`: the
  account's active workspaces, each with `id`, `name`, `login_identifier`,
  `password_allowed` and the enabled provider's `oidc.display_name`. Send the
  choice to `POST /auth/login/workspace` `{"ticket","workspace_id"}`. A workspace
  the account does not belong to is answered like one that does not exist.
  Workspaces that [restrict passwords](#restricting-passwords) are listed so the
  client can offer their single sign-on instead.

The workspace list is shown only after the password, and the second step when
the account has one, are proven. Tickets are opaque, stored as digests in
`sign_in_tickets`, last ten minutes and are spent by the session they issue;
an expired, spent or unknown ticket gets `410 sign_in_expired`, and the sign-in
starts again from the password. An account with no active workspace gets
`403 no_active_workspace` after its password is proven.

`POST /auth/discover` still resolves an identifier for clients that start from
one: it returns the normalized identifier, `sign_in_methods`, `oidc` (the
enabled provider's `display_name`, or `null`) and `password_restricted`. Lookups
of unknown identifiers are rate-limited and get a generic not-found response. A
known identifier is never limited, because everyone in a workspace shares it.
Clients never select a workspace by anything the account has not proven access
to. The web UI signs in at `/login` with an email address, offers
`/login/workspace` to type an identifier, and keeps the workspace-specific
`/login/:identifier` page so password managers can keep separate credentials.
Single-workspace deployments (`ATTRICAT_SINGLE_WORKSPACE`) go straight to their
workspace's page, as before.

### Switching workspaces

`GET /auth/workspaces` lists the signed-in account's active workspaces with
`current` and `switchable`. `POST /auth/workspaces/switch` `{"workspace_id"}`
replaces the browser session by one in another of them without asking for the
password again: the old session is revoked, and the new one keeps the sign-in's
`auth_method`, `authenticated_at` (so the 24-hour maximum age still counts from
the original sign-in), credential versions and passed second step. It is
recorded as an `auth.sign_in` audit event in the target workspace with
`switched: true`. Only password sessions switch this way, and only into
workspaces where the account may use its password; others answer
`409 workspace_switch_requires_sign_in`, because single sign-on proves an
identity to one workspace's provider only. A workspace the account does not
belong to is answered `404`, like one that does not exist. Personal API tokens
never switch.

## Password reset

`POST /auth/password-reset` accepts an email and always returns `204 No Content`,
regardless of account eligibility, to resist account enumeration. Eligible active
users with verified email and a local credential receive a 30-minute, one-time
`password_reset` link. `POST /auth/password-reset/inspect` returns the email of
the account a usable link would change, without consuming it, so the reset form
can name the login a password manager updates; only the link's holder, who can
already reset that password, learns it. `POST /auth/password-reset/confirm` accepts its opaque
token and a new password, hashes it with Argon2id, and atomically consumes the
link. Invalid, expired, revoked, or replayed links produce the same generic
validation error. Reset never creates a browser session; users sign in normally
afterward. The credential/security version changes revoke existing sessions and
outstanding lifecycle links, and the reset also revokes the user's personal API
tokens in every workspace.

Custom domains, SAML, SCIM/JIT provisioning, passkeys, and provider-initiated
sign-in and logout are explicitly deferred.

## Two-step login

Accounts may add a second step to password sign-in: a time-based one-time
password (TOTP, RFC 6238: HMAC-SHA1, six digits, 30-second steps) from an
authenticator app, with ten single-use recovery codes. It is available only when
the deployment configures the `two_step_credential_key` secret, which seals the
TOTP secrets with AES-256-GCM like other stored credentials; without it the
routes answer `503 two_step_unavailable`. Recovery codes are stored as SHA-256
digests only and shown once.

The signed-in person manages it from a browser session with account authority
(the same rule as other [account-wide changes](#account-wide-changes); tokens
cannot):

- `GET /auth/two-step` returns `available`, `enabled`, `recovery_codes_remaining`
  and `required` (a workspace of the account requires it).
- `POST /auth/two-step/totp` returns a new `secret` (base32) and its
  `otpauth_uri`, replacing any unconfirmed one.
- `POST /auth/two-step/totp/confirm` `{"code"}` turns it on with a code from
  the app and returns the `recovery_codes`. The session that confirmed it counts
  as having passed the second step.
- `POST /auth/two-step/recovery-codes` `{"code"}` replaces the recovery codes.
- `POST /auth/two-step/disable` `{"code","password"}` turns it off. The
  password is required when the account has one; turning it off is refused with
  `409 two_step_required` while any of its workspaces requires two-step login.

A code is accepted within one step of the server's clock and never twice: the
last accepted step is stored, and a recovery code is marked used. Wrong codes
answer `422 two_step_code_invalid`. Each account has a budget of ten wrong codes
in fifteen minutes, shared by sign-in and these routes, and one sign-in ticket
ends after five wrong codes. Enabling, disabling and replacing recovery codes
are audited as `auth.two_step.enable`, `auth.two_step.disable` and
`auth.two_step.recovery_codes.regenerate`, and a sign-in that passed the second
step records `two_step_method` (`totp` or `recovery_code`).

Two-step login applies to password sign-in. Single sign-on relies on the
provider's own checks, which the workspace's administrators control.

### Requiring two-step login

Workspace owners can require it of every member who signs in with a password:
`GET`/`PUT /workspace/two-step-requirement` `{"required"}` (needs
`workspace.manage`, and the caller must be an active owner) returns `required`
and `members_without_two_step`. An owner must use two-step login before
requiring it, so they keep their own access (`409 two_step_not_enabled`). The
change is audited as `workspace.two_step_requirement.update`.

In such a workspace, a password session that has not passed the second step,
because its member has not set it up or it signed in before the requirement,
is restricted: `GET /auth/session` reports `two_step_pending: true`, and every
route except the session, preferences, sign-out, renewal, workspace switching
and the two-step routes above answers `403 two_step_enrollment_required`. The
member either sets two-step login up, or proves a code for the session with
`POST /auth/two-step/verify` `{"code"}`. Workspace owners cannot reset another
member's two-step login: it belongs to the account, which can be in other
workspaces. A member who lost both their app and their recovery codes asks
the deployment's operator, who removes it with
`DELETE /operator/workspaces/{workspace_id}/members/{user_id}/two-step` after
checking who asks (audited as `auth.two_step.reset`). A password reset leaves
two-step login on.

## Browser sessions

`POST /auth/login` verifies a local password and sets an opaque `attricat_session`
HttpOnly cookie plus a separate `attricat_csrf` synchronizer-token cookie. The API
stores SHA-256 digests only. `POST /auth/renew` atomically revokes the old identifier
and replaces both values; login issues fresh session and CSRF credentials. `POST
/auth/logout` revokes the current session and clears both cookies. Sessions expire
after eight hours and are revoked on account/password changes, membership changes,
and role-grant changes. Each session records how and when its user signed in
(`auth_method`, `authenticated_at`), and renewal keeps both. Renewal cannot extend
a session past 24 hours from that sign-in; after that the API answers
`401 unauthenticated` and the user signs in again. Only a `local_password` session
depends on a credential version. Renewal shares the workspace lock used by membership
and role revocation, so a replacement session cannot escape a concurrent
revocation or become valid again when a disabled member is reactivated.

Deactivating a member or revoking a role grant also revokes that user's pending
invitations and onboarding links in the affected workspace. Acceptance is
serialized with revocation, so an older invitation cannot restore that access.
Invitations for other workspaces are untouched. A new administrator-issued
invitation can authorize access again.

Production cookies are `Secure`, `HttpOnly` (session only), `SameSite=Lax`, and
path-scoped to `/`. `SESSION_COOKIE_SECURE=false` is exclusively for local HTTP
development and test servers. Every cookie-authenticated unsafe request must send
`X-Attricat-Csrf` equal to the current CSRF cookie. 

### Sign-in throttling

Failed passwords are counted durably in fifteen-minute windows so guessing
stops, without letting a stranger lock someone out by failing on purpose:

- A browser that has fully signed in to an account before holds the
  `attricat_device` cookie (an opaque random value, `HttpOnly`,
  `SameSite=Strict`, 180 days; only its digest is stored, per account, in
  `sign_in_devices`). Its attempts for that account spend a budget of their own,
  20 failures per device and account, so failures elsewhere never block it.
- Every other attempt spends the account's shared budget, 20 failures per
  normalized email across all workspaces, and, when `TRUSTED_CLIENT_IP_HEADER`
  names the reverse proxy's client-address header, its client address's budget
  of 100 failures across all accounts.

A correct password clears the failures of the budget it spent, and refunds one
attempt to the client address. Changing the password from a signed-in session
counts wrong current passwords against a budget of the account's own, so failed
sign-ins by others cannot block it. A password reset forgets the account's
remembered browsers.

## User preferences

`PATCH /auth/preferences` changes the authenticated user's display
preferences. A request names only the preferences it changes; a field left out
keeps its stored value and `null` clears it:

| Field | Value | When `null` |
| --- | --- | --- |
| `time_zone` | IANA zone name, such as `Europe/Warsaw` or `UTC` | Each client's own zone |
| `language` | Interface language code: `en` or `pl` | The installation default (`ATTRICAT_DEFAULT_LANGUAGE`), then the browser language |
| `color_mode` | `light` or `dark` | Each device's color mode |
| `format_locale` | BCP 47 locale whose conventions format numbers, such as `pl-PL` or `en-GB`; stored in its canonical spelling | The interface language |

Unknown values and unknown fields return `422`. The preferences are stored on
the user account, so they apply across workspaces, devices, and sessions, and
every session payload returns them under the same names. They only affect
rendering: the API stores and returns instants in UTC and plain numbers, and
exports keep both. Cookie-authenticated requests need the CSRF header like any
other unsafe request.

The web app applies the account's language and color mode when a session
loads and saves a pick made with its switchers. Each browser also remembers
the language and color mode it last showed, so the sign-in page matches
before anyone signs in; the account's stored value replaces it at sign-in.

## Display name

`PUT /auth/display-name` changes the authenticated user's display name. The
request body has one required field, `display_name`: 2 to 64 Unicode letters,
digits, and spaces, where spaces may only appear between other characters (no
leading or trailing space). The API does not trim the value; invalid names
return `422`. The name is stored on the user account, so it applies across
workspaces, and the response is the updated session payload. Cookie-authenticated
requests need the CSRF header like any other unsafe request.

`DELETE /auth/display-name` removes the name, so the user is shown by their
email again, and also returns the updated session payload.

## Avatars

Each workspace membership can have an avatar, so a member who belongs to
several workspaces sets one per workspace. `PUT /auth/avatar` accepts a
`multipart/form-data` body with exactly one `file` part: a PNG or JPEG image of
at most 10 MiB (or `FILE_UPLOAD_MAX_BYTES` when that is lower), identified by
its content signature. Other formats return `415`. The avatar is an ordinary
workspace file with `purpose = 'avatar'`: the upload is queued for the file
worker, which applies EXIF orientation, center-crops the image to a square,
flattens any transparency onto white, and stores a 256×256 `avatar` WebP
variant (smaller images are cropped but not upscaled). The response is `201` with
`{ "file_id", "status" }`. `DELETE /auth/avatar` removes the avatar and returns
`204`. A replaced or removed avatar is no longer referenced, so file
reconciliation reclaims it.

The session payload's `avatar` field is the caller's own avatar in the session
workspace, including one that is still `queued` or `processing`. Member lists,
audit events, and record change history expose `avatar_file_id`,
`actor_avatar_file_id`, or `approved_by_avatar_file_id` only once the avatar is
`ready` and the member is active. Any authenticated member of the workspace
can download a current avatar with
`GET /files/{file_id}/variants/avatar/download`. The original upload, its
metadata, and other variants are never served for avatar files, because the
original may carry EXIF data such as location. Avatar files cannot be linked to
record file attributes. Deployments can restrict avatar operations through the
`AvatarUpload` and `AvatarRead` file access policy operations.

## Personal API tokens

`POST /personal-access-tokens` issues an opaque `cat_pat_...` bearer secret for
an authenticated principal with `tokens.manage`. The secret is returned exactly
once; storage contains only its SHA-256 digest. Requests authenticate it using
`Authorization: Bearer <secret>`, and its workspace is selected by the token,
not a caller-controlled header.

Tokens have a label, non-empty explicit permission subset, optional expiry,
revocation time, and last-used time. `GET /personal-access-tokens` deliberately
returns metadata only and `DELETE /personal-access-tokens/{id}` revokes only the
caller's token. Token permissions restrict the owner’s RBAC grants rather than
replace them, so a token cannot exceed its owner’s grants or bypass scoped
roles. Role grant and revoke requests require both `members.manage` and
`roles.grant` in the token as well as the owner's live grants. When requested
with a personal token, `/auth/session` reports capabilities restricted to that
token's permissions. When a PAT issues another PAT, the requested permissions
must also be a subset of the issuing token's permissions. If the issuer expires,
the new token must have an explicit expiry no later than its issuer. A PAT records
the PAT that issued it (`issuer_token_id`), and revoking a PAT also revokes,
in the same transaction, every PAT it issued, transitively. User state is
checked during credential validation, and authenticated session/profile routes
also require an active workspace membership. `last_used_at` is updated at most
once per minute rather than on every request.

Role creation, editing, duplication, replacement, invitations, grants, and
ownership transfer cannot delegate permissions omitted from the request token.
For both browser sessions and tokens, role and membership changes serialize on
the workspace. Management authority, ownership and delegated permissions are
checked inside the mutation transaction, after lock waits, against the current
role definitions and grants.

Agent runs retain their initiating token and recheck its live permissions for
reads and approved mutations, including after a worker restart. Approving an
agent mutation also requires the approver's own permission for that operation;
`agents.run` alone is not approval authority. Queued or approval-waiting runs
created before credential binding was introduced fail closed when next executed;
resubmit those requests after upgrading. Their missing token provenance cannot
safely be treated as browser-session authority.

The CLI reads the bearer secret from `ATTRICAT_TOKEN` (or `--token`), or
uses the token `acli login` saved.

## Command-line login

`acli login` gets a personal API token approved in a signed-in browser, so
every sign-in method, single sign-on included, also signs in the CLI. It
follows the shape of OAuth's loopback and device flows without making
Attricat an OAuth server:

1. The CLI keeps a random verifier and calls the public
   `POST /auth/cli-login/requests` with its base64url SHA-256 digest, a client
   name (the host name) and, when it listens on a loopback port, that port.
   The request lives `CLI_LOGIN_REQUEST_LIFETIME_MINUTES` (10) and has an
   eight-digit Crockford base32 user code. The response's `verification_url`
   is `CLI_LOGIN_URL` with the code filled in; it defaults to `/cli-login`
   on `ATTRICAT_WEB_URL`, or beside `WORKSPACE_INVITATION_URL` without it.
2. The web page shows the client name and code. Approving and denying
   (`POST /auth/cli-login/requests/{user_code}/approve|deny`) need a browser
   session, not a token, so one credential cannot mint the next; approving
   also needs `tokens.manage`. Both are audited (`auth.cli_login.approve`,
   `auth.cli_login.deny`).
3. A listening client gets the browser back at
   `http://127.0.0.1:<port>/callback` with a single-use approval code, or with
   `error=access_denied`. Redeeming a listening request needs that code as
   well as the verifier, so approving a request someone else started and sent
   you a link to does not give them a token: the code only goes to the
   approver's own machine. A client without a listener (`acli login
   --device`) polls instead and is told `cli_login_pending` until a decision;
   its page warns the approver to check that they started it.
4. `POST /auth/cli-login/token` takes the request once and, in the same
   transaction, issues a token labelled `acli on <client name>` that expires
   after `CLI_LOGIN_TOKEN_LIFETIME_DAYS` (30). Its permission set is every
   permission the person holds in the workspace at that moment; requests still
   check live grants, so a later demotion applies at once, and a later
   promotion needs a new login. The issue is audited as `auth.cli_login.token`.

Only the verifier's and approval code's digests are stored, and requests that
expire unredeemed are purged with the other short-lived sign-in rows. Up to
10,000 requests are kept; past that the oldest are dropped, as for OIDC sign-in
requests, since no client address is available to rate-limit by. The CLI
stores the token per API URL in `$XDG_CONFIG_HOME/attricat/credentials.json`
(mode `0600`, overridable with `ATTRICAT_CREDENTIALS_FILE`) and uses it only
when no `--token`, `ATTRICAT_TOKEN` or `--session-file` is given. `acli logout`
revokes it.

## Attribute visibility

Authorization applies to whole records: a person who can read a record reads
all of its attribute values, history included. See
[Field-level read restrictions](field-level-read-restrictions.md) for the audit
of every read surface and the design for restricted attributes.
