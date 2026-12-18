//! Calls every route that names something by ID with another workspace's IDs.
//!
//! Two workspaces hold the same seeded data and share one owner, so neither
//! permissions nor membership can explain a refusal: only workspace scoping
//! can. Each request that names a foreign ID must answer exactly as it does
//! for an ID that does not exist, which also keeps IDs from being probed, and
//! must leave the other workspace's rows unchanged. The same request with the
//! caller's own IDs must then answer differently, which proves that the
//! request was well formed and that the ID decided the answer.
//!
//! A new route with a path parameter fails
//! [`every_route_parameter_has_a_fixture`] until its parameter is listed here.

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

use api::{
    repository::{AttricatRepository, WorkspaceControls},
    storage::{FakeObjectStore, ObjectStore, StoredObject},
};
use reqwest::{
    Method,
    header::{HeaderMap, HeaderValue},
};
use sha2::{Digest, Sha256};
use sqlx::AssertSqlSafe;

use crate::support::*;

const ROUTES: &str = include_str!("../../../crates/http/src/http/routes.rs");

/// Text only the other workspace's rows contain.
const FOREIGN_MARKER: &str = "foreign-secret";
const OWN_MARKER: &str = "own-data";

const EXTENSION: &str = "acme.isolation";

/// What a path parameter names.
#[derive(Clone, Copy, Debug)]
enum Param {
    /// A row of one workspace, under this key of [`Seed::ids`].
    Id(&'static str),
    /// A value that means the same in every workspace, such as a code.
    Shared(&'static str),
}

/// Routes the sweep leaves out, with the reason.
const EXEMPT: &[(&str, &str)] = &[
    (
        "/public/extension-files/{token}",
        "public: the secret token is the authorization",
    ),
    (
        "/public/extension-webhooks/{token}",
        "public: the secret token is the authorization",
    ),
    (
        "/auth/oidc/callback/{workspace_id}",
        "public: the provider redirects to the workspace it names",
    ),
    (
        "/auth/cli-login/requests/{user_code}",
        "a sign-in request belongs to no workspace until it is approved",
    ),
    (
        "/auth/cli-login/requests/{user_code}/approve",
        "a sign-in request belongs to no workspace until it is approved",
    ),
    (
        "/auth/cli-login/requests/{user_code}/deny",
        "a sign-in request belongs to no workspace until it is approved",
    ),
    (
        "/extension-registries/extensions/{owner}/{repository}",
        "names a public GitHub repository",
    ),
    (
        "/extension-registries/extensions/{owner}/{repository}/icon",
        "names a public GitHub repository",
    ),
];

/// What `name` stands for in `route`, or `None` for a parameter nobody has
/// classified.
fn param(route: &str, name: &str) -> Option<Param> {
    use Param::{Id, Shared};
    Some(match name {
        "record_id" => Id("record"),
        "blueprint_id" => Id("blueprint"),
        "conversation_id" => Id("conversation"),
        "tool_call_id" => Id("tool_call"),
        "artifact_id" if route.starts_with("/extension-runs/") => Id("interactive_artifact"),
        "artifact_id" => Id("artifact"),
        "release_id" => Id("release"),
        "asset_id" => Id("presentation_asset"),
        "plan_id" => Id("plan"),
        "application_id" => Id("application"),
        "install_id" => Id("solution_pack_install"),
        "notification_id" => Id("notification"),
        "token_id" => Id("token"),
        "member_id" => Id("member"),
        "grant_id" if route.starts_with("/workspace/members/") => Id("grant"),
        "consumer_id" => Id("consumer"),
        "event_id" => Id("event"),
        "role_id" => Id("role"),
        "team_id" => Id("team"),
        "user_id" => Id("user"),
        "invitation_id" => Id("invitation"),
        "rule_id" => Id("rule"),
        "finding_id" => Id("finding"),
        "workflow_id" => Id("workflow"),
        "definition_id" => Id("reusable_definition"),
        "revision_id" => Id("reusable_draft"),
        "group_id" => Id("reusable_group"),
        "file_id" => Id("file"),
        "hold_id" => Id("hold"),
        "comment_id" => Id("comment"),
        "import_id" => Id("record_import"),
        "workspace_export_id" => Id("workspace_export"),
        "history_id" => Id("history"),
        "context_id" => Id("context"),
        "run_id" if route.starts_with("/agent/") => Id("agent_run"),
        "run_id" if route.starts_with("/extension-runs/") => Id("interactive_run"),
        "run_id" if route.starts_with("/extension-operation-runs/") => Id("operation_run"),
        "run_id" if route.starts_with("/solution-packs/") => Id("check_run"),
        "run_id" if route == "/rule-runs/{run_id}/replay" => Id("failed_rule_run"),
        "run_id" if route.starts_with("/rule-runs/") => Id("rule_run"),
        "run_id" if route.starts_with("/workflow-runs/") => Id("workflow_run"),
        "id" if route.starts_with("/extension-registries/") => Id("registry_source"),
        "id" if route == "/extension-operation-runs/{id}/cancel" => Id("pending_run"),
        "id" if route == "/extension-operation-runs/{id}/replay" => Id("failed_run"),
        "id" if route.starts_with("/extension-operation-runs/") => Id("operation_run"),
        "id" if route.starts_with("/extension-operation-schedules/") => Id("schedule"),
        "id" if route.starts_with("/blueprint-connector-jobs/") => Id("connector_job"),
        "id" if route.starts_with("/saved-views/") => Id("saved_view"),
        "id" if route.starts_with("/view-state-links/") => Id("view_state_link"),
        "id" if route.starts_with("/contexts/id/") => Id("context"),
        "extension_id" => Shared(EXTENSION),
        "contribution_id" => Shared("panel"),
        "connection" => Shared("shop"),
        "endpoint" => Shared("orders"),
        "host_permission_id" => Shared("api"),
        "export_id" => Shared("feed"),
        "grant_kind" => Shared("capability"),
        "grant_id" => Shared("attricat.read"),
        "name" => Shared("api_key"),
        "kind" => Shared("thumbnail"),
        "version" => Shared("1"),
        "scope_type" => Shared("record"),
        "attribute_code" if route.contains("/file-") => Shared("photos"),
        "attribute_code" => Shared("number"),
        "code" if route.starts_with("/contexts/") => Shared("market"),
        "code" => Shared("isolated"),
        _ => return None,
    })
}

/// Every `(route, method)` of `routes.rs`.
fn member_routes() -> Vec<(&'static str, Method)> {
    let mut routes = Vec::new();
    for call in ROUTES.split(".route(").skip(1) {
        let (path, handlers) = call
            .trim_start()
            .strip_prefix('"')
            .and_then(|rest| rest.split_once('"'))
            .expect("a route registers a literal path");
        let mut depth = 1;
        let end = handlers
            .find(|ch| {
                depth += i32::from(ch == '(') - i32::from(ch == ')');
                depth == 0
            })
            .unwrap_or(handlers.len());
        let handlers = &handlers[..end];
        for (name, method) in [
            ("get(", Method::GET),
            ("post(", Method::POST),
            ("put(", Method::PUT),
            ("patch(", Method::PATCH),
            ("delete(", Method::DELETE),
        ] {
            let called = handlers.match_indices(name).any(|(index, _)| {
                !handlers[..index].ends_with(|ch: char| ch.is_alphanumeric() || ch == '_')
            });
            if called {
                routes.push((path, method));
            }
        }
    }
    assert!(routes.len() > 300, "found only {} routes", routes.len());
    routes
}

fn params(route: &str) -> impl Iterator<Item = &str> {
    route
        .split('/')
        .filter_map(|part| part.strip_prefix('{')?.strip_suffix('}'))
}

fn exempt(route: &str) -> bool {
    EXEMPT.iter().any(|(path, _)| *path == route)
}

#[test]
fn every_route_parameter_has_a_fixture() {
    let routes = member_routes();
    let missing: BTreeSet<_> = routes
        .iter()
        .filter(|(route, _)| !exempt(route))
        .flat_map(|(route, _)| params(route).map(move |name| (*route, name)))
        .filter(|(route, name)| param(route, name).is_none())
        .collect();
    assert!(
        missing.is_empty(),
        "say in `param` what these name, so the isolation sweep covers them: {missing:?}"
    );
    for (route, _) in EXEMPT {
        assert!(
            routes.iter().any(|(path, _)| path == route),
            "{route} is exempt but not registered"
        );
    }
}

/// One workspace's data, by the key [`param`] uses.
pub(crate) struct Seed {
    pub(crate) ids: BTreeMap<&'static str, Uuid>,
}

impl Seed {
    pub(crate) fn id(&self, key: &str) -> Uuid {
        self.ids[key]
    }
}

pub(crate) fn client(workspace: Uuid) -> Client {
    let mut headers = HeaderMap::new();
    headers.insert(
        "x-attricat-user-id",
        HeaderValue::from_static(BOOTSTRAP_OWNER_ID),
    );
    headers.insert(
        "x-attricat-workspace-id",
        workspace.to_string().parse().unwrap(),
    );
    // The sweeps compare what each route answers, so a redirect is an answer
    // too. Following one would leave the test server: the extension OAuth
    // callback redirects to the return URL another test may have configured,
    // and that setting is process-wide.
    Client::builder()
        .default_headers(headers)
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap()
}

/// A second workspace owned by the bootstrap owner.
pub(crate) async fn second_workspace(pool: &PgPool) -> Uuid {
    let workspace = Uuid::new_v4();
    let membership = Uuid::new_v4();
    sqlx::query("INSERT INTO workspaces (id, slug, name, login_identifier) VALUES ($1, 'isolation-other', 'Other', 'isolation-other.example')")
        .bind(workspace)
        .execute(pool)
        .await
        .unwrap();
    AttricatRepository::system(pool.clone())
        .initialize_workspace(workspace)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO workspace_memberships (id, workspace_id, user_id) VALUES ($1, $2, $3)",
    )
    .bind(membership)
    .bind(workspace)
    .bind(BOOTSTRAP_OWNER_ID.parse::<Uuid>().unwrap())
    .execute(pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO role_grants (id, workspace_id, membership_id, role_id, scope_type, scope_target_id) VALUES ($1, $2, $3, $4, 'workspace', $2)")
        .bind(Uuid::new_v4())
        .bind(workspace)
        .bind(membership)
        .bind(OWNER_ROLE_ID)
        .execute(pool)
        .await
        .unwrap();
    workspace
}

const BLUEPRINT: &str = r#"
format_version: 1
code: isolated
name: Isolated
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [title]
attributes:
  - code: title
    value_type: string
  - code: number
    value_type: string
    generated: {format: 'NO-{n:04}'}
  - code: parent
    value_type: relationship
    target_blueprint: isolated
    cardinality: one
  - code: photos
    value_type: file
    cardinality: many
"#;

const RULE: &str = r#"
format_version: 1
code: title_required
name: Title is required
severity: warning
triggers:
  - type: manual
predicate:
  type: required
  attribute_code: title
"#;

const WORKFLOW: &str = r#"
format_version: 2
code: tag_records
name: Tag records
triggers:
  - type: manual
actions:
  - type: system_tags_add
    tags: [seen]
"#;

const REUSABLE_ATTRIBUTE: &str = "code: weight\nname: Weight\nvalue_type: number\n";

/// Fills `workspace` with one of everything a route can name. Free text holds
/// `marker`, so a response that shows it names the workspace it came from.
pub(crate) async fn seed(
    pool: &PgPool,
    base: &str,
    store: &Arc<FakeObjectStore>,
    workspace: Uuid,
    marker: &str,
) -> Seed {
    let client = client(workspace);
    let owner: Uuid = BOOTSTRAP_OWNER_ID.parse().unwrap();
    let mut ids = BTreeMap::new();
    let id_of = |body: &Value| -> Uuid {
        body["id"]
            .as_str()
            .unwrap_or_else(|| panic!("no id in {body}"))
            .parse()
            .unwrap()
    };
    let post = async |path: &str, body: Value| -> Value {
        expect_success(
            client
                .post(format!("{base}{path}"))
                .json(&body)
                .send()
                .await
                .unwrap(),
        )
        .await
    };

    let published = create_blueprint(&client, base, BLUEPRINT).await;
    let blueprint: Uuid = published["blueprint"]["id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    ids.insert("blueprint", blueprint);
    let record =
        create_record_with(&client, base, "isolated", json!([scalar("title", marker)])).await;
    let record = record_uuid(&record);
    ids.insert("record", record);
    let target = create_record_with(
        &client,
        base,
        "isolated",
        json!([scalar("title", format!("{marker} target"))]),
    )
    .await;
    let target = record_uuid(&target);
    ids.insert("target", target);
    post(
        &format!("/records/{record}/values"),
        json!({"values": [{"kind": "relationship", "attribute_code": "parent", "target_record_id": target}]}),
    )
    .await;
    for title in [format!("{marker} second"), format!("{marker} third")] {
        post(
            &format!("/records/{record}/values"),
            json!({"values": [scalar("title", title)]}),
        )
        .await;
    }
    ids.insert(
        "history",
        sqlx::query_scalar("SELECT id FROM attribute_value_history WHERE record_id = $1 LIMIT 1")
            .bind(record)
            .fetch_one(pool)
            .await
            .unwrap(),
    );
    post(
        &format!("/v1/records/{record}/comments"),
        json!({"body": marker}),
    )
    .await;
    ids.insert(
        "comment",
        sqlx::query_scalar("SELECT id FROM record_comments WHERE record_id = $1")
            .bind(record)
            .fetch_one(pool)
            .await
            .unwrap(),
    );
    let context = post(
        "/contexts",
        json!({"code": "market", "data": {"note": marker}}),
    )
    .await;
    let context = id_of(&context);
    ids.insert("context", context);

    let definition = post(
        "/reusable-attributes",
        json!({"definition": REUSABLE_ATTRIBUTE}),
    )
    .await;
    let revision = id_of(&definition);
    ids.insert("reusable_revision", revision);
    ids.insert(
        "reusable_definition",
        definition["definition_id"]
            .as_str()
            .unwrap()
            .parse()
            .unwrap(),
    );
    post(
        &format!("/reusable-attribute-revisions/{revision}/publish"),
        json!({}),
    )
    .await;
    // Publishing needs a revision that is still a draft.
    let definition_id = definition["definition_id"].as_str().unwrap();
    let draft = post(
        &format!("/reusable-attributes/{definition_id}/versions"),
        json!({"definition": REUSABLE_ATTRIBUTE}),
    )
    .await;
    ids.insert("reusable_draft", id_of(&draft));
    let qualified = format!("{}:weight", definition["namespace"].as_str().unwrap());
    let group = post(
        "/reusable-attribute-groups",
        json!({"code": "specs", "name": marker, "reusable_attribute_codes": [qualified]}),
    )
    .await;
    ids.insert("reusable_group", id_of(&group));

    let state = json!({"blueprint": "isolated", "query": marker});
    let view = post(
        "/saved-views",
        json!({"kind": "explorer_search", "name": marker, "visibility": "workspace", "state": state}),
    )
    .await;
    ids.insert("saved_view", id_of(&view));
    let link = post(
        "/view-state-links",
        json!({"kind": "explorer_search", "state": state}),
    )
    .await;
    ids.insert("view_state_link", id_of(&link));

    let rule = post(
        "/rules",
        json!({"blueprint_id": blueprint, "context_id": null, "definition": RULE}),
    )
    .await;
    let rule = id_of(&rule);
    ids.insert("rule", rule);
    let workflow = post("/workflows", json!({"definition": WORKFLOW})).await;
    let workflow = id_of(&workflow);
    ids.insert("workflow", workflow);

    // A member who belongs to this workspace only.
    let (user, member, grant) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
    sqlx::query("INSERT INTO users (id, email, display_name) VALUES ($1, $2, $3)")
        .bind(user)
        .bind(format!("{marker}@example.test"))
        .bind(marker)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO workspace_memberships (id, workspace_id, user_id) VALUES ($1, $2, $3)",
    )
    .bind(member)
    .bind(workspace)
    .bind(user)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO role_grants (id, workspace_id, membership_id, role_id, scope_type, scope_target_id) VALUES ($1, $2, $3, $4, 'workspace', $2)")
        .bind(grant)
        .bind(workspace)
        .bind(member)
        .bind(VIEWER_ROLE_ID)
        .execute(pool)
        .await
        .unwrap();
    ids.extend([("user", user), ("member", member), ("grant", grant)]);
    let team = post(
        "/workspace/teams",
        json!({"code": "quality", "name": marker, "member_user_ids": [user]}),
    )
    .await;
    ids.insert("team", id_of(&team));
    let role = post(
        "/workspace/roles",
        json!({"code": "packer", "permissions": ["records.read"]}),
    )
    .await;
    ids.insert("role", id_of(&role));
    let invitation = post(
        "/workspace/invitations",
        json!({
            "email": format!("invited-{marker}@example.test"),
            "role_id": VIEWER_ROLE_ID,
            "scope_type": "workspace",
            "scope_target_id": workspace,
            "expires_at": chrono::Utc::now() + chrono::Duration::hours(1),
        }),
    )
    .await;
    ids.insert("invitation", id_of(&invitation));
    let token = post(
        "/personal-access-tokens",
        json!({"label": marker, "permissions": ["records.read"]}),
    )
    .await;
    ids.insert("token", id_of(&token));

    let repository = AttricatRepository::system(pool.clone()).for_workspace(workspace);
    let release = install_extension(
        &repository,
        store.clone(),
        EXTENSION,
        &extension_archive(),
        &["storage.extension", "client.record_tab"],
    )
    .await;
    ids.insert("release", release);
    ids.insert("workspace", workspace);

    // State only background work or an outside service creates.
    let fresh = [
        "conversation",
        "agent_run",
        "tool_call",
        "registry_source",
        "operation_run",
        "pending_run",
        "failed_run",
        "interactive_run",
        "artifact",
        "interactive_artifact",
        "migration_batch",
        "schedule",
        "connector_job",
        "presentation_asset",
        "plan",
        "application",
        "check_run",
        "solution_pack_install",
        "notification",
        "consumer",
        "finding",
        "finding_two",
        "rule_run",
        "failed_rule_run",
        "workflow_run",
        "file",
        "staged_file",
        "staged_file_two",
        "file_value",
        "hold",
        "record_import",
        "workspace_export",
    ];
    ids.extend(fresh.map(|key| (key, Uuid::new_v4())));
    let event: Uuid =
        sqlx::query_scalar("SELECT id FROM domain_events WHERE workspace_id = $1 LIMIT 1")
            .bind(workspace)
            .fetch_one(pool)
            .await
            .unwrap();
    ids.insert("event", event);
    let seed = Seed { ids };
    let object = marker.as_bytes().to_vec();
    let object_key = format!("isolation/{workspace}");
    for name in [
        "artifact",
        "interactive_artifact",
        "presentation_asset",
        "file",
        "variant",
        "export",
    ] {
        store
            .put(
                &format!("{object_key}/{name}"),
                StoredObject {
                    bytes: object.clone().into(),
                    content_type: None,
                },
            )
            .await
            .unwrap();
    }
    let object_sha = hex::encode(Sha256::digest(&object));
    // `$1` is the workspace, `$2` the owner and `$3` the marker; `{key}`
    // stands for a seeded ID.
    for statement in [
        "INSERT INTO conversations (id, workspace_id, title, record_id, context_id) VALUES ('{conversation}', $1, $3, '{record}', '{context}')",
        "INSERT INTO agent_runs (id, workspace_id, conversation_id, origin, status, provider_base_url, model, initiated_by_user_id, authority_recorded) VALUES ('{agent_run}', $1, '{conversation}', 'interactive', 'awaiting_approval', 'http://example.test', 'test', $2, true)",
        "INSERT INTO agent_tool_calls (id, run_id, sequence, tool_name, arguments, state) VALUES ('{tool_call}', '{agent_run}', 0, 'delete_record', jsonb_build_object('record_id', '{record}', 'note', $3::text), 'pending_approval')",
        "INSERT INTO agent_usage_events (id, workspace_id, usage_month, kind, purpose, user_id, conversation_id, run_id, model, outcome, input_tokens) VALUES (gen_random_uuid(), $1, date_trunc('month', now() AT TIME ZONE 'UTC')::date, 'model_call', 'agent_run', '{user}', '{conversation}', '{agent_run}', $3, 'succeeded', 10)",
        "INSERT INTO agent_usage_months (workspace_id, usage_month, user_id, model, runs, model_calls, input_tokens) VALUES ($1, date_trunc('month', now() AT TIME ZONE 'UTC')::date, '{user}', $3, 1, 1, 10)",
        "INSERT INTO extension_registry_sources (id, workspace_id, kind, owner, repository) VALUES ('{registry_source}', $1, 'github_repository', 'acme', 'example')",
        "INSERT INTO extension_operation_runs (id, workspace_id, extension_id, installed_release_id, abi_version, operation_id, idempotency_key, status, last_error_message) VALUES ('{operation_run}', $1, 'acme.isolation', '{release}', '1.6.0', 'import', 'operation_run', 'completed', $3)",
        "INSERT INTO extension_operation_runs (id, workspace_id, extension_id, installed_release_id, abi_version, operation_id, idempotency_key, status, last_error_message) VALUES ('{pending_run}', $1, 'acme.isolation', '{release}', '1.6.0', 'import', 'pending_run', 'pending', $3)",
        "INSERT INTO extension_operation_runs (id, workspace_id, extension_id, installed_release_id, abi_version, operation_id, idempotency_key, status, last_error_message) VALUES ('{failed_run}', $1, 'acme.isolation', '{release}', '1.6.0', 'import', 'failed_run', 'dead_letter', $3)",
        "INSERT INTO extension_operation_runs (id, workspace_id, extension_id, installed_release_id, abi_version, operation_id, idempotency_key, status, last_error_message, invocation, actor_user_id, contribution_id, selection_blueprint_id, selection_blueprint_version, request_digest) VALUES ('{interactive_run}', $1, 'acme.isolation', '{release}', '1.6.0', 'import', 'interactive', 'completed', $3, 'interactive', $2, 'panel', '{blueprint}', 1, repeat('e', 64))",
        "INSERT INTO extension_operation_artifacts (id, workspace_id, extension_id, installed_release_id, operation_run_id, direction, state, content_length, media_type, checksum_sha256, object_key, completed_at) VALUES ('{artifact}', $1, 'acme.isolation', '{release}', '{operation_run}', 'output', 'completed', {object_size}, 'application/pdf', '{object_sha}', '{object_key}/artifact', clock_timestamp())",
        "INSERT INTO extension_operation_artifacts (id, workspace_id, extension_id, installed_release_id, operation_run_id, direction, state, content_length, media_type, checksum_sha256, object_key, completed_at) VALUES ('{interactive_artifact}', $1, 'acme.isolation', '{release}', '{interactive_run}', 'output', 'completed', {object_size}, 'application/pdf', '{object_sha}', '{object_key}/interactive_artifact', clock_timestamp())",
        "INSERT INTO extension_operation_http_deliveries (id, workspace_id, operation_run_id, delivery_key, artifact_id, destination_digest) VALUES (gen_random_uuid(), $1, '{operation_run}', $3, '{artifact}', repeat('f', 64))",
        "INSERT INTO extension_annotation_namespaces (workspace_id, extension_id) VALUES ($1, 'acme.isolation')",
        "INSERT INTO blueprint_migration_batches (id, workspace_id, blueprint_id, target_version, status) VALUES ('{migration_batch}', $1, '{blueprint}', 1, 'completed')",
        "INSERT INTO extension_operation_schedules (id, workspace_id, extension_id, installed_release_id, operation_id, input, configuration_snapshot, interval_seconds, next_at) VALUES ('{schedule}', $1, 'acme.isolation', '{release}', 'import', '{}', '{}', 3600, now() + interval '1 hour')",
        "INSERT INTO blueprint_connector_jobs (id, workspace_id, blueprint_id, code, direction, extension_id, operation_id) VALUES ('{connector_job}', $1, '{blueprint}', 'feed', 'export', 'acme.isolation', 'inspect')",
        "INSERT INTO extension_webhook_endpoints (id, workspace_id, extension_id, webhook, endpoint, token_sha256) VALUES (gen_random_uuid(), $1, 'acme.isolation', 'orders', 'orders', sha256($3::text::bytea))",
        "INSERT INTO presentation_assets (id, workspace_id, purpose, media_type, byte_size, sha256, width, height, object_key) VALUES ('{presentation_asset}', $1, 'logo', 'image/png', {object_size}, '{object_sha}', 1, 1, '{object_key}/presentation_asset')",
        "INSERT INTO solution_pack_plans (id, workspace_id, source_kind, source_metadata, archive_sha256, manifest_version, pack_id, pack_name, pack_version, pack_description, host_api, prefix, blueprint_publication, ready, expires_at) VALUES ('{plan}', $1, 'local_archive', '{}', repeat('0', 64), 1, 'acme.pack', $3, '1.0.0', 'Pack', '^1.0', 'pack', 'draft', false, now() + interval '1 hour')",
        "INSERT INTO solution_pack_applications (id, workspace_id, plan_id, request_id, correlation_id, source_kind, source_metadata, archive_sha256, pack_id, pack_version, blueprint_publication, state, mapping_snapshot) VALUES ('{application}', $1, '{plan}', gen_random_uuid(), gen_random_uuid(), 'local_archive', '{\"side_loaded\": true}', repeat('0', 64), 'acme.pack', '1.0.0', 'draft', 'running', '[]')",
        "INSERT INTO solution_pack_check_runs (id, workspace_id, application_id, request_id, correlation_id, trigger, total_count, passed_count, failed_count, started_at, completed_at) VALUES ('{check_run}', $1, '{application}', gen_random_uuid(), gen_random_uuid(), 'manual', 0, 0, 0, now(), now())",
        "INSERT INTO solution_pack_installs (id, workspace_id, actor_user_id, request_id, correlation_id, state, include_sample_data) VALUES ('{solution_pack_install}', $1, $2, gen_random_uuid(), gen_random_uuid(), 'review', false)",
        "INSERT INTO user_notifications (id, workspace_id, recipient_user_id, kind, title) VALUES ('{notification}', $1, $2, 'test.kind', $3)",
        "INSERT INTO event_consumers (id, workspace_id, name, watermark) VALUES ('{consumer}', $1, 'isolation.test', 0)",
        "INSERT INTO event_deliveries (consumer_id, event_id, status, attempts, last_error, failed_at) VALUES ('{consumer}', '{event}', 'dead_letter', 5, $3, clock_timestamp())",
        "INSERT INTO rule_runs (id, workspace_id, rule_id, rule_version, definition_hash, source, status, idempotency_key, scope_record_id) SELECT '{rule_run}', $1, id, version, definition_hash, 'manual', 'completed', 'isolation', '{record}' FROM rules WHERE id = '{rule}'",
        "INSERT INTO rule_runs (id, workspace_id, rule_id, rule_version, definition_hash, source, status, idempotency_key, dry_run) SELECT '{failed_rule_run}', $1, id, version, definition_hash, 'manual', 'dead_letter', 'isolation-failed', true FROM rules WHERE id = '{rule}'",
        "INSERT INTO rule_findings (id, workspace_id, rule_id, rule_version, record_id, evaluation_key, severity, message) VALUES ('{finding}', $1, '{rule}', 1, '{record}', 'isolation', 'warning', $3)",
        "INSERT INTO rule_findings (id, workspace_id, rule_id, rule_version, record_id, evaluation_key, severity, message) VALUES ('{finding_two}', $1, '{rule}', 1, '{record}', 'isolation-two', 'warning', $3)",
        "INSERT INTO workflow_runs (id, workspace_id, workflow_id, workflow_version, trigger_event, compiled_plan, status, failed_at) SELECT '{workflow_run}', $1, id, version, jsonb_build_object('note', $3::text), compiled_plan, 'dead_letter', now() FROM workflows WHERE id = '{workflow}'",
        "INSERT INTO tasks (id, workspace_id, kind, subject_id, generation, envelope_version, max_failures, status, failed_at) SELECT gen_random_uuid(), $1, kind, subject::uuid, 0, 1, 3, 'dead_letter', now() FROM (VALUES ('extension_operation_run.v1', '{failed_run}'), ('rule_run.v1', '{failed_rule_run}'), ('workflow_run.v1', '{workflow_run}')) failed (kind, subject)",
        "INSERT INTO files (id, workspace_id, original_filename, display_filename, mime_type, byte_size, sha256, original_key, status) VALUES ('{file}', $1, $3, $3, 'image/png', {object_size}, '{object_sha}', '{object_key}/file', 'ready')",
        "INSERT INTO files (id, workspace_id, original_filename, display_filename, mime_type, byte_size, sha256, original_key, status, purpose, attachment_expires_at, staged_upload_user_id, staged_upload_blueprint_id, staged_upload_attribute_code, staged_upload_context_id) SELECT staged::uuid, $1, $3, $3, 'image/png', {object_size}, '{object_sha}', '{object_key}/file', 'ready', 'attachment', now() + interval '1 hour', $2, '{blueprint}', 'photos', c.id FROM attribute_contexts c, (VALUES ('{staged_file}'), ('{staged_file_two}')) s (staged) WHERE c.workspace_id = $1 AND c.code = 'default'",
        "INSERT INTO file_variants (id, workspace_id, file_id, kind, mime_type, byte_size, object_key, sha256) VALUES (gen_random_uuid(), $1, '{file}', 'thumbnail', 'image/webp', {object_size}, '{object_key}/variant', '{object_sha}')",
        "INSERT INTO file_retention_holds (id, workspace_id, file_id, source, reason, held_until) VALUES ('{hold}', $1, '{file}', 'explicit', $3, now() + interval '1 day')",
        "INSERT INTO attribute_values (id, workspace_id, record_id, attribute_id, context_id) SELECT '{file_value}', $1, '{record}', a.id, c.id FROM attributes a JOIN attribute_contexts c ON c.workspace_id = $1 AND c.code = 'default' WHERE a.blueprint_id = '{blueprint}' AND a.code = 'photos'",
        "INSERT INTO attribute_file_references (attribute_value_id, workspace_id, file_id, position) VALUES ('{file_value}', $1, '{file}', 0)",
        "INSERT INTO record_imports (id, workspace_id, blueprint_id, blueprint_code, created_by, file_name, content, separator, columns, row_count, status, suggested_mapping) VALUES ('{record_import}', $1, '{blueprint}', 'isolated', $2, $3, 'title' || chr(10) || $3, ',', '[{\"column\": 0, \"header\": \"title\", \"samples\": []}]', 1, 'uploaded', '{\"columns\": [{\"column\": 0, \"attribute_code\": \"title\"}]}')",
        "INSERT INTO workspace_exports (id, workspace_id, status, requested_by, requested_by_user_id, object_key, part_bytes, byte_size, completed_at, expires_at) VALUES ('{workspace_export}', $1, 'ready', 'member', $2, '{object_key}/export', 5242880, {object_size}, now(), now() + interval '1 day')",
    ] {
        let mut sql = statement
            .replace("{object_key}", &object_key)
            .replace("{object_sha}", &object_sha)
            .replace("{object_size}", &object.len().to_string());
        for (key, id) in &seed.ids {
            sql = sql.replace(&format!("{{{key}}}"), &id.to_string());
        }
        // Every statement binds the same three, so each must mention them.
        let sql = format!("WITH seeded AS ({sql} RETURNING 1) SELECT $1::uuid, $2::uuid, $3::text");
        sqlx::query(AssertSqlSafe(sql))
            .bind(workspace)
            .bind(owner)
            .bind(marker)
            .execute(pool)
            .await
            .unwrap_or_else(|error| panic!("{error}: {statement}"));
    }
    seed
}

/// A client-only extension with a record tab that keeps stored state.
fn extension_archive() -> Vec<u8> {
    let manifest = json!({
        "manifest_version": 1,
        "name": "Isolation",
        "version": "1.0.0",
        "description": "Workspace isolation test",
        "icons": {"48": "icon.png"},
        "attricat": {"id": EXTENSION, "host_api": "^1.0"},
        "permissions": ["storage.extension"],
        "optional_permissions": ["client.record_tab"],
        "configuration": {"version": 1, "schema": {"type": "object", "additionalProperties": false}},
        "artifacts": [{"id": "client", "kind": "client_frame", "path": "client.js"}],
        "ui": [{"id": "panel", "version": 1, "kind": "tab", "artifact": "client", "outlet": "record_tab", "view": "detail", "title": "Panel"}],
    });
    tar_zst(&[
        ("manifest.json", &serde_json::to_vec(&manifest).unwrap()),
        ("client.js", b"export {}"),
    ])
}

enum Body {
    Empty,
    Json(Value),
    File,
}

/// A body `route` accepts, naming only the caller's `own` rows.
fn body(method: &Method, route: &str, own: &Seed) -> Body {
    if route.ends_with("uploads") {
        return Body::File;
    }
    let key = "isolation-sweep";
    Body::Json(match (method.as_str(), route) {
        ("PATCH", "/agent/conversations/{conversation_id}") => json!({"title": "Renamed"}),
        ("PUT", "/agent/conversations/{conversation_id}/auto-approval") => json!({"enabled": true}),
        ("POST", "/agent/conversations/{conversation_id}/messages") => json!({"content": "Hello"}),
        (
            "POST",
            "/blueprint-connector-jobs/{id}/run" | "/blueprint-connector-jobs/{id}/resync",
        ) => {
            json!({"idempotency_key": key})
        }
        ("PATCH", "/extension-operation-schedules/{id}") => {
            json!({"enabled": false, "interval_seconds": 7200})
        }
        ("PUT", "/publication-channels/{context_id}") => json!({"enabled": true}),
        ("PATCH", "/notifications/{notification_id}") => json!({"read": true}),
        ("PUT", "/saved-views/{id}") => json!({
            "kind": "explorer_search", "name": "Renamed", "visibility": "workspace",
            "state": {"blueprint": "isolated", "query": "renamed"},
        }),
        ("PUT", "/workspace/roles/{role_id}") => {
            json!({"code": "packer", "permissions": ["records.read"]})
        }
        ("POST", "/workspace/roles/{role_id}/duplicate") => json!({"code": "packer_copy"}),
        ("POST", "/workspace/roles/{role_id}/retire") => json!({"replacement_role_id": null}),
        ("PATCH", "/workspace/teams/{team_id}") => json!({"name": "Renamed"}),
        ("PUT", "/workspace/members/{member_id}") => json!({"state": "active"}),
        ("POST", "/workspace/members/{member_id}/grants") => json!({
            "role_id": VIEWER_ROLE_ID, "scope_type": "record", "scope_target_id": own.id("record"),
        }),
        ("PUT", "/rules/{rule_id}") => json!({"definition": RULE}),
        ("POST", "/rules/{rule_id}/run-now") => {
            json!({"record_id": null, "dry_run": true, "idempotency_key": key})
        }
        ("POST", "/workflows/{workflow_id}/versions") => json!({"definition": WORKFLOW}),
        ("POST", "/workflows/{workflow_id}/run-now") => {
            json!({"record_id": own.id("record"), "idempotency_key": key})
        }
        ("POST", "/reusable-attributes/{definition_id}/versions")
        | ("POST", "/reusable-attributes/{definition_id}/versions/validate") => {
            json!({"definition": REUSABLE_ATTRIBUTE})
        }
        ("PATCH", "/reusable-attribute-groups/{group_id}") => json!({"name": "Renamed"}),
        ("POST", "/blueprints/{blueprint_id}/versions")
        | ("POST", "/blueprints/{blueprint_id}/versions/validate") => {
            json!({"definition": BLUEPRINT})
        }
        ("POST", "/blueprints/{blueprint_id}/versions/{version}/record-publications")
        | (
            "POST",
            "/v1/records/{record_id}/publications"
            | "/v1/records/{record_id}/publications/unpublish",
        ) => json!({"context_id": own.id("context")}),
        ("POST", "/blueprints/{blueprint_id}/sequences/{attribute_code}/advance") => {
            json!({"next_value": 5000})
        }
        ("PUT", "/contexts/id/{id}") => json!({"parent_id": own.id("default_context"), "data": {}}),
        ("POST", "/v1/records/{record_id}/reusable-attributes") => {
            json!({"reusable_attribute_revision_id": own.id("reusable_revision")})
        }
        ("PUT", "/v1/records/{record_id}") | ("POST", "/records/{record_id}/values") => {
            json!({"values": [scalar("title", "Changed")]})
        }
        ("POST", "/v1/records/{record_id}/incoming-relationships") => {
            json!({
                "relationships": [{"source_blueprint": "isolated", "field": "parent"}],
                "page": {"size": 10},
            })
        }
        ("POST", "/v1/records/{record_id}/blueprint-migration") => {
            json!({"migration_id": Uuid::new_v4(), "expected_target_version": 1})
        }
        ("PUT", "/records/{record_id}/file-attributes/{attribute_code}/references") => {
            json!({"context_id": null, "expected_file_ids": [own.id("file")], "file_ids": [own.id("file")]})
        }
        ("POST", "/v1/records/{record_id}/status-unlock") => json!({
            "attribute_code": "title", "context_id": null, "to": "draft",
            "expected_updated_at": chrono::Utc::now(),
        }),
        ("POST", "/solution-packs/applications/{application_id}/undo") => {
            json!({"fingerprint": "isolation"})
        }
        ("POST", "/files/{file_id}/retention-holds") => json!({"days": 5, "reason": "Audit"}),
        ("POST", "/v1/records/{record_id}/comments") => json!({"body": "Hello"}),
        ("POST", "/v1/record-imports/{import_id}/preview") => json!({
            "mapping": {"columns": [{"column": 0, "attribute_code": "title"}]},
        }),
        ("PATCH", "/v1/records/{record_id}/comments/{comment_id}") => {
            json!({"body": "Edited", "revision": 1})
        }
        (
            "POST",
            "/records/{record_id}/relationships/replace"
            | "/records/{record_id}/relationships/remove",
        ) => json!({"relationships": []}),
        ("POST", "/extensions/{extension_id}/annotation-namespace/records/{record_id}") => {
            json!({"add_tags": ["seen"]})
        }
        ("POST", "/extensions/{extension_id}/{contribution_id}/storage/{release_id}") => {
            json!({"operation": "list"})
        }
        _ => return Body::Empty,
    })
}

async fn send(
    client: &Client,
    base: &str,
    method: &Method,
    path: &str,
    body: Body,
) -> (StatusCode, String) {
    let request = client.request(method.clone(), format!("{base}{path}"));
    let request = match body {
        _ if method == Method::GET || method == Method::DELETE => request,
        Body::Empty => request,
        Body::Json(body) => request.json(&body),
        Body::File => request.multipart(
            reqwest::multipart::Form::new().part(
                "files",
                reqwest::multipart::Part::bytes(b"hello".to_vec())
                    .file_name("note.txt")
                    .mime_str("text/plain")
                    .unwrap(),
            ),
        ),
    };
    let response = request.send().await.unwrap();
    let status = response.status();
    // An event stream stays open; its status is all that matters here.
    let streams = response
        .headers()
        .get("content-type")
        .is_some_and(|value| value.as_bytes().starts_with(b"text/event-stream"));
    let text = if streams {
        String::new()
    } else {
        response.text().await.unwrap_or_default()
    };
    (status, text)
}

/// The query string `route` requires.
fn query(method: &Method, route: &str, own: &Seed) -> String {
    match route {
        "/records/{record_id}/resolved-preview" => {
            format!("?context_id={}", own.id("default_context"))
        }
        "/records/{record_id}/hierarchy" => {
            format!("?context_id={}&field=parent", own.id("default_context"))
        }
        "/v1/records/{record_id}/comments/{comment_id}" if method == Method::DELETE => {
            "?revision=1".to_owned()
        }
        _ => String::new(),
    }
}

/// A digest of every row `workspace` owns, by table.
pub(crate) async fn fingerprint(
    pool: &PgPool,
    workspace: Uuid,
) -> BTreeMap<String, Option<String>> {
    let tables: Vec<String> = sqlx::query_scalar(
        "SELECT c.table_name::text FROM information_schema.columns c JOIN information_schema.tables t USING (table_schema, table_name) WHERE c.table_schema = 'public' AND c.column_name = 'workspace_id' AND t.table_type = 'BASE TABLE'",
    )
    .fetch_all(pool)
    .await
    .unwrap();
    assert!(tables.len() > 100, "found only {} tables", tables.len());
    let mut rows = BTreeMap::new();
    for table in tables {
        let digest = sqlx::query_scalar(AssertSqlSafe(format!(
            "SELECT md5(string_agg(t::text, '|' ORDER BY t::text)) FROM {table} t WHERE workspace_id = $1"
        )))
        .bind(workspace)
        .fetch_one(pool)
        .await
        .unwrap();
        rows.insert(table, digest);
    }
    rows
}

/// `route` with its parameters filled in, taking the ID parameters whose
/// position is set in `foreign` from the other workspace.
fn fill(route: &str, own: &Seed, other: &Seed, foreign: u32) -> String {
    let mut position = 0;
    route
        .split('/')
        .map(|part| {
            let Some(name) = part
                .strip_prefix('{')
                .and_then(|rest| rest.strip_suffix('}'))
            else {
                return part.to_owned();
            };
            match param(route, name).expect("classified parameter") {
                Param::Shared(value) => value.to_owned(),
                Param::Id(key) => {
                    let seed = if foreign & (1 << position) != 0 {
                        other
                    } else {
                        own
                    };
                    position += 1;
                    seed.id(key).to_string()
                }
            }
        })
        .collect::<Vec<_>>()
        .join("/")
}

fn id_params(route: &str) -> u32 {
    params(route)
        .filter(|name| matches!(param(route, name), Some(Param::Id(_))))
        .count() as u32
}

/// Routes whose answer to the caller's own ID cannot differ from that to an
/// unknown one with this seed, with the reason.
const SAME_FOR_OWN: &[(&str, &str)] = &[(
    "/v1/records/{record_id}/export-status",
    "empty until an extension with the export capability has run",
)];

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn no_route_reaches_another_workspace_by_id(pool: PgPool) {
    let store = Arc::new(FakeObjectStore::available());
    let (base, server) = start_server_with_object_store(pool.clone(), store.clone()).await;
    let workspace = bootstrap_workspace_id();
    let other_workspace = second_workspace(&pool).await;
    let mut own = seed(&pool, &base, &store, workspace, OWN_MARKER).await;
    let other = seed(&pool, &base, &store, other_workspace, FOREIGN_MARKER).await;
    let unknown = Seed {
        ids: other.ids.keys().map(|key| (*key, Uuid::new_v4())).collect(),
    };
    own.ids
        .insert("default_context", DEFAULT_CONTEXT_ID.parse().unwrap());
    let client = client(workspace);
    let before = fingerprint(&pool, other_workspace).await;

    let mut routes: Vec<_> = member_routes()
        .into_iter()
        .filter(|(route, _)| !exempt(route) && id_params(route) > 0)
        .collect();
    // The caller's own requests below change its workspace. Reads come first
    // and deletions late, so requests still find their targets, and giving up
    // ownership comes last.
    routes.sort_by_key(|(route, method)| {
        (
            route.ends_with("/transfer-ownership"),
            method == Method::DELETE,
            method != Method::GET,
        )
    });

    let mut failures = Vec::new();
    let mut refusals = BTreeMap::new();
    for (route, method) in &routes {
        // Every mix with at least one foreign ID: a foreign parent, and a
        // foreign child below the caller's own parent.
        for foreign in 1..(1 << id_params(route)) {
            let mut answers = Vec::new();
            for seed in [&other, &unknown] {
                let path = fill(route, &own, seed, foreign) + &query(method, route, &own);
                let (status, mut text) =
                    send(&client, &base, method, &path, body(method, route, &own)).await;
                for id in seed.ids.values() {
                    text = text.replace(&id.to_string(), "{id}");
                }
                answers.push((status, text));
            }
            let [foreign_answer, unknown_answer] = &answers[..] else {
                unreachable!()
            };
            if foreign_answer != unknown_answer {
                failures.push(format!(
                    "{method} {route} [{foreign:b}] tells a foreign ID from an unknown one: {foreign_answer:?} / {unknown_answer:?}"
                ));
            }
            if foreign_answer.1.contains(FOREIGN_MARKER) {
                failures.push(format!(
                    "{method} {route} [{foreign:b}] leaks: {foreign_answer:?}"
                ));
            }
            refusals.insert((*route, method.to_string()), unknown_answer.clone());
        }
    }
    let after = fingerprint(&pool, other_workspace).await;
    for (table, digest) in &before {
        if after[table] != *digest {
            failures.push(format!("a request changed the other workspace's {table}"));
        }
    }

    for (route, method) in &routes {
        let path = fill(route, &own, &unknown, 0) + &query(method, route, &own);
        let answer = send(&client, &base, method, &path, body(method, route, &own)).await;
        let same = refusals[&(*route, method.to_string())] == answer;
        let excused = SAME_FOR_OWN.iter().any(|(path, _)| path == route);
        // `503` is how a found conversation answers while agents are off.
        let broken = answer.0 == StatusCode::FORBIDDEN
            || (answer.0.is_server_error() && answer.0 != StatusCode::SERVICE_UNAVAILABLE);
        if (same && !excused) || broken {
            failures.push(format!(
                "{method} {route} does not find the caller's own ID: {answer:?}"
            ));
        }
    }
    server.abort();
    assert!(
        failures.is_empty(),
        "{} problems:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

/// Reads that do not succeed with this seed, with the reason.
const UNREAD: &[(&str, &str)] = &[
    (
        "/extensions/{extension_id}/configuration-editor",
        "the test extension has no configuration editor",
    ),
    (
        "/extensions/{extension_id}/configuration-editor-artifact",
        "the test extension has no configuration editor",
    ),
    (
        "/extensions/{extension_id}/field-notes-source",
        "the test extension has no field notes",
    ),
    (
        "/public/extension-oauth/callback",
        "public: the state it carries is the authorization; `404` or, once a test has configured it, a redirect",
    ),
    ("/auth/oidc/link", "single sign-on is off in this server"),
    (
        "/auth/workspaces",
        "needs a browser session, and lists every workspace of the signed-in account by design; sign_in_steps covers it",
    ),
    (
        "/workspace/identity-provider",
        "single sign-on is off in this server",
    ),
];

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn lists_and_codes_show_only_their_own_workspace(pool: PgPool) {
    let store = Arc::new(FakeObjectStore::available());
    let (base, server) = start_server_with_object_store(pool.clone(), store.clone()).await;
    let workspace = bootstrap_workspace_id();
    let other_workspace = second_workspace(&pool).await;
    let own = seed(&pool, &base, &store, workspace, OWN_MARKER).await;
    let other = seed(&pool, &base, &store, other_workspace, FOREIGN_MARKER).await;
    // The operator's controls are per workspace too: the other workspace's
    // allowlist must not show through `/workspace/extension-allowlist`.
    AttricatRepository::system(pool.clone())
        .set_operator_workspace_controls(
            other_workspace,
            WorkspaceControls {
                extension_allowlist: Some(vec![EXTENSION.to_owned(), FOREIGN_MARKER.to_owned()]),
                agents_enabled: true,
                demo: false,
            },
        )
        .await
        .unwrap();
    let client = client(workspace);

    let mut failures = Vec::new();
    let mut shown = 0;
    let blueprint = own.id("blueprint");
    for (route, method) in member_routes() {
        if method != Method::GET || exempt(route) || id_params(route) > 0 {
            continue;
        }
        let query = match route {
            "/lexicon/export" => "?language=pl".to_owned(),
            "/records" => {
                format!(
                    "?blueprint=isolated&related_from={}&relationship=parent",
                    own.id("record")
                )
            }
            "/v1/records/reusable-attributes" | "/v1/record-import-options" => {
                "?blueprint=isolated".to_owned()
            }
            "/v1/records/form-assists" => {
                format!("?blueprint_id={blueprint}&blueprint_version=1")
            }
            _ => String::new(),
        };
        let path = fill(route, &own, &other, 0) + &query;
        let (status, text) = send(&client, &base, &method, &path, Body::Empty).await;
        if !status.is_success() && !UNREAD.iter().any(|(path, _)| *path == route) {
            failures.push(format!("{route} was not read: {status} {text}"));
        }
        shown += usize::from(text.contains(OWN_MARKER));
        let foreign_id = other
            .ids
            .iter()
            .find(|(_, id)| text.contains(&id.to_string()));
        if text.contains(FOREIGN_MARKER) || foreign_id.is_some() {
            failures.push(format!("{route} leaks {foreign_id:?}: {text}"));
        }
    }
    server.abort();
    assert!(
        failures.is_empty(),
        "{} problems:\n{}",
        failures.len(),
        failures.join("\n")
    );
    // Lists that show the caller's own seed prove that the seed is visible
    // where the other workspace's would leak.
    assert!(shown > 0, "no list shows the caller's own seed");
}

/// A request whose body or query string carries IDs. In `path`, an `$key`
/// before the `?` always names the caller's own row; every other `$key`
/// names, one at a time, the other workspace's row, an unknown one and the
/// caller's own.
struct Carried {
    method: Method,
    path: &'static str,
    body: Option<Value>,
    /// Why the caller's own IDs cannot get a different answer here.
    same_for_own: Option<&'static str>,
}

fn carried(method: Method, path: &'static str, body: Option<Value>) -> Carried {
    Carried {
        method,
        path,
        body,
        same_for_own: None,
    }
}

/// The requests to sweep, in order: the caller's own requests change its
/// workspace, so those that delete or retire come last.
fn carried_requests() -> Vec<Carried> {
    let values = json!([
        {"kind": "relationship", "attribute_code": "parent", "target_record_id": "$target"},
        {"kind": "scalar", "attribute_code": "title", "context_id": "$context", "value": "Moved"},
    ]);
    let relationships = json!({"relationships": [
        {"attribute_code": "parent", "target_record_ids": ["$target"]},
    ]});
    let key = "isolation-carried";
    vec![
        carried(
            Method::POST,
            "/v1/records",
            Some(json!({
                "blueprint": {"code": "isolated", "version": 1},
                "values": values,
                "files": [{"attribute_code": "photos", "file_ids": ["$staged_file"]}],
            })),
        ),
        carried(
            Method::POST,
            "/records/$record/values",
            Some(json!({"values": values})),
        ),
        carried(
            Method::PUT,
            "/v1/records/$record",
            Some(json!({"values": values, "relationships": relationships["relationships"]})),
        ),
        carried(
            Method::POST,
            "/records/$record/relationships/replace",
            Some(relationships.clone()),
        ),
        carried(
            Method::POST,
            "/v1/records/batch",
            Some(json!({"operations": [
                {"op": "update", "record_id": "$record", "values": values},
                {
                    "op": "create", "blueprint": {"code": "isolated"},
                    "values": values,
                    "files": [{"attribute_code": "photos", "file_ids": ["$staged_file_two"]}],
                },
            ]})),
        ),
        carried(
            Method::POST,
            "/v1/records/search",
            Some(json!({
                "blueprint": {"code": "isolated"},
                "relationship_filters": [{"field": "parent", "selected_target_ids": ["$target"]}],
            })),
        ),
        carried(
            Method::POST,
            "/v1/records/export",
            Some(json!({
                "blueprint": {"code": "isolated"},
                "relationship_filters": [{"field": "parent", "selected_target_ids": ["$target"]}],
            })),
        ),
        carried(
            Method::POST,
            "/v1/records/labels",
            Some(json!({"record_ids": ["$record"]})),
        ),
        carried(
            Method::POST,
            "/v1/records/publications",
            Some(json!({"record_ids": ["$record"]})),
        ),
        Carried {
            same_for_own: Some("the blueprint takes no default from a relationship"),
            ..carried(
                Method::POST,
                "/v1/records/default-values",
                Some(json!({
                    "blueprint_id": "$blueprint", "blueprint_version": 1,
                    "relationship": "parent", "target_record_id": "$target",
                })),
            )
        },
        carried(
            Method::POST,
            "/v1/records/facets/relationship-tree/children",
            Some(json!({
                "blueprint": {"code": "isolated"},
                "source_relationship_field": "parent", "hierarchy_field": "parent",
                "context_id": "$context", "selected_target_ids": ["$target"],
                "parent_id": "$target", "include_ids": ["$target"],
            })),
        ),
        Carried {
            same_for_own: Some("the test extension provides no field notes"),
            ..carried(
                Method::POST,
                "/records/extension-field-notes",
                Some(json!({"record_ids": ["$record"], "context_id": "$context", "locale": "pl"})),
            )
        },
        carried(
            Method::PUT,
            "/records/$record/file-attributes/photos/references",
            Some(
                json!({"context_id": null, "expected_file_ids": ["$file"], "file_ids": ["$file"]}),
            ),
        ),
        carried(
            Method::GET,
            "/records?blueprint=isolated&related_from=$record&relationship=parent",
            None,
        ),
        carried(
            Method::GET,
            "/records/$record/resolved-preview?context_id=$context",
            None,
        ),
        carried(
            Method::GET,
            "/v1/records/$record/status-transitions?context_id=$context",
            None,
        ),
        carried(
            Method::POST,
            "/v1/records/$record/reusable-attributes",
            Some(json!({"reusable_attribute_revision_id": "$reusable_revision"})),
        ),
        carried(
            Method::POST,
            "/v1/records/$record/publications",
            Some(json!({"context_id": "$context"})),
        ),
        carried(
            Method::POST,
            "/v1/records/$record/publications/unpublish",
            Some(json!({"context_id": "$context"})),
        ),
        carried(
            Method::POST,
            "/blueprints/$blueprint/versions/1/record-publications",
            Some(json!({"context_id": "$context"})),
        ),
        carried(
            Method::POST,
            "/contexts",
            Some(json!({"code": "child", "data": {}, "parent_id": "$context"})),
        ),
        carried(
            Method::GET,
            "/rule-findings?record_id=$record&rule_id=$rule&blueprint_id=$blueprint",
            None,
        ),
        carried(
            Method::GET,
            "/rule-findings/count?record_id=$record&rule_id=$rule&blueprint_id=$blueprint",
            None,
        ),
        carried(
            Method::GET,
            "/rule-runs?rule_id=$rule&record_id=$record",
            None,
        ),
        carried(Method::GET, "/workflow-runs?workflow_id=$workflow", None),
        carried(
            Method::POST,
            "/rule-findings/acknowledge",
            Some(json!({"finding_ids": ["$finding_two"]})),
        ),
        carried(
            Method::POST,
            "/rule-findings/acknowledge",
            Some(
                json!({"matching": {"record_id": "$record", "rule_id": "$rule", "blueprint_id": "$blueprint"}}),
            ),
        ),
        carried(
            Method::POST,
            "/rule-findings/recheck",
            Some(json!({"record_id": "$record", "idempotency_key": key})),
        ),
        carried(
            Method::POST,
            "/rules/$rule/run-now",
            Some(json!({"record_id": "$record", "dry_run": true, "idempotency_key": key})),
        ),
        carried(
            Method::POST,
            "/workflows/$workflow/run-now",
            Some(json!({"record_id": "$record", "idempotency_key": key})),
        ),
        carried(
            Method::POST,
            "/agent/conversations",
            Some(json!({"title": "Asked", "record_id": "$record", "context_id": "$context"})),
        ),
        carried(
            Method::GET,
            "/agent/conversations/search?record_id=$record&context_id=$context",
            None,
        ),
        carried(
            Method::GET,
            "/agent/approvals?conversation_id=$conversation",
            None,
        ),
        Carried {
            same_for_own: Some("agents are off in this server"),
            ..carried(
                Method::POST,
                "/agent/conversations/$conversation/messages",
                Some(json!({"content": "Hello", "attachment_ids": ["$file"]})),
            )
        },
        Carried {
            same_for_own: Some("the seeded agent run has no audit events"),
            ..carried(
                Method::GET,
                "/audit-events?agent_run_id=$agent_run&agent_tool_call_id=$tool_call",
                None,
            )
        },
        Carried {
            same_for_own: Some("the user never acted, and the owner both share cannot tell"),
            ..carried(Method::GET, "/audit-events?actor_user_id=$user", None)
        },
        Carried {
            same_for_own: Some("the test extension exports nothing"),
            ..carried(
                Method::GET,
                "/extensions/acme.isolation/export-status?after=$record",
                None,
            )
        },
        Carried {
            same_for_own: Some("the test extension exports nothing"),
            ..carried(
                Method::POST,
                "/extensions/acme.isolation/export-status/retry",
                Some(json!({"record_ids": ["$record"]})),
            )
        },
        Carried {
            same_for_own: Some("the test extension has no connector operation"),
            ..carried(
                Method::POST,
                "/blueprint-connector-jobs/$connector_job/resync",
                Some(json!({"idempotency_key": key, "record_ids": ["$record"]})),
            )
        },
        Carried {
            same_for_own: Some("the test extension contributes nothing scoped to a blueprint"),
            ..carried(
                Method::GET,
                "/extensions/runtime?blueprint_id=$blueprint&blueprint_version=1",
                None,
            )
        },
        Carried {
            same_for_own: Some("a cursor is compared by position, not looked up"),
            ..carried(
                Method::GET,
                "/notifications?before_time=2099-01-01T00:00:00Z&before_id=$notification",
                None,
            )
        },
        Carried {
            same_for_own: Some("a cursor is compared by position, not looked up"),
            ..carried(
                Method::GET,
                "/v1/records/$record/comments?before_time=2099-01-01T00:00:00Z&before_id=$comment",
                None,
            )
        },
        carried(
            Method::POST,
            "/workspace/teams",
            Some(json!({"code": "packing", "name": "Packing", "member_user_ids": ["$user"]})),
        ),
        carried(
            Method::PATCH,
            "/workspace/teams/$team",
            Some(json!({"member_user_ids": ["$user"]})),
        ),
        carried(
            Method::POST,
            "/workspace/invitations",
            Some(json!({
                "email": "invitee@example.test", "role_id": "$role", "scope_type": "workspace",
                "scope_target_id": "$workspace", "expires_at": "2099-01-01T00:00:00Z",
            })),
        ),
        carried(
            Method::POST,
            "/workspace/users",
            Some(json!({
                "email": "added@example.test", "role_id": "$role",
                "scope_type": "record", "scope_target_id": "$record",
                "expires_at": "2099-01-01T00:00:00Z",
            })),
        ),
        carried(
            Method::POST,
            "/workspace/members/$member/grants",
            Some(json!({"role_id": "$role", "scope_type": "record", "scope_target_id": "$record"})),
        ),
        carried(
            Method::POST,
            "/records/$record/relationships/remove",
            Some(relationships),
        ),
        carried(
            Method::POST,
            "/workspace/roles/$retiring/retire",
            Some(json!({"replacement_role_id": "$role"})),
        ),
        carried(
            Method::POST,
            "/v1/records/batch",
            Some(json!({"operations": [{"op": "delete", "record_id": "$target"}]})),
        ),
    ]
}

/// `text` with its `$key` names replaced: those before `skip_before` and the
/// own-only path part from `own`, the `foreign`th of the others from `seed`
/// and the rest from `own`. Returns the text and how many names could vary.
fn substitute(
    text: &str,
    fixed_until: usize,
    own: &Seed,
    seed: &Seed,
    foreign: usize,
) -> (String, usize) {
    let mut result = String::new();
    let mut varying = 0;
    let mut rest = text;
    let mut offset = 0;
    while let Some(at) = rest.find('$') {
        result.push_str(&rest[..at]);
        let name_len = rest[at + 1..]
            .find(|c: char| !(c.is_ascii_lowercase() || c == '_'))
            .unwrap_or(rest.len() - at - 1);
        let name = &rest[at + 1..at + 1 + name_len];
        let source = if offset + at < fixed_until {
            own
        } else {
            varying += 1;
            if varying - 1 == foreign { seed } else { own }
        };
        result.push_str(&source.id(name).to_string());
        offset += at + 1 + name_len;
        rest = &rest[at + 1 + name_len..];
    }
    result.push_str(rest);
    (result, varying)
}

/// The path and body of `request`, with the `foreign`th varying ID from
/// `seed`, and how many IDs vary.
fn carried_request(
    request: &Carried,
    own: &Seed,
    seed: &Seed,
    foreign: usize,
) -> (String, Body, usize) {
    let fixed = request.path.find('?').unwrap_or(request.path.len());
    let (path, in_path) = substitute(request.path, fixed, own, seed, foreign);
    let body = request.body.as_ref().map(|body| {
        let (text, in_body) = substitute(
            &body.to_string(),
            0,
            own,
            seed,
            foreign.wrapping_sub(in_path),
        );
        (serde_json::from_str(&text).unwrap(), in_body)
    });
    let in_body = body.as_ref().map_or(0, |(_, count)| *count);
    let body = body.map_or(Body::Empty, |(body, _)| Body::Json(body));
    (path, body, in_path + in_body)
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn no_request_carries_an_id_into_another_workspace(pool: PgPool) {
    let store = Arc::new(FakeObjectStore::available());
    let (base, server) = start_server_with_object_store(pool.clone(), store.clone()).await;
    let workspace = bootstrap_workspace_id();
    let other_workspace = second_workspace(&pool).await;
    let mut own = seed(&pool, &base, &store, workspace, OWN_MARKER).await;
    let other = seed(&pool, &base, &store, other_workspace, FOREIGN_MARKER).await;
    let unknown = Seed {
        ids: other.ids.keys().map(|key| (*key, Uuid::new_v4())).collect(),
    };
    let client = client(workspace);
    let retiring = expect_success(
        client
            .post(format!("{base}/workspace/roles"))
            .json(&json!({"code": "retiring", "permissions": ["records.read"]}))
            .send()
            .await
            .unwrap(),
    )
    .await;
    own.ids.insert(
        "retiring",
        retiring["id"].as_str().unwrap().parse().unwrap(),
    );
    let workflow = own.id("workflow");
    for (method, path, body) in [
        (
            Method::PUT,
            format!("/publication-channels/{}", own.id("context")),
            json!({"enabled": true}),
        ),
        (
            Method::POST,
            format!("/workflows/{workflow}/versions/1/publish"),
            json!({}),
        ),
        (
            Method::POST,
            format!("/workflows/{workflow}/versions/1/enable"),
            json!({}),
        ),
    ] {
        expect_success(
            client
                .request(method, format!("{base}{path}"))
                .json(&body)
                .send()
                .await
                .unwrap(),
        )
        .await;
    }
    let before = fingerprint(&pool, other_workspace).await;

    let requests = carried_requests();
    let mut failures = Vec::new();
    let mut refusals = Vec::new();
    for request in &requests {
        let (_, _, varying) = carried_request(request, &own, &own, usize::MAX);
        assert!(
            varying > 0,
            "{} {} carries no ID",
            request.method,
            request.path
        );
        let mut answers = Vec::new();
        for foreign in 0..varying {
            let mut pair = Vec::new();
            for seed in [&other, &unknown] {
                let (path, body, _) = carried_request(request, &own, seed, foreign);
                let (status, mut text) = send(&client, &base, &request.method, &path, body).await;
                for id in seed.ids.values() {
                    text = text.replace(&id.to_string(), "{id}");
                }
                pair.push((status, text));
            }
            let label = format!("{} {} [ID {foreign}]", request.method, request.path);
            if pair[0] != pair[1] {
                failures.push(format!(
                    "{label} tells a foreign ID from an unknown one: {:?} / {:?}",
                    pair[0], pair[1]
                ));
            }
            if pair[0].1.contains(FOREIGN_MARKER) {
                failures.push(format!("{label} leaks: {:?}", pair[0]));
            }
            answers.push(pair.swap_remove(1));
        }
        refusals.push(answers);
    }
    let after = fingerprint(&pool, other_workspace).await;
    for (table, digest) in &before {
        if after[table] != *digest {
            failures.push(format!("a request changed the other workspace's {table}"));
        }
    }
    failures.extend(foreign_references(&pool, workspace, &own, &other).await);

    for (request, answers) in requests.iter().zip(&refusals) {
        let (path, body, _) = carried_request(request, &own, &own, usize::MAX);
        let answer = send(&client, &base, &request.method, &path, body).await;
        let broken = answer.0 == StatusCode::FORBIDDEN
            || (answer.0.is_server_error() && answer.0 != StatusCode::SERVICE_UNAVAILABLE);
        let same = answers.iter().position(|refusal| *refusal == answer);
        if broken || (same.is_some() && request.same_for_own.is_none()) {
            failures.push(format!(
                "{} {} does not take the caller's own IDs (same as unknown ID {same:?}): {answer:?}",
                request.method, request.path
            ));
        }
    }
    server.abort();
    assert!(
        failures.is_empty(),
        "{} problems:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

/// Rows of `workspace` that name one of the other workspace's seeded IDs.
async fn foreign_references(
    pool: &PgPool,
    workspace: Uuid,
    own: &Seed,
    other: &Seed,
) -> Vec<String> {
    let mine: BTreeSet<_> = own.ids.values().collect();
    let foreign: Vec<String> = other
        .ids
        .values()
        .filter(|id| !mine.contains(id))
        .map(Uuid::to_string)
        .collect();
    let tables: Vec<String> = sqlx::query_scalar(
        "SELECT c.table_name::text FROM information_schema.columns c JOIN information_schema.tables t USING (table_schema, table_name) WHERE c.table_schema = 'public' AND c.column_name = 'workspace_id' AND t.table_type = 'BASE TABLE'",
    )
    .fetch_all(pool)
    .await
    .unwrap();
    let mut found = Vec::new();
    for table in tables {
        let rows: Vec<String> = sqlx::query_scalar(AssertSqlSafe(format!(
            "SELECT t::text FROM {table} t WHERE workspace_id = $1 AND t::text LIKE ANY($2)"
        )))
        .bind(workspace)
        .bind(
            foreign
                .iter()
                .map(|id| format!("%{id}%"))
                .collect::<Vec<_>>(),
        )
        .fetch_all(pool)
        .await
        .unwrap();
        found.extend(
            rows.into_iter()
                .map(|row| format!("{table} names a foreign ID: {row}")),
        );
    }
    found
}

/// The operator names a workspace in the path and an install in it. An
/// install of one workspace, named under the other, must be answered like
/// an unknown install and leave both workspaces as they were.
#[sqlx::test(migrator = "api::MIGRATOR")]
async fn operator_solution_pack_installs_stay_in_their_workspace(pool: PgPool) {
    use crate::operator_solution_packs::{SHOP_PACK, finished, install, operator, start};

    let (base, server, _catalog) = start(&pool).await;
    let workspace = bootstrap_workspace_id();
    let other_workspace = second_workspace(&pool).await;
    let foreign: Value = install(&base, other_workspace, SHOP_PACK, false)
        .await
        .json()
        .await
        .unwrap();
    let foreign = foreign["id"].as_str().unwrap().to_owned();
    assert_eq!(
        finished(&base, other_workspace, &foreign).await["state"],
        "completed"
    );
    let before = (
        fingerprint(&pool, workspace).await,
        fingerprint(&pool, other_workspace).await,
    );

    let unknown = Uuid::new_v4().to_string();
    for (method, suffix) in [(Method::GET, ""), (Method::POST, "/abandon")] {
        let mut answers = Vec::new();
        for install_id in [&foreign, &unknown] {
            let response = operator(
                &base,
                method.clone(),
                &format!("workspaces/{workspace}/solution-pack-installs/{install_id}{suffix}"),
                None,
            )
            .await;
            let status = response.status();
            let text = response.text().await.unwrap();
            answers.push((status, text.replace(install_id.as_str(), "{id}")));
        }
        assert_eq!(answers[0], answers[1], "{method} {suffix}");
        assert_eq!(answers[0].0, StatusCode::NOT_FOUND);
    }
    // The other workspace's install does not occupy this one.
    let own = install(&base, workspace, SHOP_PACK, false).await;
    assert_eq!(own.status(), StatusCode::CREATED);
    let own: Value = own.json().await.unwrap();
    assert_ne!(own["id"].as_str().unwrap(), foreign);
    finished(&base, workspace, own["id"].as_str().unwrap()).await;
    assert_eq!(fingerprint(&pool, other_workspace).await, before.1);
    server.abort();
}

/// The operator's demo routes name a workspace in the path. Sample accounts
/// and a reset of one demo workspace leave the other demo workspace, its
/// sample accounts and its data, as they were.
#[sqlx::test(migrator = "api::MIGRATOR")]
async fn operator_demo_routes_stay_in_their_workspace(pool: PgPool) {
    use crate::operator_solution_packs::{SHOP_PACK, finished, operator, start};

    let (base, server, _catalog) = start(&pool).await;
    let workspace = bootstrap_workspace_id();
    let other_workspace = second_workspace(&pool).await;
    for id in [workspace, other_workspace] {
        let response = operator(
            &base,
            Method::PUT,
            &format!("workspaces/{id}/controls"),
            Some(json!({"extension_allowlist": null, "agents_enabled": true, "demo": true})),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
    }
    let accounts = operator(
        &base,
        Method::PUT,
        &format!("workspaces/{other_workspace}/sample-accounts"),
        Some(json!({"password": "other-demo-1"})),
    )
    .await;
    let accounts: Value = accounts.json().await.unwrap();
    let reset = operator(
        &base,
        Method::POST,
        &format!("workspaces/{other_workspace}/demo-reset"),
        Some(json!({"solution_pack": {"pack_id": SHOP_PACK, "include_sample_data": false}})),
    )
    .await;
    let reset: Value = reset.json().await.unwrap();
    let install = reset["solution_pack_install"]["id"].as_str().unwrap();
    assert_eq!(
        finished(&base, other_workspace, install).await["state"],
        "completed"
    );
    let unchanged = |mut rows: BTreeMap<String, Option<String>>| {
        // Background usage reconciliation refreshes this row on its own.
        rows.remove("workspace_usage");
        rows
    };
    let before = unchanged(fingerprint(&pool, other_workspace).await);

    // This workspace has no sample accounts of its own to read.
    let read = operator(
        &base,
        Method::GET,
        &format!("workspaces/{workspace}/sample-accounts"),
        None,
    )
    .await;
    assert_eq!(read.status(), StatusCode::NOT_FOUND);
    for (method, path, body) in [
        (
            Method::PUT,
            "sample-accounts",
            Some(json!({"password": "own-demo-1"})),
        ),
        (Method::DELETE, "sample-accounts", None),
        (
            Method::POST,
            "demo-reset",
            Some(json!({"solution_pack": null})),
        ),
    ] {
        let response = operator(
            &base,
            method.clone(),
            &format!("workspaces/{workspace}/{path}"),
            body,
        )
        .await;
        assert!(response.status().is_success(), "{method} {path}");
    }
    assert_eq!(unchanged(fingerprint(&pool, other_workspace).await), before);
    let read = operator(
        &base,
        Method::GET,
        &format!("workspaces/{other_workspace}/sample-accounts"),
        None,
    )
    .await;
    assert_eq!(read.json::<Value>().await.unwrap(), accounts);
    server.abort();
}
