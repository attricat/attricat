//! `acli extension new`: a native UI extension, optionally with a server
//! component, ready to build and pack.

use std::path::{Path, PathBuf};

use attricat_extension_manifest::extensions::MAX_EXTENSION_IDENTIFIER_BYTES;
use serde_json::json;

use crate::error::CliError;

/// The SDK release a new extension depends on when no local SDK is given. The
/// packages are published only as tarballs of the SDK's GitHub releases.
const SDK_RELEASE_URL: &str =
    "https://github.com/attricat/attricat-extension-sdk/releases/download/v0.1.2";
const EXTENSION_SDK_TARBALL: &str = "attricat-extension-0.1.2.tgz";
const UI_KIT_TARBALL: &str = "attricat-ui-kit-1.0.0.tgz";
/// The released host ABI a new server component is built against.
const HOST_WIT_FILE: &str = "attricat-host-1.1.0.wit";
const HOST_WIT: &str =
    include_str!("../../../../../crates/extension-runtime/wit-released/attricat-host-1.1.0.wit");
/// The UI kit versions the new extension declares it works with.
const UI_KIT_RANGE: &str = "^1.0";
/// The host API range of the new manifest.
const HOST_API_RANGE: &str = ">=1.1.0, <2.0.0";

/// Writes a native Preact extension into `directory`, which must not exist
/// or be empty. With `sdk`, the packages link to that local SDK checkout.
pub(crate) fn scaffold(
    directory: &Path,
    extension_id: &str,
    name: &str,
    sdk: Option<&Path>,
    server: bool,
) -> Result<String, CliError> {
    if !extension_id
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte))
        || extension_id.is_empty()
        || extension_id.len() > MAX_EXTENSION_IDENTIFIER_BYTES
    {
        return Err(CliError::Input(format!(
            "extension ids use 1-{MAX_EXTENSION_IDENTIFIER_BYTES} letters, digits, '.', '_' or '-'"
        )));
    }
    if directory
        .read_dir()
        .is_ok_and(|mut entries| entries.next().is_some())
    {
        return Err(CliError::Input(format!(
            "{} already exists and is not empty",
            directory.display()
        )));
    }
    let dependency = |package: &str, tarball: &str| match sdk {
        Some(sdk) => format!("link:{}", sdk.join("packages").join(package).display()),
        None => format!("{SDK_RELEASE_URL}/{tarball}"),
    };
    let mut scripts = json!({
        "build": "vite build",
        "test": "vitest run",
        "package": "vite build && attricat-pack"
    });
    if server {
        // After the Vite build, which empties dist/.
        scripts["build:server"] = BUILD_SERVER_SCRIPT.into();
        scripts["package"] = "vite build && pnpm build:server && attricat-pack".into();
    }
    let mut files: Vec<(PathBuf, String)> = vec![
        ("manifest.json".into(), manifest(extension_id, name, server)),
        (
            "package.json".into(),
            pretty(json!({
                "name": extension_id,
                "private": true,
                "type": "module",
                "scripts": scripts,
                "dependencies": {
                    "@attricat/extension": dependency("extension", EXTENSION_SDK_TARBALL),
                    "@attricat/ui-kit": dependency("ui-kit", UI_KIT_TARBALL),
                    "preact": "^10.26.4"
                },
                "devDependencies": {
                    "typescript": "^5.8.3",
                    "vite": "^6.3.5",
                    "vitest": "^3.2.4"
                }
            })),
        ),
        ("pnpm-workspace.yaml".into(), PNPM_WORKSPACE.into()),
        ("vite.config.ts".into(), VITE_CONFIG.into()),
        ("tsconfig.json".into(), TSCONFIG.into()),
        ("src/main.tsx".into(), MAIN.into()),
        ("src/Summary.tsx".into(), SUMMARY.into()),
        ("src/UnitEditor.tsx".into(), UNIT_EDITOR.into()),
        ("src/Summary.test.tsx".into(), SUMMARY_TEST.into()),
        ("assets/icon-48.svg".into(), ICON.into()),
        ("README.md".into(), readme(extension_id, name, server)),
        (".gitignore".into(), "node_modules\ndist\ntarget\n".into()),
    ];
    if server {
        files.extend([
            ("server/Cargo.toml".into(), SERVER_CARGO_TOML.into()),
            ("server/src/lib.rs".into(), SERVER_LIB.into()),
            (
                format!("server/wit/{HOST_WIT_FILE}").into(),
                HOST_WIT.into(),
            ),
        ]);
    }
    for (path, content) in &files {
        let path = directory.join(path);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|error| {
                CliError::Input(format!("cannot create {}: {error}", parent.display()))
            })?;
        }
        std::fs::write(&path, content).map_err(|error| {
            CliError::Input(format!("cannot write {}: {error}", path.display()))
        })?;
    }
    Ok(pretty(json!({
        "directory": directory.display().to_string(),
        "extension_id": extension_id,
        "files": files.iter().map(|(path, _)| path.display().to_string()).collect::<Vec<_>>(),
        "next": ["pnpm install", "pnpm test", "pnpm package", "acli extension sideload --file dist/<archive>.tar.zst"]
    })))
}

