//! Extension scaffolding, validation and the dev loop.

use super::*;

#[test]
fn new_extensions_have_a_valid_native_manifest() {
    use attricat_extension_manifest::extensions::{Manifest, RenderingMode, SUPPORTED_HOST_API};

    let directory = tempfile::tempdir().unwrap();
    let target = directory.path().join("native");
    crate::commands::extension::scaffold::scaffold(&target, "acme.native", "Acme", None, false)
        .unwrap();
    let manifest: Manifest =
        serde_json::from_slice(&fs::read(target.join("manifest.json")).unwrap()).unwrap();
    manifest.validate(SUPPORTED_HOST_API).unwrap();
    assert!(
        manifest.ui.iter().all(
            |contribution| manifest.rendering_mode(contribution) == Some(RenderingMode::Native)
        )
    );
    for file in [
        "package.json",
        "pnpm-workspace.yaml",
        "vite.config.ts",
        "src/main.tsx",
        "src/Summary.test.tsx",
    ] {
        assert!(target.join(file).is_file(), "{file}");
    }
    // A local SDK checkout is linked, never published versions.
    let linked = directory.path().join("linked");
    crate::commands::extension::scaffold::scaffold(
        &linked,
        "acme.native",
        "Acme",
        Some(std::path::Path::new("/sdk")),
        false,
    )
    .unwrap();
    let package: Value =
        serde_json::from_slice(&fs::read(linked.join("package.json")).unwrap()).unwrap();
    assert_eq!(
        package["dependencies"]["@attricat/extension"],
        "link:/sdk/packages/extension"
    );
    // Never into a directory that already holds files.
    assert!(
        crate::commands::extension::scaffold::scaffold(&target, "acme.native", "Acme", None, false)
            .is_err()
    );
    assert!(
        crate::commands::extension::scaffold::scaffold(
            &directory.path().join("bad"),
            "a b",
            "Acme",
            None,
            false
        )
        .is_err()
    );
    // The npm registry has no SDK, so new extensions pin its release tarballs.
    let package: Value =
        serde_json::from_slice(&fs::read(target.join("package.json")).unwrap()).unwrap();
    assert!(
        package["dependencies"]["@attricat/extension"]
            .as_str()
            .unwrap()
            .starts_with("https://github.com/attricat/attricat-extension-sdk/releases/download/")
    );
}

#[test]
fn the_command_line_definition_is_consistent() {
    // Clap reports a subcommand argument that clashes with a global one only
    // at run time, when the command is used.
    use clap::CommandFactory;
    crate::cli::Cli::command().debug_assert();
}

#[test]
fn new_extensions_with_a_server_have_a_valid_manifest() {
    use attricat_extension_manifest::extensions::{
        ActionInvocation, ArtifactKind, Manifest, SUPPORTED_HOST_API,
    };

    let directory = tempfile::tempdir().unwrap();
    let target = directory.path().join("full");
    crate::commands::extension::scaffold::scaffold(&target, "acme.full", "Acme", None, true)
        .unwrap();
    let manifest: Manifest =
        serde_json::from_slice(&fs::read(target.join("manifest.json")).unwrap()).unwrap();
    manifest.validate(SUPPORTED_HOST_API).unwrap();
    assert!(
        manifest
            .artifacts
            .iter()
            .any(|artifact| artifact.kind == ArtifactKind::ServerWasm)
    );
    // Panels cannot call commands, so an action must reach the template's own.
    assert!(manifest.ui.iter().any(|contribution| {
        contribution.invoke == Some(ActionInvocation::Command("ping".into()))
    }));
    for file in [
        "server/Cargo.toml",
        "server/src/lib.rs",
        "server/wit/attricat-host-1.1.0.wit",
    ] {
        assert!(target.join(file).is_file(), "{file}");
    }
}

