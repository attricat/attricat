//! Private and configured destinations (host API 1.7): a rule reaches a
//! private network or the host its installation's configuration names only
//! once an administrator approved that exact `host:port`. The service here
//! is a real HTTPS server on `localhost`, reached without the development
//! egress overrides: DNS answers loopback, and the deployment's private CA
//! (`EXTENSION_PRIVATE_EGRESS_CA_FILE`) signs its certificate.

use crate::support;

use std::sync::Arc;

use api::{
    extension_runtime::{
        ExtensionHook, ExtensionRuntime, ExtensionRuntimeConfig, Viewer,
        use_private_egress_certificates,
    },
    repository::{AttricatRepository, RepositoryError},
    storage::FakeObjectStore,
};
use axum::{Json, Router, extract::Request, routing::any};
use support::*;

const EXTENSION: &str = "acme.private";
const PERMISSIONS: &[&str] = &["network.request", "client.commands"];

async fn echo(request: Request) -> Json<Value> {
    Json(json!({"path": request.uri().path(), "method": request.method().as_str()}))
}

/// Every request the service received: path, `Idempotency-Key` and
/// `Authorization`.
pub(crate) static RECEIVED: std::sync::Mutex<Vec<Value>> = std::sync::Mutex::new(Vec::new());

/// What `/svc/render` puts before the request body it echoes.
pub(crate) const RENDERED_PREFIX: &[u8] = b"%PDF-1.4 rendered\n";
/// The body size `/svc/large` and `/svc/large-stream` answer with.
pub(crate) const LARGE_RESPONSE_BYTES: usize = 4096;

/// Render-service endpoints for exchanges: an echo with a PDF prefix, a
/// body that stalls after it began, oversized bodies with and without a
/// length, and an empty answer.
async fn render(request: Request) -> axum::response::Response {
    use axum::response::IntoResponse as _;
    let (parts, body) = request.into_parts();
    let body = axum::body::to_bytes(body, 1 << 20).await.unwrap();
    let header = |name: &str| {
        parts
            .headers
            .get(name)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned)
    };
    RECEIVED.lock().unwrap().push(json!({
        "path": parts.uri.path(),
        "idempotency_key": header("idempotency-key"),
        "authorization": header("authorization"),
    }));
    // `/svc/<endpoint>/<key>`: each test run uses its own key.
    match parts.uri.path().split('/').nth(2).unwrap_or_default() {
        "render" => (
            [
                ("content-type", "application/pdf"),
                ("x-render-id", "r-1"),
                ("set-cookie", "session=leak"),
            ],
            [RENDERED_PREFIX, &body[..]].concat(),
        )
            .into_response(),
        "slow" => {
            let stream = async_stream::stream! {
                yield Ok::<_, std::io::Error>(bytes::Bytes::from_static(b"%PDF-1.4 partial"));
                tokio::time::sleep(std::time::Duration::from_secs(5)).await;
                yield Ok(bytes::Bytes::from_static(b" late"));
            };
            (
                [("content-type", "application/pdf")],
                axum::body::Body::from_stream(stream),
            )
                .into_response()
        }
        "large" => vec![b'x'; LARGE_RESPONSE_BYTES].into_response(),
        "large-stream" => {
            let stream = async_stream::stream! {
                for _ in 0..LARGE_RESPONSE_BYTES / 512 {
                    yield Ok::<_, std::io::Error>(bytes::Bytes::from(vec![b'x'; 512]));
                }
            };
            axum::body::Body::from_stream(stream).into_response()
        }
        "empty" => axum::http::StatusCode::NO_CONTENT.into_response(),
        _ => {
            Json(json!({"path": parts.uri.path(), "method": parts.method.as_str()})).into_response()
        }
    }
}

/// One service for the whole test binary, like the brokered egress mock:
/// the private CA is process-wide.
pub(crate) fn private_service() -> u16 {
    static SERVICE: std::sync::OnceLock<u16> = std::sync::OnceLock::new();
    *SERVICE.get_or_init(|| {
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let runtime = tokio::runtime::Runtime::new().unwrap();
            runtime.block_on(async move {
                let router = Router::new()
                    .route("/svc/{*path}", any(render))
                    .fallback(any(echo));
                sender.send(serve_private_tls(router).await).unwrap();
                std::future::pending::<()>().await;
            });
        });
        let address = receiver.recv().unwrap();
        use_private_egress_certificates(private_ca_pem()).unwrap();
        address.port()
    })
}