fn pretty(value: serde_json::Value) -> String {
    format!(
        "{}\n",
        serde_json::to_string_pretty(&value).expect("JSON value")
    )
}

fn manifest(extension_id: &str, name: &str, server: bool) -> String {
    let mut manifest = json!({
        "manifest_version": 1,
        "name": name,
        "version": "0.1.0",
        "description": format!("{name}: native UI built with the Attricat UI kit."),
        "icons": {"48": "assets/icon-48.svg"},
        "attricat": {"id": extension_id, "host_api": HOST_API_RANGE},
        "permissions": ["client.blueprint_panel", "client.attribute_editor", "storage.extension"],
        // Installations start with an empty configuration object, which the
        // host accepts only against a declared schema.
        "configuration": {
            "version": 1,
            "schema": {"type": "object", "properties": {}, "additionalProperties": false}
        },
        "artifacts": [
            {"id": "ui", "kind": "client_native", "path": "dist/ui.js", "ui_kit": UI_KIT_RANGE}
        ],
        "ui": [
            {
                "id": "summary",
                "version": 1,
                "kind": "panel",
                "artifact": "ui",
                "outlet": "blueprint_panel",
                "title": "Summary",
                "translations": {"pl": {"title": "Podsumowanie"}}
            },
            {
                "id": "unit",
                "version": 1,
                "kind": "editor",
                "artifact": "ui",
                "outlet": "attribute_editor",
                "title": "Unit",
                "editor": {
                    "value_types": ["string"],
                    "props": {"units": {"type": "string", "max_length": 120}}
                }
            }
        ]
    });
    if server {
        manifest["permissions"]
            .as_array_mut()
            .expect("permissions are a list")
            .extend([
                "client.commands".into(),
                "client.record_header_action".into(),
                "logging.write".into(),
            ]);
        // Panels are read-only, so an action is what reaches the command.
        manifest["ui"]
            .as_array_mut()
            .expect("contributions are a list")
            .push(json!({
                "id": "ping-action",
                "version": 1,
                "kind": "action",
                "outlet": "record_header_action",
                // It appears on blueprints whose views.detail lists it.
                "view": "detail",
                "title": "Ping",
                "icon": "send",
                "invoke": {"command": "ping"}
            }));
        manifest["artifacts"]
            .as_array_mut()
            .expect("artifacts are a list")
            .push(json!({"id": "server", "kind": "server_wasm", "path": SERVER_ARTIFACT_PATH}));
        manifest["server"] = json!({
            "commands": [{
                "id": "ping",
                "handler": "ping",
                "request_schema": {"type": "object"},
                "response_schema": {"type": "object"}
            }]
        });
    }
    pretty(manifest)
}

