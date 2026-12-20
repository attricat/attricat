# Demo workspaces

A public demo can run as one workspace of a shared installation, next to
workspaces that hold real data. Visitors sign in with sample accounts whose
password the demo's sign-in page publishes, so anyone can be any of those
accounts. The demo rules keep a visitor from locking the other visitors out,
sending mail, running code on the host, or reaching anything outside the demo.

There are two ways to run a demo:

- **A demo workspace.** The operator turns `demo` on in a workspace's
  [controls](api.md#workspace-controls), gives it
  [sample accounts](#sample-accounts) and [resets](#resetting-a-demo) it on a
  timer. Every other workspace on the installation is unaffected.
- **A demo deployment.** `ATTRICAT_DEMO_MODE=true` makes the whole deployment
  a demo of its bootstrap workspace, as described in
  [configuration](configuration.md). Every rule below then applies to every
  request and every account, and the operator API is off.

## What a demo workspace refuses

Requests in a demo workspace (the session's or token's active workspace)
return `403 disabled_in_demo` for:

- installing, side-loading or upgrading extensions, and adding extension
  registries;
- installing, starting, applying or undoing solution packs (session payloads
  report `capabilities.solution_packs_manage: false`, so the web app hides
  Solutions);
- changing a member's state, granting or revoking roles, transferring
  ownership, inviting people and creating users;
- configuring single sign-on (`/workspace/identity-provider` changes), linking
  an account to a provider, and changing the two-step login requirement;
- changing the account's password and setting up, regenerating or turning off
  two-step login.

A demo workspace's sign-in offers no single sign-on: discovery, the account's
workspace list and invitation options leave its provider out, and
`POST /auth/oidc/start` for it returns `403 disabled_in_demo`. Session
payloads report `password_change_available: false`, and `GET /auth/two-step`
reports `available: false`.

The agent may only read there. Runs are offered no tools that change data, a
change approved before the workspace became a demo is answered with
`disabled_in_demo` instead of running, and `GET /agent/conversations/{id}`
reports `read_only: true` so the web app says so.

The operator API is not restricted: the operator can still configure a demo
workspace, including its identity provider and solution packs.

## Account-wide changes

Passwords and two-step login belong to the account, not to a workspace, and
some of these requests come with no workspace at all. They follow the account:

- A **demo account** is a sample account of any workspace, or an account whose
  only active memberships are in demo workspaces. Its password may be public,
  so account-wide changes are refused for it everywhere.
- From a demo workspace's session, account-wide changes are refused for every
  account, so a visitor in the demo cannot change a shared account's password
  or two-step login.
- Anyone else keeps them. An account that belongs to a demo workspace and to a
  normal one changes its password or two-step login from a session in the
  normal workspace.

Password reset follows the same rule without revealing it:
`POST /auth/password-reset` for a demo account answers `204` like every other
address but sends no email, and `POST /auth/password-reset/inspect` and
`/confirm` return `403 disabled_in_demo` for a link that belongs to a demo
account, also one issued before the account became one.

## Sample accounts

`PUT /operator/workspaces/{id}/sample-accounts` gives a demo workspace one
account per built-in role below the owner: `viewer@<identifier>`,
`editor@<identifier>` and `admin@<identifier>`, where `<identifier>` is the
workspace's login identifier, which no other workspace has. The body is
`{ "password": "..." }`, or `{}` for a generated one; the response is
`{ "login_identifier", "password", "accounts": [{ "role", "email" }] }`, least
privileged first, and `GET` reads it back. The password must meet the password
policy. It is stored as given, because the sign-in page publishes it, and the
accounts' credentials keep only its hash. Repeating the request with the same
password changes nothing; a new password ends the accounts' sessions.

A sample account must not be a member of any other workspace:

- The request returns `409 sample_account_taken`, with the `email`, when one of
  the addresses already belongs to a member of another workspace or is invited
  to one.
- An invitation from another workspace cannot be accepted by a sample account,
  by signing in or by onboarding (`invitation_invalid`).
- Signing in to another workspace's identifier with the sample password fails
  like any wrong credential, and switching workspaces finds nothing to switch
  to.

`DELETE /operator/workspaces/{id}/sample-accounts` stops publishing them and
removes the accounts' password, sessions, tokens and membership. They stay
sample accounts, so they stay restricted and cannot join another workspace.
Demo cannot be turned off while a workspace publishes sample accounts
(`409 demo_sample_accounts_exist`), and sample accounts can be given only to a
demo workspace (`409 workspace_not_demo`).

The sign-in page asks `GET /auth/sample-logins?login_identifier=<identifier>`.
For a demo workspace with sample accounts it answers them with `demo: true`,
and `/login/<identifier>` pre-selects the editor, hides **Change workspace** and
**Forgot password?**, and shows the demo notice. Every other identifier, known
or not, gets `null`, so the answer does not tell which workspaces exist.
Without the parameter the route answers the deployment's own sample accounts
(`ATTRICAT_SAMPLE_ACCOUNTS` or `ATTRICAT_DEMO_MODE`), as before.

## Resetting a demo

`POST /operator/workspaces/{id}/demo-reset` returns a demo workspace to its
starting state. The body names the starting state's solution pack from the
[operator catalog](api.md#solution-pack-installs):
`{ "solution_pack": { "pack_id", "include_sample_data" } }`, or
`{ "solution_pack": null }` for an empty catalog. The field is required.

The reset, in one transaction:

1. deletes everything a [catalog reset](solution-packs.md#start-over) deletes:
   blueprints, records and their history, file references, comments,
   rules, workflows, saved searches, contexts, solution-pack plans and
   applications, the audit log and notifications;
2. deletes every agent conversation, with its runs and messages;
3. revokes the sample accounts' personal API tokens, and clears their display
   names, preferences and avatars.

It then installs the pack again like
`POST .../solution-pack-installs`, and returns
`{ "reset": { "deleted", "updated" }, "solution_pack_install" }` with `200`;
poll the install until it is no longer `running`. Files no longer referenced
are removed later by file reconciliation. The reset is audited as
`workspace.demo_reset`, with the counts under `metadata.catalog_reset`.

A timer, for example a systemd timer or a control-plane job, calls it with the
same body each time. A reset while the previous install still runs returns
`409 solution_pack_install_running` with its `install_id`, so resets never
overlap; abandon an install that cannot finish. A normal workspace returns
`409 workspace_not_demo`, an unknown pack `422 solution_pack_not_in_catalog`
before anything is deleted.

The reset keeps the workspace itself, its members and sample accounts, roles,
teams, installed extensions with their settings, presentation assets, tag
colors, agent settings, usage limits and workspace settings outside the
catalog. Visitors cannot change most of these (extensions and membership are
refused), but a sample administrator can still edit roles, teams, tag colors,
workspace lexicon entries and agent settings, and those changes survive a
reset. A demo that must undo them too can be deleted and created again through
the operator API, which removes everything.
