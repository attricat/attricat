# Web app and development

What the web app loads to draw itself, and the routes extension development tools use. They are described for completeness: they change with the web app and are not covered by the [compatibility promise](/reference/compatibility/).

## GET /client-config

Read the web app's public settings

Public settings the web app loads before it renders: `default_language`, `sign_in_workspace`, `faro`, `web_url` and `billing_url`, each `null` when not configured.

## GET /auth/sample-logins

Read the sample accounts

The sample accounts, their shared password and the workspace identifier, when the deployment or the [demo workspace](/reference/api/#demo-workspaces) `login_identifier` names offers them; otherwise `null`.

## GET /extensions/runtime

List enabled client contributions

What the web app loads from enabled extensions.

## GET /extensions/{extension_id}/{contribution_id}/artifact

Download a contribution's client bundle

Needs `records.read`.

## POST /extensions/{extension_id}/{contribution_id}/storage/{release_id}

Read or write a contribution's storage

A contribution's extension storage. Needs `records.read`.

## POST /extensions/{extension_id}/{contribution_id}/frame-failures

Report a failed contribution frame

Reports that a contribution's frame could not start or went blank: `{"kind": "start_failed" | "stopped_working"}`. Counted in `attricat_extension_frame_failures_total`. Needs `records.read`.

## GET /extensions/{extension_id}/field-notes-source

Download an extension's field-note source

The client bundle of an extension that annotates record fields in the browser.

## GET /extensions/{extension_id}/configuration-editor

Read an extension's configuration editor

The descriptor of the editor the release declares for its configuration. `404` when it declares none.

## GET /extensions/{extension_id}/configuration-editor-artifact

Download an extension's configuration editor

The editor's client bundle.

## PUT /extensions/{extension_id}/dev-artifact

Replace an extension's client bundle

For extension development: stores a new client bundle for the installed release. `404` unless the server runs with `ATTRICAT_DEVTOOLS=true`. Needs `extensions.manage`.

## PUT /extensions/{extension_id}/dev-server-artifact

Replace an extension's server component

For extension development: stores a new server component for the installed release. `404` unless the server runs with `ATTRICAT_DEVTOOLS=true`.

## GET /workspace/navigation/sidebar

Read your sidebar

The shortcuts you can see, in sidebar order.