fn readme(extension_id: &str, name: &str, server: bool) -> String {
    let server_notes = if server {
        format!(
            "\n`server/` is a WebAssembly component built with `pnpm build:server`, which needs\n\
             the `wasm32-unknown-unknown` Rust target and `wasm-tools`. It answers the `ping`\n\
             command, which the **Ping** action in a record's Actions menu calls. The action\n\
             appears on blueprints whose detail view lists it:\n\n\
             ```yaml\nviews:\n  detail:\n    type: stack\n    extensions: [{extension_id}/ping-action]\n```\n\n\
             `acli extension dev {extension_id} --component {SERVER_ARTIFACT_PATH} --build\n\
             \"pnpm build:server\" --watch server/src` hot-swaps it the same way.\n"
        )
    } else {
        String::new()
    };
    format!(
        "# {name}\n\n\
         A native UI extension (`{extension_id}`). Its code runs in a Worker and composes\n\
         Attricat UI kit components; Attricat draws them with its own components.\n\n\
         - `src/main.tsx` registers one component per contribution in `manifest.json`.\n\
         - `pnpm test` renders contributions with the SDK test harness.\n\
         - `pnpm package` builds `dist/ui.js` and packs the archive to side-load.\n\
         - `acli extension dev {extension_id} --build \"pnpm build\" --watch src` rebuilds and\n\
           hot-swaps the Worker in a development server without a new upload or grants.\n\n\
         A blueprint field uses the editor from `views.detail`:\n\n\
         ```yaml\n- type: field\n  field: size\n  editor: {{id: unit, version: 1, props: {{units: \"S,M,L\"}}}}\n```\n{server_notes}"
    )
}

/// Where the server component is built, as the manifest declares it.
const SERVER_ARTIFACT_PATH: &str = "dist/server.wasm";
const BUILD_SERVER_SCRIPT: &str = "cargo build --manifest-path server/Cargo.toml --release --target wasm32-unknown-unknown && mkdir -p dist && wasm-tools component new server/target/wasm32-unknown-unknown/release/server_component.wasm -o dist/server.wasm";

const SERVER_CARGO_TOML: &str = r#"[package]
name = "server_component"
version = "0.1.0"
edition = "2024"
publish = false

[lib]
crate-type = ["cdylib"]

[dependencies]
wit-bindgen = "0.57.1"

[workspace]
"#;

const SERVER_LIB: &str = r##"// One component answers commands, events and operations. See the Server runtime
// and Operations pages of the extension docs.
wit_bindgen::generate!({ path: "wit", world: "outcome-extension" });

use attricat::host::api::{self, Event};
use attricat::host::outcomes::Failure;
use exports::attricat::host::command_handler::{CommandRequest, CommandResponse};
use exports::attricat::host::deferrable_operations::{BatchOutcome, OperationRequest};
use exports::attricat::host::event_handler::Delivery;

struct Extension;

impl exports::attricat::host::command_handler::Guest for Extension {
    fn handle_command(request: CommandRequest) -> Result<CommandResponse, String> {
        match request.handler.as_str() {
            "ping" => {
                // Needs logging.write. A failed log is not worth failing for.
                let _ = api::log("info", "ping");
                Ok(CommandResponse {
                    payload: r#"{"notification":{"message":"Pong","severity":"info"}}"#.into(),
                })
            }
            other => Err(format!("unknown command {other}")),
        }
    }
}

// Declare handlers in manifest.json's `server` section before relying on these.
impl exports::attricat::host::event_handler::Guest for Extension {
    fn handle_event(_event: Event, _delivery: Delivery) -> Result<(), Failure> {
        Ok(())
    }
}

impl exports::attricat::host::deferrable_operations::Guest for Extension {
    fn prepare(_request: OperationRequest) -> Result<String, String> {
        Ok(String::new())
    }