fn manifest(port: u16, version: &str, configured_paths: Value) -> Value {
    json!({
        "manifest_version": 1,
        "name": "Private destinations fixture",
        "version": version,
        "description": "private and configured host permissions",
        "icons": {"48": "icon.png"},
        "attricat": {"id": EXTENSION, "host_api": "^1.1"},
        "permissions": PERMISSIONS,
        "configuration": {"version": 1, "schema": {
            "type": "object",
            "properties": {
                "service_url": {"type": "string"},
                "public_url": {"type": "string"}
            }
        }},
        "host_permissions": [
            {"id": "configured", "host_from": "service_url", "paths": configured_paths,
             "private_destinations": true, "methods": ["GET", "POST"]}
        ],
        "optional_host_permissions": [
            {"id": "fixed", "matches": [format!("https://localhost:{port}/fixed/*")],
             "private_destinations": true, "methods": ["GET"]},
            {"id": "public-configured", "host_from": "public_url", "paths": ["/*"], "methods": ["GET"]},
            {"id": "public", "matches": ["https://api.example.com/*"], "methods": ["GET"]}
        ],
        "artifacts": [{"id": "server", "kind": "server_wasm", "path": "server.wasm"}],
        "server": {
            "commands": [{"id": "call", "handler": "call", "request_schema": {"type": "object"}, "response_schema": {"type": "object"}}]
        }
    })
}

fn archive(port: u16, version: &str, configured_paths: Value) -> Vec<u8> {
    let component = build_test_component(
        "attricat-export-test-component",
        "export-test.component.wasm",
    );
    let manifest = serde_json::to_vec(&manifest(port, version, configured_paths)).unwrap();
    tar_zst(&[("manifest.json", &manifest), ("server.wasm", &component)])
}

/// Calls `network.request.v2` through the component as the installation
/// stands now.
async fn request(
    repository: &AttricatRepository,
    store: &Arc<FakeObjectStore>,
    rule: &str,
    url: &str,
) -> Value {
    let release = repository
        .installed_extension(EXTENSION)
        .await
        .unwrap()
        .installed_release_id;
    let installation = repository
        .runtime_extension_installation(EXTENSION, release)
        .await
        .unwrap()
        .expect("the extension is enabled and authorized");
    let runtime = ExtensionRuntime::new(store.clone(), ExtensionRuntimeConfig::default()).unwrap();
    let response = runtime
        .invoke_command(
            &installation,
            repository.clone(),
            ExtensionHook::Command,
            "call",
            &json!({"operation": "network.request.v2", "request": {
                "host_permission_id": rule, "method": "GET", "url": url
            }})
            .to_string(),
            &Viewer::default(),
            65536,
        )
        .await
        .unwrap();
    serde_json::from_str(&response).unwrap()
}

fn echoed_path(response: &Value) -> String {
    let body = base64_decode(response["ok"]["body_base64"].as_str().unwrap_or_default());
    let body: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    body["path"].as_str().unwrap_or_default().to_owned()
}

fn refused(response: &Value) -> bool {
    response["error"]
        .as_str()
        .is_some_and(|error| error.contains("not granted"))
}

