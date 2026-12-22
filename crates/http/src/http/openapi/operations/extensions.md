# Extensions

Registries, installing and upgrading extensions, their grants, configuration, secrets and webhooks, and what the web app loads from them.

Where the workspace's [extension allowlist](/reference/api-operations/operations/put_operator_workspaces_workspace_id_controls/) leaves an extension out, installing, uploading, upgrading or enabling it returns `403 extension_not_allowed`.

## GET /extension-registries

List extension registries

The built-in official registry and the workspace's own.

## POST /extension-registries

Add an extension registry

## DELETE /extension-registries/{registry_id}

Remove an extension registry

## GET /extension-registries/discover

List the extensions registries offer

## GET /extension-registries/updates

List available extension updates

Installed extensions that have a newer version in a registry: `extension_id`, `installed_version`, `latest_version`, `repository`, and `registry_source`.

## GET /extension-registries/extensions/{owner}/{repository}

Read a registry extension

One repository a registry lists, with its README and the versions the registry offers.

## GET /extension-registries/extensions/{owner}/{repository}/icon

Read a registry extension's icon

`404` when the registry names none.

## GET /extensions

List installed extensions

## POST /extensions

Install an extension

Installs a release a registry lists.

## POST /extensions/sideload

Install an uploaded extension

Installs an uploaded `application/zstd` archive.

## GET /extensions/{extension_id}

Read an installed extension

The installation and its grants.

## DELETE /extensions/{extension_id}

Remove an extension

## GET /extensions/{extension_id}/lifecycle

List an extension's lifecycle records

Newest first, 50 a page.

## POST /extensions/{extension_id}/upgrade

Upgrade an extension

## POST /extensions/{extension_id}/upgrade-archive

Upgrade an extension from an upload

Upgrades from an uploaded `application/zstd` archive of a newer version.

## POST /extensions/{extension_id}/enable

Enable an extension

## POST /extensions/{extension_id}/disable

Disable an extension

## POST /extensions/{extension_id}/quarantine

Quarantine an extension

## PUT /extensions/{extension_id}/configuration

Configure an extension

## POST /extensions/{extension_id}/grants

Grant an extension a permission

The body is `{grant_kind, grant_id, destination?}`. A host permission that targets a private network or takes its host from configuration needs `destination`, exactly the `host:port` it reaches now; otherwise the request returns `422 extension_destination_mismatch`.

## DELETE /extensions/{extension_id}/grants/{grant_kind}/{grant_id}

Revoke an extension's permission

## GET /extensions/{extension_id}/secrets

List an extension's secrets

Declared and set secrets by name; values are write-only. Needs `extensions.manage`, also to read.

## PUT /extensions/{extension_id}/secrets/{name}

Set an extension secret

Needs `extensions.manage`.

## DELETE /extensions/{extension_id}/secrets/{name}

Delete an extension secret

Needs `extensions.manage`.

## GET /extensions/{extension_id}/host-permission-budgets

List an extension's request budgets

Each host permission's declared and lowered request budget.

## PUT /extensions/{extension_id}/host-permission-budgets/{host_permission_id}

Lower a request budget

Lowers a declared budget with `{"requests", "per_seconds"}`, never above the declared rate.

## DELETE /extensions/{extension_id}/host-permission-budgets/{host_permission_id}

Reset a request budget

## PUT /workspace/extensions-mode

Turn extensions on or off

`{"enabled": false}` turns off all extensions in the workspace.

## GET /workspace/extension-allowlist

Read the extension allowlist

The extension allowlist the deployment operator set, `{"extension_ids": [...]}`, or `{"extension_ids": null}` without one. Read-only.

## GET /workspace/extension-layout

Read the contribution layout

## PUT /workspace/extension-layout

Replace the contribution layout

## POST /extensions/{extension_id}/{contribution_id}/command

Run an extension command

Runs a command of an installed extension: `{"release_id", "command_id", "payload"}`. Needs `records.write`.

## POST /extensions/{extension_id}/{contribution_id}/input-uploads

Upload an action's input file

Uploads the multipart `file` an action asks for; returns `{"file"}`. Needs `records.write`. Pass its ID as `input_file_id` when starting the operation.

## GET /extensions/{extension_id}/annotation-namespace

Read an extension's annotation namespace

The extension's [annotation namespace](/reference/api/#system-tags): whether it is claimed and how many records carry its tags or metadata.

## POST /extensions/{extension_id}/annotation-namespace

Adopt an annotation namespace

Adopts tags and metadata already stored under the extension's name; nothing is renamed or deleted.

## POST /extensions/{extension_id}/annotation-namespace/records/{record_id}

Repair a record's extension annotations

Repairs or cleans up the namespace on one record: `{"add_tags", "remove_tags", "set_metadata", "remove_metadata", "expected_revision"?}`, with local names. Needs `records.write` on the record too.

## GET /extensions/{extension_id}/webhook-endpoints

List an extension's webhook endpoints

The extension's [webhook endpoints](/builders/extensions/#webhooks) with `last_request_at` and `last_reply_status`, never their URLs.

## POST /extensions/{extension_id}/webhook-endpoints

Create a webhook endpoint

`{"webhook", "endpoint"}` for a webhook the installed release declares. Returns the endpoint, its `path`, and its `url` when `EXTENSION_WEBHOOK_BASE_URL` is set; neither is shown again. A name in use is `409 code_taken` with `details.resource` `webhook_endpoint`. Up to 64 endpoints per extension.

## POST /extensions/{extension_id}/webhook-endpoints/{endpoint}/rotate

Issue a webhook endpoint a new URL

The new URL is returned once, like on creation. The previous URL stops working at once.

## DELETE /extensions/{extension_id}/webhook-endpoints/{endpoint}

Delete a webhook endpoint

Payloads it already kept are still processed.

## GET /public/extension-webhooks/{token}

Deliver a webhook with GET

The same as `POST /public/extension-webhooks/{token}`, for senders that verify an endpoint with a `GET`.

## POST /public/extension-webhooks/{token}

Deliver a webhook

Where a sender delivers a webhook. No credentials: the token in the URL is the credential, and the extension's component checks the request and chooses the response, which is returned as it is, with `Cache-Control: no-store`.

Attricat answers `404 not_found` for an unknown token, `429 rate_limited` above 600 requests a minute to the endpoint, `503 service_unavailable` when the extension is not enabled with `webhooks.receive` or no longer declares the webhook, `413 payload_too_large` for a body over the webhook's limit, and `500 internal_error` when the component fails. See [Receive webhooks](https://github.com/attricat/attricat-extension-sdk/blob/main/docs/server.md#receive-webhooks).

## GET /public/extension-files/{token}

Download a file from a public link

A file behind a public link an extension issued. No credentials: the token in the link is the credential. It works while the link is unexpired and the extension is enabled with `attricat.files.public_links` and `attricat.files.read`.

## GET /public/extension-oauth/callback

Finish a connection's browser authorization

Where a provider sends the browser back after an authorization-code connection was approved. The single-use OAuth state is the credential, together with the browser session that started the authorization.