#[test]
fn validate_reports_manifest_and_missing_file_problems() {
    use crate::commands::extension::validate::validate;

    let directory = tempfile::tempdir().unwrap();
    let target = directory.path().join("native");
    crate::commands::extension::scaffold::scaffold(&target, "acme.native", "Acme", None, false)
        .unwrap();
    // Declared build outputs do not exist yet.
    assert!(
        validate(&target)
            .unwrap_err()
            .to_string()
            .contains("dist/ui.js")
    );
    fs::create_dir_all(target.join("dist")).unwrap();
    fs::write(target.join("dist/ui.js"), "// built").unwrap();
    fs::write(
        target.join("dist/ui.js.build.json"),
        r#"{"ui_kit":"1.0.0"}"#,
    )
    .unwrap();
    let report: Value = serde_json::from_str(&validate(&target).unwrap()).unwrap();
    assert_eq!(report["extension_id"], "acme.native");
    // The manifest goes through the host's own parser, so a typo is caught.
    let manifest = fs::read_to_string(target.join("manifest.json")).unwrap();
    fs::write(
        target.join("manifest.json"),
        manifest.replace("\"permissions\"", "\"permission\""),
    )
    .unwrap();
    assert!(validate(&target).is_err());
    assert!(validate(&directory.path().join("notes.txt")).is_err());
}

#[tokio::test]
async fn extension_dev_swaps_the_built_bundle() {
    use std::sync::{Arc, Mutex};

    let received = Arc::new(Mutex::new(None));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn({
        let received = received.clone();
        async move {
            let app = axum::Router::new().route(
                "/extensions/{extension_id}/dev-artifact",
                axum::routing::put(
                    move |axum::extract::Path(extension_id): axum::extract::Path<String>,
                          headers: axum::http::HeaderMap,
                          body: axum::body::Bytes| {
                        let received = received.clone();
                        async move {
                            *received.lock().unwrap() = Some((
                                extension_id,
                                headers[axum::http::header::CONTENT_TYPE]
                                    .to_str()
                                    .unwrap()
                                    .to_owned(),
                                body.to_vec(),
                            ));
                            axum::http::StatusCode::NO_CONTENT
                        }
                    },
                ),
            );
            axum::serve(listener, app).await.unwrap();
        }
    });
    let directory = tempfile::tempdir().unwrap();
    let bundle = directory.path().join("ui.js");
    run(Cli {
        server: Url::parse(&format!("http://{address}")).unwrap(),
        token: None,
        token_stdin: false,
        session_file: None,
        credentials_file: Some(no_saved_login()),
        no_env: false,
        command: Command::Extension {
            command: crate::commands::extension::ExtensionCommand::Dev {
                extension_id: "acme.native".into(),
                bundle: Some(bundle.clone()),
                component: None,
                build: Some(format!(
                    "printf 'export const built = 1;' > '{}'",
                    bundle.display()
                )),
                watch: vec![],
                once: true,
            },
        },
    })
    .await
    .unwrap();
    assert_eq!(
        received.lock().unwrap().take().unwrap(),
        (
            "acme.native".to_owned(),
            "text/javascript".to_owned(),
            b"export const built = 1;".to_vec()
        )
    );
    server.abort();
}

#[tokio::test]
async fn extension_dev_rebuilds_after_a_change_made_during_the_first_build() {
    let (swapped, mut swaps) = tokio::sync::mpsc::unbounded_channel();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let app = axum::Router::new().route(
            "/extensions/{extension_id}/dev-artifact",
            axum::routing::put(move |body: String| async move {
                swapped.send(body).unwrap();
                axum::http::StatusCode::NO_CONTENT
            }),
        );
        axum::serve(listener, app).await.unwrap();
    });
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("source.js");
    let bundle = directory.path().join("ui.js");
    fs::write(&source, "first").unwrap();
    let api = Api::new(
        Client::new(),
        Url::parse(&format!("http://{address}")).unwrap(),
    );
    // The first build reads the source, which is then saved again before the
    // build ends.
    let build = format!(
        "cp '{source}' '{bundle}'; if grep -q first '{source}'; then sleep 0.1; printf second > '{source}'; fi",
        source = source.display(),
        bundle = bundle.display(),
    );
    let dev = crate::commands::extension::dev::dev(
        &api,
        crate::commands::extension::dev::DevOptions {
            extension_id: "acme.native".into(),
            bundle: Some(bundle),
            server: None,
            build: Some(build),
            watch: vec![source],
            once: false,
        },
    );
    let swapped_twice = async {
        assert_eq!(swaps.recv().await.unwrap(), "first");
        assert_eq!(swaps.recv().await.unwrap(), "second");
    };
    tokio::time::timeout(std::time::Duration::from_secs(10), async {
        tokio::select! {
            result = dev => panic!("the dev loop ended: {result:?}"),
            () = swapped_twice => {}
        }
    })
    .await
    .expect("the change must be built");
    server.abort();
}
