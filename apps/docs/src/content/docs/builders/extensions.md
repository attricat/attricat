---
title: Install and manage extensions
description: Find, install, review, grant, enable, upgrade, and contain extensions in a workspace.
---

Extensions add features to Attricat without changing the core product: a CSV import and export, a formula engine, a panel that shows stock levels from another system, a custom table cell. An extension can run code on the server in a WebAssembly sandbox, add UI in sandboxed frames, react to catalog events, and call external services through a controlled network API.

An enabled extension is trusted workspace software. It acts within the permissions you grant it, so grant only what it needs.

Managing extensions needs `extensions.manage`. Browsing the registry needs `extensions.read`.

## Where extensions come from

**Manage → Extensions** has three places to get an extension:

- **Marketplace** lists extensions from trusted registries. Every workspace has the official Attricat registry. Administrators can add more GitHub registries. A registry is a GitHub repository with a `registry.json` index; Attricat only resolves repositories listed in an index it trusts, installs only the versions that index lists, and checks for a valid index when you add a registry.
- **Upload archive** installs a `.tar.zst` package from your computer, up to 32 MiB. Use it for private extensions and for testing your own.
- The **CLI**: `acli extension install`, `acli extension sideload --file extension.tar.zst`.

Uploaded archives get the same checks as registry installs: size limits, safe file paths, a strict manifest, and a compatible host API version.

## Extensions every workspace gets

CSV import and export is an extension that Attricat installs, grants and enables in every workspace. It needs no setup. You can review its permissions, disable it or remove it like any other extension; Attricat installs it once and doesn't bring it back. A self-hosted deployment can turn this off with `INSTALL_DEFAULT_EXTENSIONS` (see [Configuration](/reference/configuration/)).

## Install, review, and enable

A new installation starts **disabled**. Before enabling it:

1. **Read the requested permissions.** Each one names a capability, such as `attricat.write` (change records), `events.subscribe` (react to changes), `network.request` (call external services), or `client.record_action` (add a button to record pages). The [manifest reference](https://github.com/attricat/attricat-extension-sdk/blob/main/docs/manifest.md#capabilities) lists them all.
2. **Check network access.** `network.request` only allows calls to the URL patterns listed as host permissions. Each pattern shows its hosts, methods, size limits, and timeout, and whether it may send query strings. Some host permissions show a **Destination** instead: a service on your private network, or one whose address you set in the extension's configuration, such as a render service you run. You approve each of those for its exact host and port (see below).
3. **Configure** the extension if it has settings, on its **Configuration** tab. An extension can bring its own form for them; switch to **JSON** to see or edit the whole configuration as text. Both edit the same draft, and nothing changes until you choose **Save configuration**, which checks it against the extension's declared settings. Extensions without a form, or whose form fails to load, show only the JSON editor.
4. **Grant** the required permissions. Optional permissions can be left out; the extension must work without them.
5. **Enable** it.

Enabling fails if a required permission is not granted, the configuration is invalid, or a dependency on another extension is missing or disabled.

## Approve private and configured destinations

A host permission marked with a destination is approved, not just granted. On the **Permissions** tab, **Approve** shows the exact host and port, and whether it is on a private network; **Grant all** leaves these out so you review each one. If the extension takes the address from its configuration, set that first: the row tells you which setting is missing.

An approval covers that host and port only:

- If someone changes the address in the configuration, the permission shows **Approval needed** and requests to the new address are refused until you approve it. An enabled extension stays enabled, but can't be enabled again after you disable it until then.
- **Revoke** removes the approval. Approving and revoking are recorded in the extension's lifecycle history with the destination.
- An upgrade that changes the host permission drops the approval, like any changed rule.

Attricat still checks every request: private destinations must resolve to a private-network address (link-local and cloud metadata addresses are never allowed), the connection must use HTTPS with a valid certificate, and redirects are not followed. If the service's certificate comes from your own certificate authority, set `EXTENSION_PRIVATE_EGRESS_CA_FILE` (see [Configuration](/reference/configuration/)).

## Upgrades

An extension installed from a registry shows **Update available** when its registry lists a newer version this server can run. Start the upgrade with **Update** in the **Installed** list or on its marketplace page, or with **Upgrade to v…** on the extension's page; Attricat asks you to confirm first. An extension installed from an archive is upgraded with **Upgrade from archive** on its page.

Upgrading switches the installation to a newer release. Grants and configuration carry over when they still apply, and an enabled extension stays enabled if there is nothing new for you to review.

The extension is left disabled for review when the new release needs a permission that isn't granted, changes a host permission rule, needs configuration the current values don't satisfy, or depends on other extensions differently. A changed rule loses its grant, and configuration that no longer fits is cleared.

An upgrade cancels runs still on the old release, because they can't move to new code. Schedules move to the new release unless their operation, input or configuration no longer fits; those stay paused until you recreate them. If you depend on a change-triggered export, resync it after the upgrade so that a cancelled run's changes are pushed.

The extension's page offers newer releases from its registry. **Upgrade from archive** there, or `acli extension upgrade <id> --file`, upgrades from an uploaded archive instead, with the same effect. Either way the version must be greater than the installed one.

If an Attricat upgrade leaves an extension with a manifest this version can't read, its page says so. That extension stops running and the others are unaffected. Upgrade it to a newer release, or remove it and install it again. Its permissions have to be granted again either way, and it stays disabled until you enable it.

Running operations stay on the release they started with. They pause until that exact release is authorized again.

## Arrange extension UI

Record tabs, record actions, form assists and Explorer actions appear only on blueprints that list them, in the order they list them. See [Views and layouts](/builders/views/#extensions-on-records-and-in-the-explorer).

For the places every blueprint shares, such as navigation and panels, extensions appear in a fixed order by extension ID. **Manage → Extensions → Extension layout** lets you change that order, hide contributions, and promote extension pages into the main navigation.

## Secrets

Extensions that call external services often need an API key or a signing key. Each secret belongs to one extension: open the extension under **Manage → Extensions** and its **Secrets** tab, which appears for extensions with the `secrets.read` permission. No other extension can read a secret you set there, even under the same name.

The tab lists the secrets the extension declares, with its description of each, and marks the required ones that are not set yet; the extension's overview warns about them too. **Set value** stores one. **Add secret** stores a secret under a name the extension does not declare, such as one its documentation asks for per webhook endpoint. Names use letters, digits, dots, hyphens and underscores, up to 128 characters.

Values are write-only: nobody can read them back, and the extension receives a value only while it runs. Attricat stores them encrypted under the deployment's [`extension_credential_key`](/reference/configuration/#secrets), so secrets cannot be set without it. The list shows when each value was last set. **Replace value** rotates a secret without renaming it, and deleting one makes the extension fail wherever it needs it until you set it again. Removing the extension deletes its secrets.

Automation can do the same through the API, with a token that can manage extensions:

```http
PUT /extensions/acme.shop/secrets/destination-token
{"value": "…"}
```

`GET /extensions/acme.shop/secrets` lists the declared secrets and those set, by name only, and `DELETE` removes one.

The [CLI](/reference/cli/#extensions) has the same commands. `set` reads the value from standard input, so it stays out of your shell history:

```sh
acli extension secret list acme.shop
printf '%s' "$VALUE" | acli extension secret set acme.shop destination-token --value-stdin
acli extension secret delete acme.shop destination-token
```

## Connections

Extensions that export to marketplaces or storefronts reach the destination through **connections**: one per account, such as a Shopify shop or an Amazon seller account in one region. An extension can have several connections of each kind it declares. Manage them in the **Connections** section of the extension's page under **Manage → Extensions**.

Attricat stores client secrets and tokens encrypted, obtains and refreshes access tokens itself, and adds them only to requests to the destination's API. The extension never sees them, and nobody can read them back. The deployment needs the [`extension_credential_key`](/reference/configuration/#secrets) secret before connections can be created.

To add one, choose **Add connection** and fill in:

- **Kind**, from the kinds the extension declares;
- **Name**, a short identifier that [connector jobs](/reference/blueprint/#connector-jobs) use with `connection: …`, and a **Display name**;
- **Client ID**, and the **Client secret** if the destination requires one;
- **Authorization**, the OAuth grant the destination uses:
  - **Client credentials** needs the client secret. The connection works at once.
  - **Refresh token** needs a refresh token you obtained from the destination.
  - **Device code** needs the destination's device authorization URL. After creating the connection, choose **Authorize**, enter the code shown at the destination's page and approve, then choose **Check authorization**.
  - **Authorization code**: enter the destination's **Authorization URL**, and register the redirect URI the connection shows with your app at the destination. Then choose **Authorize in browser**, approve the app at the destination, and you are sent back to the extension's page with the connection active. Complete it within ten minutes, in the same browser where you are signed in to Attricat: the authorization only finishes for the session that started it. If the deployment has no [`EXTENSION_OAUTH_CALLBACK_URL`](/reference/configuration/#extensions), copy the code from the destination's redirect instead, enter it with the redirect URI, and choose **Connect**.
- **Token URL** and any **Scope** the destination requires. The token and device authorization URLs must match a host permission the extension declares for this kind.
- **Parameters**: a JSON object of non-secret settings the extension reads, such as a shop domain or marketplace ID.

**Test** gets an access token to check the connection. To rotate a credential, enter a **New client secret** or **New refresh token** and choose **Replace**. A connection whose grant the destination rejects is marked **Failed** until you fix it; temporary failures do not change its status. **Delete** removes the connection with its stored credentials and its export status.

## Request budgets

A host permission can declare how many requests the extension may send, such as five per second. The **Request budgets** section lists each host permission's declared budget. **Lower** sets a smaller one, for example to leave room for other systems that use the same account. You cannot raise a budget above what the extension declares. **Reset** returns to the declared budget. Host permissions without a declared budget share 60 requests per minute.

## Export status

For an extension that declares export destinations, the **Export status** section counts records per connection and status. Select a status to list its records with the destination's error, select records, and **Retry** them, or retry all records in that status. A retry marks the records as pending and asks the extension to export them again. The section also shows any mapping editor the extension provides for each destination. Event deliveries the extension rejected or gave up on are on its **Failures** tab.

Each record's status is also on its [Exports tab](/guides/records/#exports), and the Data health page counts problems across extensions.

## Webhooks

Some extensions receive webhooks: requests that an external system, such as a marketplace, sends when something happens there. For an extension that declares webhooks, the **Webhooks** section of its page lists its endpoints with their last request and reply.

Choose **Add endpoint**, pick the webhook and enter a name, such as the sending account (letters, digits, `.`, `_` or `-`). Attricat shows the endpoint's URL once: copy it into the sending system's webhook settings before you close the dialog, since only a hash of it is stored. If the deployment has no [`EXTENSION_WEBHOOK_BASE_URL`](/reference/configuration/#extensions), you get a path instead; put the public address of your Attricat deployment in front of it. Give each sending system its own endpoint, so you can replace or remove its URL without affecting the others. An extension can have up to 64 endpoints.

Attricat doesn't check who sends a request: the extension does, usually by verifying a signature with a secret. Its documentation says which [secret](#secrets) to store and what to set up at the sender.

- **Rotate URL** issues a new URL. The old one stops working at once, so update the sender.
- **Delete** removes the endpoint and its URL. Requests it already received are still processed.

The extension must be enabled with `webhooks.receive` granted; otherwise senders get `503` and retry later, if they retry at all. The extension processes what it receives later, as events: a request it couldn't process shows up among its failed event deliveries. Payloads are kept for 7 days.

## When something goes wrong

For an extension with background work, the **Failures** tab lists, newest first:

- operation runs that failed or wait to retry, including scheduled ones, such as a nightly sync;
- event deliveries the extension rejected or gave up on in the last 30 days.

Each shows the extension's own error code and message, such as the reason an external service refused a request, so you can fix the data or the extension's settings. A run you started yourself also shows the extension's explanation on its page under **Profile → Extension runs** and in the notice when it fails, and an action whose command the extension refuses shows the reason in its error notice. The **Lifecycle** tab lists installs, upgrades and state changes, newest first; both tabs load more entries as you ask for them.

- **Disable** an extension to stop it without losing its configuration and grants.
- **Quarantine** marks an installation as unsafe. Attricat quarantines an extension automatically when its server code crashes or runs out of memory or time. Older extensions are also quarantined when they return an error while handling an event; extensions built for host API 1.1 report a rejected record or a temporary failure instead, which is retried or shown on the **Failures** tab. Re-enabling it checks the release and configuration again.
- **Remove** uninstalls it. Its history stays in the audit log.
- The workspace **extensions mode** switch turns off every extension in the workspace at once, without changing any installation. Turn it back on to restore the ones that were enabled.

Deployment operators have more controls: `EXTENSIONS_MODE=disabled` stops extensions across the whole deployment, and `EXTENSION_DENYLIST` blocks specific extensions or releases (see the [configuration reference](/reference/configuration/#extensions)). An operator can also give a workspace an extension allowlist through the [operator API](/reference/api-operations/operations/put_operator_workspaces_workspace_id_controls/). The extension pages then show which extensions are allowed. Others can't be installed or enabled, and an installed one that isn't on the list is marked **Not allowed** and doesn't run, but keeps its settings and data.

Open UI frames notice these changes within 15 seconds and close.

## CLI

```sh
acli extension registry list
acli extension registry add --source acme/attricat-extensions
acli extension list
acli extension install --owner acme --repository attricat-inventory --release-id <github-release-id>
acli extension sideload --file inventory-1.2.0.tar.zst
acli extension upgrade acme.inventory --file inventory-1.3.0.tar.zst
acli extension configure acme.inventory --configuration config.json
acli extension grant acme.inventory --grant-kind capability --grant-id attricat.read
acli extension grant acme.inventory --grant-kind host_permission --grant-id inventory-api
acli extension grant acme.render --grant-kind host_permission --grant-id render-service --destination render.internal:8443
acli extension enable acme.inventory
acli extension disable acme.inventory
acli extension webhook create acme.orders --webhook orders --endpoint shop-eu
acli extension workspace-mode --enabled false
```

## Build your own

See [Build an extension](/extensions/build/).