    fn start(_request: OperationRequest) -> Result<String, String> {
        Ok(String::new())
    }

    fn process_batch(_request: OperationRequest) -> Result<BatchOutcome, Failure> {
        Ok(BatchOutcome {
            checkpoint: "{}".into(),
            progress: "{}".into(),
            done: true,
            resume_after_ms: None,
        })
    }

    fn checkpoint(_request: OperationRequest) -> Result<(), String> {
        Ok(())
    }

    fn finish(_request: OperationRequest) -> Result<(), String> {
        Ok(())
    }

    fn cancel(_request: OperationRequest) -> Result<(), String> {
        Ok(())
    }
}

export!(Extension);
"##;

// Vite's esbuild has a build script, and pnpm fails an install that leaves one
// unapproved.
const PNPM_WORKSPACE: &str = "allowBuilds:\n  esbuild: true\n";

const VITE_CONFIG: &str = "import { defineConfig } from 'vite';
import { attricatExtension } from '@attricat/extension/vite';

// One self-contained Worker bundle at dist/ui.js, within the size budget,
// with the UI kit version it was built against recorded beside it.
export default defineConfig(attricatExtension({ entry: 'src/main.tsx' }));
";

const TSCONFIG: &str = r#"{
  "compilerOptions": {
    "target": "ES2022",
    "module": "ESNext",
    "moduleResolution": "Bundler",
    "jsx": "react-jsx",
    "jsxImportSource": "preact",
    "strict": true,
    "noEmit": true,
    "skipLibCheck": true
  },
  "include": ["src"]
}
"#;

const MAIN: &str = "import { register } from '@attricat/extension';
import { Summary } from './Summary';
import { UnitEditor } from './UnitEditor';

// Each id is a contribution declared in manifest.json.
register('summary', Summary);
register('unit', UnitEditor);
";

const SUMMARY: &str = "import { useOutletContext, useLocale } from '@attricat/extension';
import { Badge, Stack, Text } from '@attricat/ui-kit';

type BlueprintPanelContext = {
  blueprint_id: string;
  blueprint_version: number;
};

export const Summary = () => {
  const context = useOutletContext<BlueprintPanelContext>();
  const polish = useLocale().startsWith('pl');
  return (
    <Stack gap=\"sm\">
      <Text>{polish ? 'Wersja schematu' : 'Blueprint version'}</Text>
      <Badge tone=\"info\">{String(context.blueprint_version)}</Badge>
    </Stack>
  );
};
";

const UNIT_EDITOR: &str = "import { useEditor } from '@attricat/extension';
import { Select } from '@attricat/ui-kit';

/** Lets a field choose one of the units its blueprint lists in `units`. */
export const UnitEditor = () => {
  const editor = useEditor();
  const units = String(editor.props.units ?? '')
    .split(',')
    .map((unit) => unit.trim())
    .filter(Boolean);
  return (
    <Select
      hideLabel
      label={editor.attribute.name}
      onChange={({ value }) => editor.propose(value)}
      options={units.map((unit) => ({ value: unit, label: unit }))}
      value={typeof editor.value === 'string' ? editor.value : null}
    />
  );
};
";

const SUMMARY_TEST: &str = "import { describe, expect, it } from 'vitest';
import { renderContribution } from '@attricat/extension/testing';
import { Summary } from './Summary';

describe('Summary', () => {
  it('shows the blueprint version', async () => {
    const view = await renderContribution(Summary, {
      context: { blueprint_id: '00000000-0000-4000-8000-000000000000', blueprint_version: 3 },
    });
    expect(view.text(view.root)).toContain('3');
  });
});
";

const ICON: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="48" height="48" viewBox="0 0 48 48"><rect width="48" height="48" rx="10" fill="#4b5563"/><path d="M14 24h20M24 14v20" stroke="#fff" stroke-width="4" stroke-linecap="round"/></svg>
"##;
