---
title: Workspace administration
description: Manage members, teams, roles, invitations, sidebar navigation, API tokens, and the audit log.
---

A workspace is one catalog with its own members, blueprints, records, contexts, and extensions. Workspaces are fully separated: nothing is shared between them.

Most administration happens under **Manage → Workspace management**, which has up to ten tabs, depending on your permissions: **Members**, **Teams**, **Roles**, **Invitations**, **Navigation**, **Tag colors**, **Agent**, **Sign-in**, **Usage**, and **Export**.

## Signing in

People sign in with their email and password. If their account belongs to several workspaces, they choose one after signing in, and can move between them later with **Switch workspace** in the account menu, without signing in again. Every workspace also has a **sign-in identifier** that looks like a domain name, such as `acme.example` or `default.local`. **Sign in to a specific workspace** on the sign-in page takes it, and that workspace's page then names the workspace. The workspace's name is also shown over the Attricat logo and as the heading of the Explorer panel. Anyone who knows the identifier can see the name on the sign-in page. The identifier only routes sign-in; Attricat does not look it up in DNS. A deployment that serves one organization can skip this step, so people go straight to the email and password; see [One organization per deployment](/operate/deployment/#one-organization-per-deployment).

Sessions last eight hours, and renewing one through the API or `acli auth renew` cannot keep it alive more than 24 hours after signing in. Twenty failed sign-ins for the same email within fifteen minutes block further attempts from other browsers for a while, in every workspace. A browser that has signed in to the account before keeps a limit of its own, so someone guessing a password cannot lock its owner out. **Forgot password** sends a reset link that works once, for 30 minutes. For security, the reset form never says whether an address has an account.

Sign-in is a password, with an optional [two-step login](#two-step-login), or [single sign-on](#single-sign-on). Passkeys are not available yet. Your identity provider can require its own multi-factor authentication for single sign-on.

## Two-step login

Anyone who signs in with a password can add a second step under **Profile → Two-step login**: a code from an authenticator app, such as one on their phone. Setting it up shows a key to add to the app and then asks for a code from it. It also shows ten **recovery codes**, each of which signs in once if the app is lost; save them, as they are not shown again. **New recovery codes** replaces them, and **Turn off** needs the password and a code.

Owners can require two-step login of every member who signs in with a password, under **Manage → Workspace management → Sign-in**. They must use it themselves first. Members who have not set it up are asked to when they next open the workspace, and can do nothing else until they have. Single sign-on is not affected.

Two-step login is available when the deployment sets the `two_step_credential_key` secret; see the [configuration reference](/reference/configuration/). Someone who loses both their app and their recovery codes asks the deployment's operator to remove two-step login from their account.

## Single sign-on

A workspace can let people sign in through one OpenID Connect identity provider, such as Microsoft Entra ID, Okta, Google Workspace, or Keycloak. Your deployment needs `ATTRICAT_WEB_URL` (or `OIDC_CALLBACK_URL`) and the `identity_provider_credential_key` secret; see the [configuration reference](/reference/configuration/). Set it up under **Manage → Workspace management → Sign-in**, which requires `workspace.manage`:

1. Register an application with your provider, used only by this workspace. Make sure the provider shares the `email` claim.
2. Enter the issuer URL, client ID, client secret, and the name for the sign-in button, and save. **Sign-in** then shows the workspace's redirect URI.
3. Add exactly that redirect URI to the application, with no wildcards. This matters for security: a shared application or a wildcard could let another workspace on the same deployment obtain your members' sign-ins.
4. Select **Run test sign-in**. This proves the settings work and connects your account.
5. Turn on **Offer this provider on the sign-in page**.
6. Optionally, let only owners use a password, so they have a way back in if the provider fails.

Changing the issuer or client ID turns the provider off again and restores password sign-in for everyone until a new test sign-in succeeds. A link to a provider holds only in the workspace that made it, so someone who uses the same provider in two workspaces connects in each, and a provider set up for one workspace gives no access to another.

If the provider fails and no owner has a password, the operator can restore access. Disable the provider with `PATCH /operator/workspaces/{id}/identity-provider`, then request a new link with `POST /operator/workspaces/{id}/owner-invitation`. While an owner has a password or a provider is on, that request returns `409 workspace_owner_exists`.

### Who can sign in

Single sign-on does not create accounts on its own. Someone gets access by accepting an [invitation](#invitations) through the provider, which requires the provider's address to match the invitation, or by connecting their account under **Profile** while signed in. An email address alone never links an account.

### Removing access

Attricat is not told when your provider disables someone. They cannot start a new sign-in, but a session they already have lasts up to eight hours, or 24 hours if renewed, and their personal API tokens keep working.

To end access at once, set the member **inactive**. That signs them out and revokes their API tokens in this workspace, and reactivating them does not restore those tokens. To disconnect someone from the provider without deactivating them, use **Disconnect single sign-on** under **Members**.

## Members

**Members** lists everyone in the workspace with their role grants. From here you can:

- grant or revoke roles;
- set a member **inactive**, which signs them out and blocks access without deleting their history;
- transfer ownership to another active member (owners only). This removes your own owner role, so Attricat asks you to confirm.

A workspace always has at least one active owner. Revoking the last owner's role or setting them inactive fails with `409 last_workspace_owner`. Membership and role changes sign the affected person out of existing sessions.

## Teams

**Teams** groups members under a name, such as *Quality* or *Field service*, so a [user or team attribute](/builders/modeling/#assign-responsibility) can assign work to a whole team. Anyone with `members.manage` can create a team, rename it, change its members, or delete it. A team's code cannot change after it is created.

Records store the team itself, so changing its members never changes records. **Assigned to me** filters in the Explorer include records assigned to your teams. Deleting a team keeps it on records that already use it, shown as deleted, but it can no longer be assigned. Teams do not grant permissions.

## Roles

A role is a named set of permissions. Four built-in roles cannot be changed:

| Role | Can |
| --- | --- |
| `owner` | Everything, including transferring ownership. |
| `admin` | Everything except workspace ownership and lifecycle. |
| `editor` | Read and write blueprints, records, and contexts; delete records; read data health. Cannot publish blueprints or records, or administer the workspace. |
| `viewer` | Read blueprints, records, contexts, and data health. |

Create **custom roles** under **Roles** to give a narrower or different set. You can only put permissions into a role that you have yourself. Duplicate a built-in role to start from its permissions. You can change a custom role's permissions later. A role needs at least one permission; saving one without any fails with `422 role_permissions_required`. Retiring a custom role can move its grants to a replacement role.

The full permission list is in the [permissions reference](/reference/permissions/).

### Scoped grants

A role grant applies at one scope:

| Scope | Applies to |
| --- | --- |
| **Entire workspace** | Everything. |
| **Blueprint family** | One blueprint and its records, across all revisions, with the records that are part of them. |
| **Record** | One record, with the records that are [part of it](/reference/blueprint/#owned-records). |
| **Context subtree** | The context settings of one context and the contexts below it, but not its parent or siblings. It does not cover records or their values. |

A blueprint family or record grant also covers reading, changing and deleting the records that are part of those records, such as an order's lines, and theirs in turn. Creating records, lines included, needs a workspace grant.

Grants add up. A person with `viewer` on the workspace and `editor` on the `PL` context subtree can read everything, and can edit or delete the `PL` context and its children and make them publication channels. Creating contexts needs a workspace grant. A context subtree grant does not let anyone read or edit record values in those contexts: access to records comes from workspace, blueprint family, and record grants.

The owner role can only be granted on the whole workspace.

## Invitations

Under **Invitations**, invite someone by email with a role, a scope, and an expiry date, which defaults to one week. They receive a one-time link. Someone who already has an account accepts and joins, by signing in with their password on the invitation page if the workspace allows passwords, or through its identity provider; someone new sets their password first.

You can also create a user directly and send them an onboarding link. Inviting someone again before they set their password revokes their earlier pending invitation. Revoke a pending invitation at any time.

Invitation and onboarding emails need [SMTP configured](/reference/configuration/#email).

## Navigation

**Navigation** controls the blueprint shortcuts in the Explorer sidebar and on the [dashboard](/guides/explore/#dashboard). Pin published record blueprints and, optionally, limit each shortcut to certain roles so people see the parts of the catalog they work on.

To group shortcuts, choose **Add section**, name it, and drag shortcuts into it by their handles. Drag shortcuts or whole sections to reorder them, or use their up and down arrows; at a section's edge, a shortcut's arrows move it into the neighbouring section. **Add shortcut** asks which blueprint the shortcut opens. Shortcuts outside any section are listed after the sections, under **Shortcuts**, both here and in the sidebar. **Remove section** keeps its shortcuts and moves them back there. An empty section is saved and keeps its place, but the sidebar shows it only once it has a shortcut you can see.

Sections start collapsed in the sidebar, and only one is open at a time: selecting a section's name opens it and closes the one that was open. The browser remembers the last opened section for each workspace, and a renamed section starts collapsed again.

Changing navigation needs `workspace_navigation.manage`.

## Tag colors

**Tag colors** gives record system tags a color, so tags such as *needs attention* or *reviewed* stand out in the Explorer and on the record page. Pick each color from a preset list; every color has a light and a dark mode variant, so tags stay readable in both.

Attricat's own tags start with a default color: *needs attention* is yellow. You can choose another color for them and **Reset to default** later. Other tags have no color until you add one: type the tag as records store it, for example `reviewed` or `my-extension:synced`, and choose a color. A workspace can color up to 200 tags besides the defaults.

Everyone who can read records sees the colors. Changing them needs `tag_colors.manage`, or use `acli workspace tag-color set <tag> <color>`.

## Usage

**Usage** shows how many records the workspace has and how much file storage it uses, against any limits the deployment's operator has set. It needs `usage.read`, which owners and admins have. A workspace without limits only shows the amounts; self-hosted deployments have none unless their operator sets them through the [operator API](/reference/api/#operator-api).

Records count while they exist and are catalog records of their own. These do not count:

- records that are part of another record, such as an order's lines;
- stock movement lines, such as goods receipt lines (the stock items they create do count);
- [sample data](/builders/solution-packs/#optional-sample-data) installed by a solution pack, until you remove its sample marker to keep it;
- deleted records, and history.

File storage counts each stored file with its previews and extracted text. A deleted file stops counting once its stored copies are removed, a while after it was deleted. A file the malware scan finds infected stops counting as soon as its copies are removed.

Owners and admins get an inbox notification when the workspace reaches 80% of a limit and again at 100%, and see a notice at the top of the app while it stays there.

When usage first goes over a limit, the workspace may use up to 10% more for 30 days. After that, or once that extra is used up, nobody can create new records (or upload files, for the storage limit) until usage is back under the limit or the operator raises it. Editing, exporting, and deleting always work, so deleting records you no longer need makes room again.


**Profile → Account** shows how other people see you in the workspace.

- **Change display name** sets the name shown on member lists, the audit log, and record history. It must be 2–64 characters of letters, digits, and spaces, and cannot start or end with a space. Your display name is shared across all your workspaces.
- **Upload photo** sets your avatar from a PNG or JPEG image of up to 10 MB. The image is cropped to a centered square, resized, and placed on a white background, so it takes a moment to appear. **Change photo** replaces it and **Remove photo** goes back to your initials.

Your photo belongs to the current workspace: set one in each workspace you use. Every member of the workspace can see it, but only the resized version is shared. The original file you uploaded is never shown to anyone.

### Changing your password

**Profile → Password → Change password** asks for your current password and a new one that follows the same rules as a reset. Every other browser signed in to your account is signed out, while this one stays signed in. Your personal API tokens keep working; revoke any you no longer trust under **Profile → Personal API tokens**. Attricat emails you that the password changed, so you notice a change you did not make.

Wrong current passwords count toward the same limit as failed sign-ins. The section is not shown if you sign in only through [single sign-on](#single-sign-on), or if the workspace lets only owners use a password and you are not one.

### Deleting your account

**Profile → Delete account** deletes your account in every workspace you belong to. It asks for your password, or, if you sign in only through [single sign-on](#single-sign-on), for your email address. It cannot be undone.

- You are signed out everywhere. Your password, two-step login, single sign-on links, and personal API tokens stop working.
- Your name, email address, avatar, preferences, notifications, and private saved searches are removed. Pending invitations to your address are withdrawn.
- Records, comments, and other work you did stay in their workspaces, shown as done by **Deleted user**. So do the audit log's entries about what you did, and anything other people wrote that mentions you.

You cannot delete your account while you are the only owner of a workspace. Transfer ownership to another member first, or ask whoever runs your Attricat to delete the workspace. If your account belongs to several workspaces and you signed in through single sign-on, sign in with your password to delete it.

Where your Attricat bills workspaces, the account menu has **Billing**, and billing is kept apart from your account. You cannot delete your account while you are the billing contact of a workspace, because its subscription would go on charging you. Under **Billing**, either hand billing over to someone else or close the billing account, which deletes the workspace. If you are also the workspace's only owner and want it to carry on, hand over both the ownership and the billing before you delete your account.

Your email address is free again afterwards. Someone invited with it later gets a new account that has nothing to do with the old one.

If you can no longer sign in, ask whoever runs your Attricat. They can delete an account with `acli operator account erase <email>` or the [operator API](/reference/api/#operator-api). That works for a billing contact too, and tells them which workspaces' billing is left to settle. Workspace administrators cannot delete an account, because it may belong to other workspaces; they deactivate the member under **Members** instead.

## Personal API tokens

Scripts, the CLI, and integrations authenticate with personal API tokens. Create one under **Profile → Personal API tokens**, or with `acli token create`.

- A token has a label, an optional expiry, and an explicit list of permissions. It can never do more than its owner: if the owner loses a permission, the token loses it too.
- The token secret starts with `cat_pat_` and is shown once. Store it in a secret manager.
- Send it as `Authorization: Bearer cat_pat_…`. The token decides the workspace; no header or parameter selects one.
- A token can create another token only with a subset of its own permissions. If the creating token expires, the new one must expire no later.
- Revoke tokens you no longer need. Revoking a token also revokes every token it created, and the tokens those created. The token list shows when each was last used, to within a minute.
- The **Support access** preset, for handing a token to someone diagnosing a problem, selects every permission you can grant except managing tokens, members, roles, sign-in, extensions and solution packs, so its holder cannot keep access after you revoke it. It fills in an expiry a week ahead, which you can change.

Creating tokens needs `tokens.manage`.

## Retention holds

A retention hold keeps a file's exact bytes in storage until a date. While any hold on a file is active, Attricat never reclaims it, even when no record references it any more.

Holds come from two places:

- **Record statuses.** A blueprint status with `retention_days` places a hold on the files of a record when it enters that status, for example when a document is released. See [Retain released files](/builders/validation/#retain-released-files). These holds cannot be released early.
- **Explicit holds**, such as a legal hold. People with the `files.hold` permission (owners and admins by default) can place one on a file for a number of days with a reason, and release it early.

The record page lists the holds on its files and when they expire. Placing and releasing holds is recorded in the audit log.

```sh
curl -X POST "$ATTRICAT_API_URL/files/<file-id>/retention-holds" \
  -H "Authorization: Bearer $ATTRICAT_TOKEN" -H 'Content-Type: application/json' \
  -d '{"days": 365, "reason": "Litigation hold 2026-14"}'
```

## Export the workspace

Workspace owners can download everything the workspace stores in one ZIP archive from **Workspace management → Export**: every blueprint and its revisions, every record with all its values in every context, relationships, comments, value history, status changes, saved views, contexts, publication state, members and roles, and the original of every stored file. Records are also written as CSV files in the format the [CSV import](/guides/csv-import-export/) reads, so they can be imported into another workspace; files, comments and history are in the archive for reference but are not imported. The archive's `README.md` describes its layout.

The export runs in the background and people can keep working meanwhile; the page shows its progress. Only one export runs at a time. A finished archive can be downloaded for 7 days by default (the deployment's `WORKSPACE_EXPORT_RETENTION_DAYS`), and is then deleted. Starting and downloading an export are recorded in the audit log.

Whoever runs the deployment can also export any workspace through the [operator API](/reference/api/#operator-api), including a suspended one: that is how a workspace's data is handed over after it is closed.

## Suspend and delete a workspace

On a deployment with several workspaces, whoever runs it can suspend, resume, and delete a workspace through the [operator API](/reference/api/#operator-api). Nobody can do this from inside the workspace.

**Suspending** keeps everything but stops everyone from using it. Members who open Attricat see that the workspace is suspended, and can only sign out. Sign-in, personal API tokens, `acli` logins, extension webhooks, and extension links are refused with `403 workspace_suspended`. Rules, workflows, agent runs, extension operations and schedules, connector jobs, event deliveries, and file processing pause; work already running finishes first. Housekeeping that only removes expired data keeps running, and so do exports, which only the operator can start and download while the workspace is suspended. **Resuming** makes everything work again, and paused work continues where it stopped.

**Deleting** takes two steps: suspend the workspace first, then delete it. The workspace the deployment started with cannot be deleted. Attricat then removes, in the background, every record, blueprint, file, extension, setting, and log entry of the workspace, and the stored files and artifacts they name. The deletion survives restarts and waits out object storage outages, and the operator API shows its progress. Only a record that the workspace existed, when it was deleted, and that the operator deleted it is kept, and its ID cannot be used again.

Accounts are shared between workspaces. Someone's account is deleted with the workspace only when they belong to no other workspace and have no pending invitation to one. Everyone else keeps their account and loses only their membership in the deleted workspace. A person can also [delete their own account](#deleting-your-account).

## Audit log

**Manage → Activity / Audit log** lists every successful change in the workspace: who did it (person, token, or agent), what changed, when, and the request ID. Filter by time, actor, action category, target type, or whether a person or an agent made the change.

Audit records never contain passwords, tokens, or secrets. Changes made by an agent show the agent run, the tool, and who approved it. Failed or denied requests are not recorded, because they changed nothing.

Reading the audit log needs `audit.read`.

```sh
acli audit list --executor-type agent --occurred-after 2026-03-01T00:00:00Z
```
