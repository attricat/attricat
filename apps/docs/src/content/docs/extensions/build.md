---
title: Build an extension
description: What an Attricat extension is made of, how to start one, and where the authoring guides live.
---

An extension is a `.tar.zst` archive with a `manifest.json` at its root and the files the manifest declares. It can contain:

- **Server components**: WebAssembly components that handle catalog events, answer commands from the extension's UI, and run long operations such as imports and exports.
- **Client UI** at fixed places in the web app, or as full pages: declarative contributions that Attricat draws, native UI composed from Attricat UI kit components in an isolated Worker, or frame UI with its own HTML in a sandboxed frame.
- **Declarations** the host acts on without running your code: attribute types, table cells, configuration schemas, and event contracts.

Extension code never runs in Attricat's own process or page, and it can do only what a workspace administrator has [granted](/builders/extensions/).

## Start a project

The quickest way to a working extension is to generate one:

```sh
acli extension new inventory --id acme.inventory --name "Inventory" --with-server
cd inventory
pnpm install
pnpm test
pnpm package
acli extension validate dist/acme.inventory-0.1.0.tar.zst
```

This creates a native UI with a panel, an attribute editor, and a test, and with `--with-server` also a Rust server component that answers one command. Leave out `--with-server` for a UI-only extension. Building the server component needs the `wasm32-unknown-unknown` Rust target and `wasm-tools`. `acli extension dev` then reloads the extension in a development server whenever you change it; see the [CLI reference](/reference/cli/).

## Authoring guides

The guides for extension authors live with the [Attricat extension SDK](https://github.com/attricat/attricat-extension-sdk), next to the packages and host ABI they describe:

| Guide | What it covers |
| --- | --- |
| [Build an extension](https://github.com/attricat/attricat-extension-sdk/blob/main/docs/build.md) | The parts of an extension, the security model, packaging, local testing, and publishing. Start here. |
| [Manifest reference](https://github.com/attricat/attricat-extension-sdk/blob/main/docs/manifest.md) | Every field of `manifest.json`: capabilities, host permissions, contributions, and declarations. |
| [Server runtime](https://github.com/attricat/attricat-extension-sdk/blob/main/docs/server.md) | Server components: catalog events, catalog reads and writes, external calls, published events, and webhooks. |
| [Native UI](https://github.com/attricat/attricat-extension-sdk/blob/main/docs/native.md) | Tabs, panels, dialogs, settings, and attribute editors drawn from UI kit components. |
| [UI kit reference](https://github.com/attricat/attricat-extension-sdk/blob/main/docs/ui-kit.md) | Every UI kit element, with its props, events, and limits. |
| [Client contributions](https://github.com/attricat/attricat-extension-sdk/blob/main/docs/client.md) | Pages, panels, and actions in sandboxed frames, table cells, and the catalog client API. |
| [Operations and connectors](https://github.com/attricat/attricat-extension-sdk/blob/main/docs/operations.md) | Long-running, checkpointed operations for imports, exports, and file transfers, with schedules and blueprint connector jobs. |
| [Export connectors](https://github.com/attricat/attricat-extension-sdk/blob/main/docs/exports.md) | Keeping a marketplace or storefront in sync with the catalog. |

A reference extension, [`attricat-extension-example`](https://github.com/attricat/attricat-extension-example), shows these parts working together: it computes numeric attributes from formulas and generates PDF documents, with a workbench page, a record action, a table cell, a server event handler, and interactive operations.