async fn lifecycle_diagnostics(pool: &sqlx::PgPool, operation: &str) -> Vec<Value> {
    sqlx::query_scalar("SELECT diagnostics FROM extension_lifecycle_records WHERE extension_id = $1 AND operation = $2 AND source = 'host_permission' ORDER BY created_at")
        .bind(EXTENSION)
        .bind(operation)
        .fetch_all(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn private_and_configured_destinations_need_an_exact_approval(pool: sqlx::PgPool) {
    let port = private_service();
    let localhost = format!("localhost:{port}");
    let repository =
        AttricatRepository::system(pool.clone()).for_workspace(bootstrap_workspace_id());
    let store = Arc::new(FakeObjectStore::available());
    let installer =
        api::extension_installer::ExtensionInstaller::new(repository.clone(), store.clone());
    installer
        .install("test", &archive(port, "1.0.0", json!(["/svc/*"])))
        .await
        .unwrap();
    repository
        .configure_extension(
            EXTENSION,
            json!({"service_url": format!("https://localhost:{port}"), "public_url": format!("https://localhost:{port}")}),
        )
        .await
        .unwrap();
    for capability in PERMISSIONS {
        repository
            .grant_extension(EXTENSION, "capability", capability)
            .await
            .unwrap();
    }

    // A configured rule is granted only with the destination it resolves
    // to now; a grant without one, or with another, names the right one.
    for destination in [None, Some("localhost:1"), Some("evil.example.com:443")] {
        match repository
            .grant_extension_destination(EXTENSION, "host_permission", "configured", destination)
            .await
        {
            Err(RepositoryError::ExtensionDestinationMismatch {
                host_permission_id,
                destination,
            }) => {
                assert_eq!(host_permission_id, "configured");
                assert_eq!(destination.as_deref(), Some(localhost.as_str()));
            }
            other => panic!("{destination:?} was accepted: {other:?}"),
        }
    }
    // A rule without approval takes no destination.
    assert!(
        repository
            .grant_extension_destination(EXTENSION, "host_permission", "public", Some(&localhost))
            .await
            .is_err()
    );
    // A public configured rule may not name loopback at all.
    match repository
        .grant_extension(EXTENSION, "host_permission", "public-configured")
        .await
    {
        Err(RepositoryError::ExtensionDestinationMismatch { destination, .. }) => {
            assert_eq!(destination, None)
        }
        other => panic!("a public rule was approved for loopback: {other:?}"),
    }
    repository
        .grant_extension_destination(EXTENSION, "host_permission", "configured", Some(&localhost))
        .await
        .unwrap();
    let approved = lifecycle_diagnostics(&pool, "grant").await;
    assert_eq!(
        approved.last().unwrap(),
        &json!({"grant_id": "configured", "destination": localhost, "private": true, "configured": true})
    );
    repository.enable_extension(EXTENSION).await.unwrap();

    // The approved configured host is reachable on its paths only.
    let base = format!("https://localhost:{port}");
    let response = request(
        &repository,
        &store,
        "configured",
        &format!("{base}/svc/ping"),
    )
    .await;
    assert_eq!(response["ok"]["status"], 200, "{response}");
    assert_eq!(echoed_path(&response), "/svc/ping");
    assert!(refused(
        &request(&repository, &store, "configured", &format!("{base}/admin")).await
    ));

    // A private destination that was not approved is unreachable, and so
    // is one behind an unapproved optional rule.
    assert!(refused(
        &request(&repository, &store, "fixed", &format!("{base}/fixed/x")).await
    ));
    // A public rule never reaches a host that resolves to loopback, even
    // under a name the configuration check lets through.
    let dotted = format!("https://localhost.:{port}");
    repository
        .configure_extension(
            EXTENSION,
            json!({"service_url": format!("https://localhost:{port}"), "public_url": dotted}),
        )
        .await
        .unwrap();
    repository
        .grant_extension_destination(
            EXTENSION,
            "host_permission",
            "public-configured",
            Some(&format!("localhost.:{port}")),
        )
        .await
        .unwrap();
    let public = request(
        &repository,
        &store,
        "public-configured",
        &format!("{dotted}/x"),
    )
    .await;
    assert!(
        public["error"]
            .as_str()
            .is_some_and(|error| error.contains("unsafe address")),
        "{public}"
    );
    repository
        .grant_extension_destination(EXTENSION, "host_permission", "fixed", Some(&localhost))
        .await
        .unwrap();
    let fixed = request(&repository, &store, "fixed", &format!("{base}/fixed/x")).await;
    assert_eq!(fixed["ok"]["status"], 200, "{fixed}");

    // Changing the configured host withdraws the approval: the extension
    // stays enabled, but the rule is unusable until the new host is
    // approved, and the extension cannot be enabled again before that.
    let moved = format!("https://127.0.0.1:{port}");
    repository
        .configure_extension(
            EXTENSION,
            json!({"service_url": moved, "public_url": "https://render.example.com"}),
        )
        .await
        .unwrap();
    assert!(refused(
        &request(
            &repository,
            &store,
            "configured",
            &format!("{base}/svc/ping")
        )
        .await
    ));
    assert!(refused(
        &request(
            &repository,
            &store,
            "configured",
            &format!("{moved}/svc/ping")
        )
        .await
    ));
    repository.disable_extension(EXTENSION).await.unwrap();
    match repository.enable_extension(EXTENSION).await {
        Err(RepositoryError::ExtensionDestinationUnapproved {
            host_permission_id,
            destination,
        }) => {
            assert_eq!(host_permission_id, "configured");
            assert_eq!(destination, Some(format!("127.0.0.1:{port}")));
        }
        other => panic!("enabled without approval: {other:?}"),
    }
    let ip = format!("127.0.0.1:{port}");
    repository
        .grant_extension_destination(EXTENSION, "host_permission", "configured", Some(&ip))
        .await
        .unwrap();
    repository.enable_extension(EXTENSION).await.unwrap();
    let response = request(
        &repository,
        &store,
        "configured",
        &format!("{moved}/svc/ping"),
    )
    .await;
    assert_eq!(response["ok"]["status"], 200, "{response}");

    // Revoking an approval is recorded with the destination it approved.
    repository
        .revoke_extension_grant(EXTENSION, "host_permission", "fixed")
        .await
        .unwrap();
    assert_eq!(
        lifecycle_diagnostics(&pool, "revoke").await.last().unwrap(),
        &json!({"grant_id": "fixed", "destination": localhost, "private": true, "configured": false})
    );
    assert!(refused(
        &request(&repository, &store, "fixed", &format!("{base}/fixed/x")).await
    ));
    repository
        .grant_extension_destination(EXTENSION, "host_permission", "fixed", Some(&localhost))
        .await
        .unwrap();

    // An upgrade keeps an approval only while its rule is unchanged.
    installer
        .upgrade("test", &archive(port, "1.1.0", json!(["/svc/*", "/v2/*"])))
        .await
        .unwrap();
    let grants = repository.extension_grants(EXTENSION).await.unwrap();
    let destination = |id: &str| {
        grants
            .iter()
            .find(|grant| grant.grant_id == id)
            .map(|grant| grant.destination.clone())
    };
    assert_eq!(destination("fixed"), Some(Some(localhost.clone())));
    assert_eq!(destination("configured"), None);
}

fn base64_decode(value: &str) -> Vec<u8> {
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD
        .decode(value)
        .unwrap_or_default()
}
