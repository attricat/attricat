use crate::support;
use sqlx::AssertSqlSafe;

use api::permissions::Permission;
use api::states::AgentRunStatus;
use std::{sync::Arc, time::Duration};

use api::{
    agent_tools::{
        ToolError, change_names, change_summary_named, execute_mutation, execute_read,
        pin_record_versions,
    },
    agent_worker,
    agents::AgentProviderConfig,
    file_worker::{FileWorker, WorkerConfig},
    repository::{
        AttricatRepository, NotificationSubject, NotificationSubjectKind, RecordMatching,
        RepositoryError, SEARCH_TOTAL_COUNT_CAP,
    },
    storage::FakeObjectStore,
    task_worker::TaskHandler,
};
use axum::{Router, routing::post};
use reqwest::multipart::{Form, Part};
use support::*;
use tokio::time::{sleep, timeout};

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn agent_blueprint_reads_list_summaries_and_fetch_one_definition(pool: PgPool) {
    let (_base_url, server) = start_server(pool.clone()).await;
    let workspace: Uuid = BOOTSTRAP_WORKSPACE_ID.parse().unwrap();
    let actor: Uuid = BOOTSTRAP_OWNER_ID.parse().unwrap();
    let repository = AttricatRepository::system(pool).for_workspace(workspace);
    let definition = |attribute: &str| {
        format!(
            "format_version: 1\ncode: agent_desk\nname: Desk\nkind: record\nviews:\n  dropdown_option:\n    type: dropdown_option\n    fields: ['{attribute}']\nattributes:\n  - code: '{attribute}'\n    value_type: string"
        )
    };
    let created = execute_mutation(
        &repository,
        actor,
        "create_blueprint",
        json!({"definition": definition("title")}),
    )
    .await
    .unwrap();
    let id = created["blueprint"]["id"].as_str().unwrap().to_owned();
    let get =
        |arguments: Value| execute_read(&repository, actor, workspace, "get_blueprint", arguments);

    // With no published revision, the latest draft is returned.
    let draft = get(json!({"code":"agent_desk"})).await.unwrap();
    assert_eq!(draft["blueprint"]["status"], "draft");
    assert_eq!(draft["attributes"][0]["code"], "title");

    execute_mutation(
        &repository,
        actor,
        "publish_blueprint",
        json!({"blueprint_id":id,"version":1}),
    )
    .await
    .unwrap();
    execute_mutation(
        &repository,
        actor,
        "create_blueprint_revision",
        json!({"blueprint_id":id,"definition":definition("label")}),
    )
    .await
    .unwrap();

    // The published revision wins over a newer draft; an exact version
    // reaches the draft.
    let published = get(json!({"code":"agent_desk"})).await.unwrap();
    assert_eq!(published["blueprint"]["version"], 1);
    assert!(
        published["blueprint"]["definition"]
            .as_str()
            .unwrap()
            .contains("title")
    );
    let next = get(json!({"code":"agent_desk","version":2})).await.unwrap();
    assert_eq!(next["blueprint"]["status"], "draft");
    assert!(matches!(
        get(json!({"code":"agent_desk","version":3})).await,
        Err(ToolError::Repository(RepositoryError::NotFound(_)))
    ));

    // Listing is a bounded summary without definitions or schemas.
    let listed = execute_read(&repository, actor, workspace, "list_blueprints", json!({}))
        .await
        .unwrap();
    let desk = listed
        .as_array()
        .unwrap()
        .iter()
        .find(|blueprint| blueprint["code"] == "agent_desk")
        .unwrap();
    assert_eq!(desk["version"], 2);
    assert_eq!(desk["status"], "draft");
    assert_eq!(desk["kind"], "record");
    for omitted in ["definition", "record_schema", "views", "attributes"] {
        assert!(
            desk.get(omitted).is_none(),
            "{omitted} should not be listed"
        );
    }

    let guide = execute_read(
        &repository,
        actor,
        workspace,
        "blueprint_authoring_guide",
        json!({"topic":"status_control"}),
    )
    .await
    .unwrap();
    assert_eq!(guide["topic"], "status_control");
    assert!(
        guide["markdown"]
            .as_str()
            .unwrap()
            .contains("x-attricat-status")
    );
    let default = execute_read(
        &repository,
        actor,
        workspace,
        "blueprint_authoring_guide",
        json!({}),
    )
    .await
    .unwrap();
    assert_eq!(default["topic"], "blueprints");
    assert!(
        execute_read(
            &repository,
            actor,
            workspace,
            "blueprint_authoring_guide",
            json!({"topic":"storage"})
        )
        .await
        .is_err()
    );
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn approved_record_edits_apply_to_the_proposed_state_and_name_their_targets(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    let blueprint = create_blueprint(&client, &base_url,
        "format_version: 1\ncode: pinned_desk\nname: Pinned desk\nkind: record\nviews:\n  dropdown_option:\n    type: dropdown_option\n    fields: [title]\nattributes:\n  - code: title\n    value_type: string\n  - code: related\n    value_type: relationship\n    target_blueprint: pinned_desk").await;
    let record = create_record(&client, &base_url, &blueprint).await;
    let record_id = record["id"].as_str().unwrap().to_owned();
    let other = create_record(&client, &base_url, &blueprint).await;
    let workspace: Uuid = BOOTSTRAP_WORKSPACE_ID.parse().unwrap();
    let actor: Uuid = BOOTSTRAP_OWNER_ID.parse().unwrap();
    let repository = AttricatRepository::system(pool).for_workspace(workspace);
    let set_title = |title: &str| {
        json!({"record_id": record_id, "values": [
            {"kind":"scalar","attribute_code":"title","context_id":null,"value":title}
        ]})
    };
    execute_mutation(
        &repository,
        actor,
        "set_record_values",
        set_title("Oak desk"),
    )
    .await
    .unwrap();

    // A proposal without expected_updated_at is pinned to the current state,
    // and its summary names the record by its display label.
    let mut proposal = set_title("Walnut desk");
    pin_record_versions(&repository, "set_record_values", &mut proposal)
        .await
        .unwrap();
    let pinned = proposal["expected_updated_at"].clone();
    assert!(pinned.is_string());
    let names = change_names(
        &repository,
        actor,
        workspace,
        "set_record_values",
        &proposal,
    )
    .await
    .unwrap();
    assert_eq!(
        change_summary_named("set_record_values", &proposal, &names).unwrap(),
        format!("Set attribute values on record pinned_desk 'Oak desk' ({record_id}).")
    );

    // An explicit expected_updated_at is kept as the model supplied it.
    let mut explicit =
        json!({"record_id": record_id, "expected_updated_at": "2026-01-01T00:00:00Z"});
    pin_record_versions(&repository, "delete_record", &mut explicit)
        .await
        .unwrap();
    assert_eq!(explicit["expected_updated_at"], "2026-01-01T00:00:00Z");

    // Someone saves the record while the proposal waits for approval.
    execute_mutation(
        &repository,
        actor,
        "set_record_values",
        set_title("Pine desk"),
    )
    .await
    .unwrap();
    assert!(matches!(
        execute_mutation(&repository, actor, "set_record_values", proposal).await,
        Err(ToolError::Repository(RepositoryError::StaleRecord))
    ));
    let mut deletion = json!({"record_id": record_id});
    let mut batch = json!({"operations": [
        {"op":"update","record_id": record_id,"values": []},
        {"op":"create","blueprint":{"code":"pinned_desk"}}
    ]});
    pin_record_versions(&repository, "apply_record_batch", &mut batch)
        .await
        .unwrap();
    assert!(batch["operations"][0]["expected_updated_at"].is_string());
    assert!(batch["operations"][1].get("expected_updated_at").is_none());
    pin_record_versions(&repository, "delete_record", &mut deletion)
        .await
        .unwrap();
    assert_ne!(deletion["expected_updated_at"], pinned);
    execute_mutation(
        &repository,
        actor,
        "update_record_annotations",
        json!({"record_id": record_id, "system_tags": ["reviewed"]}),
    )
    .await
    .unwrap();
    for (name, arguments) in [
        ("delete_record", deletion.clone()),
        (
            "update_record_annotations",
            json!({"record_id": record_id, "system_tags": [], "expected_updated_at": deletion["expected_updated_at"]}),
        ),
        (
            "remove_record_values",
            json!({"record_id": record_id, "remove_values": [{"attribute_code":"title"}], "expected_updated_at": deletion["expected_updated_at"]}),
        ),
        (
            "replace_record_relationships",
            json!({"record_id": record_id, "relationships": [{"attribute_code":"related","target_record_ids":[other["id"]]}], "expected_updated_at": deletion["expected_updated_at"]}),
        ),
        (
            "remove_record_relationships",
            json!({"record_id": record_id, "relationships": [{"attribute_code":"related","target_record_ids":[other["id"]]}], "expected_updated_at": deletion["expected_updated_at"]}),
        ),
        (
            "link_file",
            json!({"record_id": record_id, "attribute_code":"title", "file_id": Uuid::new_v4(), "expected_updated_at": deletion["expected_updated_at"]}),
        ),
    ] {
        assert!(
            matches!(
                execute_mutation(&repository, actor, name, arguments).await,
                Err(ToolError::Repository(RepositoryError::StaleRecord))
            ),
            "{name} must refuse a stale proposal"
        );
    }

    // A current pin lets the write through.
    let mut link = json!({"record_id": record_id, "relationships": [{"attribute_code":"related","target_record_ids":[other["id"]]}]});
    pin_record_versions(&repository, "replace_record_relationships", &mut link)
        .await
        .unwrap();
    execute_mutation(&repository, actor, "replace_record_relationships", link)
        .await
        .unwrap();

    // A migration proposed before another edit is refused too.
    let blueprint_id = blueprint["blueprint"]["id"].as_str().unwrap();
    let revision = execute_mutation(&repository, actor, "create_blueprint_revision", json!({
        "blueprint_id": blueprint_id,
        "definition": "format_version: 1\ncode: pinned_desk\nname: Pinned desk\nkind: record\nviews:\n  dropdown_option:\n    type: dropdown_option\n    fields: [title]\nattributes:\n  - code: title\n    value_type: string\n  - code: related\n    value_type: relationship\n    target_blueprint: pinned_desk\n  - code: finish\n    value_type: string"
    }))
    .await
    .unwrap();
    execute_mutation(
        &repository,
        actor,
        "publish_blueprint",
        json!({"blueprint_id": blueprint_id, "version": revision["blueprint"]["version"]}),
    )
    .await
    .unwrap();
    let mut migration = json!({"record_id": record_id});
    pin_record_versions(&repository, "migrate_record", &mut migration)
        .await
        .unwrap();
    execute_mutation(
        &repository,
        actor,
        "set_record_values",
        set_title("Ash desk"),
    )
    .await
    .unwrap();
    assert!(matches!(
        execute_mutation(&repository, actor, "migrate_record", migration).await,
        Err(ToolError::Repository(RepositoryError::StaleRecord))
    ));
    let mut migration = json!({"record_id": record_id});
    pin_record_versions(&repository, "migrate_record", &mut migration)
        .await
        .unwrap();
    assert_eq!(
        execute_mutation(&repository, actor, "migrate_record", migration)
            .await
            .unwrap()["migrated"],
        true
    );

    let mut current = json!({"record_id": record_id});
    pin_record_versions(&repository, "delete_record", &mut current)
        .await
        .unwrap();
    execute_mutation(&repository, actor, "delete_record", current)
        .await
        .unwrap();
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn agent_reads_incoming_links_hierarchies_labels_and_reusable_attributes(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    create_blueprint(&client, &base_url,
        "format_version: 1\ncode: linked_part\nname: Linked part\nkind: record\nviews:\n  dropdown_option:\n    type: dropdown_option\n    fields: [title]\nattributes:\n  - code: title\n    value_type: string\n  - code: parent\n    value_type: relationship\n    target_blueprint: linked_part\n    cardinality: one").await;
    create_blueprint(&client, &base_url,
        "format_version: 1\ncode: linked_order\nname: Linked order\nkind: record\nviews:\n  dropdown_option:\n    type: dropdown_option\n    fields: [title]\nattributes:\n  - code: title\n    value_type: string\n  - code: parts\n    value_type: relationship\n    target_blueprint: linked_part").await;
    let create = |blueprint: &'static str,
                  title: &'static str,
                  links: Vec<(&'static str, Value)>| {
        let client = client.clone();
        let base_url = base_url.clone();
        async move {
            let mut values = vec![
                json!({"kind":"scalar","attribute_code":"title","context_id":null,"value":title}),
            ];
            values.extend(links.into_iter().map(|(field, target)| {
                json!({"kind":"relationship","attribute_code":field,"context_id":null,"target_record_id":target})
            }));
            let record: Value = client
                .post(format!("{base_url}/v1/records"))
                .json(&json!({"blueprint":{"code":blueprint},"values":values}))
                .send()
                .await
                .unwrap()
                .error_for_status()
                .unwrap()
                .json()
                .await
                .unwrap();
            record["id"].clone()
        }
    };
    let root = create("linked_part", "Frame", vec![]).await;
    let wheel = create("linked_part", "Wheel", vec![("parent", root.clone())]).await;
    let spoke = create("linked_part", "Spoke", vec![("parent", wheel.clone())]).await;
    create("linked_order", "Order 1", vec![("parts", root.clone())]).await;
    let workspace: Uuid = BOOTSTRAP_WORKSPACE_ID.parse().unwrap();
    let actor: Uuid = BOOTSTRAP_OWNER_ID.parse().unwrap();
    let repository = AttricatRepository::system(pool).for_workspace(workspace);
    let read = |name: &'static str, arguments: Value| {
        execute_read(&repository, actor, workspace, name, arguments)
    };

    // Without selectors, every linking field is found and searched.
    let incoming = read("get_incoming_relationships", json!({"record_id": root}))
        .await
        .unwrap();
    assert_eq!(
        incoming["fields"],
        json!([
            {"source_blueprint":"linked_order","field":"parts","source_count":1},
            {"source_blueprint":"linked_part","field":"parent","source_count":1},
        ])
    );
    assert_eq!(incoming["items"].as_array().unwrap().len(), 2);
    let paged = read(
        "get_incoming_relationships",
        json!({"record_id": root, "relationships": [{"source_blueprint":"linked_part","field":"parent"}], "page": {"size": 1}}),
    )
    .await
    .unwrap();
    assert_eq!(paged["items"][0]["id"], wheel);
    assert_eq!(paged["items"][0]["display"]["default"], "Wheel");
    assert!(paged["next_cursor"].is_null());
    let unlinked = read("get_incoming_relationships", json!({"record_id": spoke}))
        .await
        .unwrap();
    assert_eq!(unlinked["fields"], json!([]));
    assert_eq!(unlinked["items"], json!([]));
    assert!(
        read(
            "get_incoming_relationships",
            json!({"record_id": root, "page": {"size": 51}})
        )
        .await
        .is_err()
    );

    let hierarchy = read(
        "get_record_hierarchy",
        json!({"record_id": spoke, "field": "parent"}),
    )
    .await
    .unwrap();
    let path: Vec<_> = hierarchy["paths"][0]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["id"].clone())
        .collect();
    assert!(path.contains(&root) && path.contains(&wheel), "{hierarchy}");
    assert_eq!(hierarchy["cycle_detected"], false);
    assert!(
        read(
            "get_record_hierarchy",
            json!({"record_id": spoke, "field": "title"})
        )
        .await
        .is_err()
    );

    let labels = read(
        "get_record_labels",
        json!({"record_ids": [root, wheel, Uuid::new_v4()]}),
    )
    .await
    .unwrap();
    assert_eq!(labels["items"].as_array().unwrap().len(), 2);
    assert!(
        read("get_record_labels", json!({"record_ids": []}))
            .await
            .is_err()
    );

    let draft: Value = client
        .post(format!("{base_url}/reusable-attributes"))
        .json(&json!({"definition": "code: weight\nname: Weight\nvalue_type: number\n"}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let listed = read("list_reusable_attributes", json!({})).await.unwrap();
    assert_eq!(listed["attributes"], json!([]));
    let drafts = read("list_reusable_attributes", json!({"include_drafts": true}))
        .await
        .unwrap();
    assert_eq!(drafts["attributes"][0]["code"], "weight");
    assert!(drafts["attributes"][0].get("definition").is_none());
    let full = read(
        "list_reusable_attributes",
        json!({"code": format!("{}:weight", draft["namespace"].as_str().unwrap()), "include_drafts": true}),
    )
    .await
    .unwrap();
    assert!(
        full["revisions"][0]["definition"]
            .as_str()
            .unwrap()
            .contains("weight")
    );
    assert!(
        read("list_reusable_attributes", json!({"code": "missing"}))
            .await
            .is_err()
    );
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn agent_duplicates_comments_validates_and_reviews_attricat_health(pool: PgPool) {
    AttricatRepository::system(pool.clone())
        .ensure_builtin_permissions()
        .await
        .unwrap();
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    let definition = |extra: &str| {
        format!(
            "format_version: 1\ncode: noted_item\nname: Noted item\nkind: record\nduplicate: {{}}\nviews:\n  dropdown_option:\n    type: dropdown_option\n    fields: [title]\nattributes:\n  - code: title\n    value_type: string\n{extra}"
        )
    };
    let blueprint = create_blueprint(&client, &base_url, &definition("")).await;
    let blueprint_id = blueprint["blueprint"]["id"].as_str().unwrap().to_owned();
    let record = create_record(&client, &base_url, &blueprint).await;
    let record_id = record["id"].as_str().unwrap().to_owned();
    let workspace: Uuid = BOOTSTRAP_WORKSPACE_ID.parse().unwrap();
    let actor: Uuid = BOOTSTRAP_OWNER_ID.parse().unwrap();
    let repository = AttricatRepository::system(pool.clone()).for_workspace(workspace);
    let read = |name: &'static str, arguments: Value| {
        execute_read(&repository, actor, workspace, name, arguments)
    };
    execute_mutation(
        &repository,
        actor,
        "set_record_values",
        json!({"record_id": record_id, "values": [
            {"kind":"scalar","attribute_code":"title","context_id":null,"value":"Lamp"}
        ]}),
    )
    .await
    .unwrap();

    let copy = execute_mutation(
        &repository,
        actor,
        "duplicate_record",
        json!({"record_id": record_id}),
    )
    .await
    .unwrap();
    assert_ne!(copy["id"], record["id"]);
    let labels = read("get_record_labels", json!({"record_ids": [copy["id"]]}))
        .await
        .unwrap();
    assert_eq!(labels["items"][0]["display"]["default"], "Lamp");

    // Comments are written as the initiating user and read back bounded.
    for body in [
        "First note".to_owned(),
        "x".repeat(1_500),
        "Third note".to_owned(),
    ] {
        execute_mutation(
            &repository,
            actor,
            "add_record_comment",
            json!({"record_id": record_id, "body": body}),
        )
        .await
        .unwrap();
    }
    assert!(
        execute_mutation(
            &repository,
            actor,
            "add_record_comment",
            json!({"record_id": record_id, "body": "  "})
        )
        .await
        .is_err()
    );
    let first = read(
        "list_record_comments",
        json!({"record_id": record_id, "limit": 2}),
    )
    .await
    .unwrap();
    assert_eq!(first["items"][0]["body"], "Third note");
    assert_eq!(first["items"][0]["author_user_id"], json!(actor));
    assert_eq!(first["items"][1]["body"].as_str().unwrap().len(), 1_000);
    assert_eq!(first["items"][1]["body_truncated"], true);
    let rest = read(
        "list_record_comments",
        json!({"record_id": record_id, "limit": 2, "before": first["next_before"]}),
    )
    .await
    .unwrap();
    assert_eq!(rest["items"][0]["body"], "First note");
    assert!(rest["next_before"].is_null());

    let rule = "format_version: 1\ncode: noted_title\nname: Noted title\nseverity: warning\ntriggers:\n  - type: manual\npredicate:\n  type: required\n  attribute_code: title";
    assert_eq!(
        read("validate_rule_definition", json!({"definition": rule}))
            .await
            .unwrap()["valid"],
        true
    );
    assert!(matches!(
        read(
            "validate_rule_definition",
            json!({"definition": "format_version: 1"})
        )
        .await,
        Err(ToolError::Repository(
            RepositoryError::InvalidRuleDefinition(_)
        ))
    ));
    let workflow = "format_version: 2\ncode: noted_workflow\nname: Noted workflow\ntriggers:\n  - type: manual\nactions:\n  - type: system_tags_add\n    tags: [checked]";
    assert_eq!(
        read(
            "validate_workflow_definition",
            json!({"definition": workflow})
        )
        .await
        .unwrap()["valid"],
        true
    );
    assert!(matches!(
        read(
            "validate_workflow_definition",
            json!({"definition": "code: x"})
        )
        .await,
        Err(ToolError::Repository(
            RepositoryError::InvalidWorkflowDefinition(_)
        ))
    ));

    let created: Value = client
        .post(format!("{base_url}/rules"))
        .json(&json!({"blueprint_id": blueprint_id, "context_id": null, "definition": rule}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let finding_id = Uuid::new_v4();
    sqlx::query("INSERT INTO rule_findings (id,workspace_id,rule_id,rule_version,record_id,evaluation_key,severity,message,evidence) VALUES ($1,$2,$3,1,$4,'noted','warning','Check title','{}')")
        .bind(finding_id)
        .bind(workspace)
        .bind(created["id"].as_str().unwrap().parse::<Uuid>().unwrap())
        .bind(record_id.parse::<Uuid>().unwrap())
        .execute(&pool)
        .await
        .unwrap();
    let acknowledged = execute_mutation(
        &repository,
        actor,
        "acknowledge_rule_finding",
        json!({"finding_id": finding_id}),
    )
    .await
    .unwrap();
    assert_eq!(acknowledged["state"], "acknowledged");

    // A published revision that removes an attribute reports what a batch
    // migration would drop.
    let revision = execute_mutation(&repository, actor, "create_blueprint_revision", json!({
        "blueprint_id": blueprint_id,
        "definition": "format_version: 1\ncode: noted_item\nname: Noted item\nkind: record\nviews:\n  dropdown_option:\n    type: dropdown_option\n    fields: [label]\nattributes:\n  - code: label\n    value_type: string",
    }))
    .await
    .unwrap();
    let version = revision["blueprint"]["version"].clone();
    execute_mutation(
        &repository,
        actor,
        "publish_blueprint",
        json!({"blueprint_id": blueprint_id, "version": version}),
    )
    .await
    .unwrap();
    let impact = read(
        "preview_blueprint_migration_impact",
        json!({"blueprint_id": blueprint_id, "version": version}),
    )
    .await
    .unwrap();
    assert_eq!(impact["removed_attribute_codes"], json!(["title"]));
    assert_eq!(impact["records_with_removed_values"], 2);

    let health = read(
        "data_health_details",
        json!({"section": "blueprints", "blueprint": "noted_item"}),
    )
    .await
    .unwrap();
    assert_eq!(health["items"].as_array().unwrap().len(), 1);
    assert_eq!(health["items"][0]["active_records"], 2);
    for section in ["freshness", "completeness", "contexts", "relationships"] {
        read("data_health_details", json!({"section": section}))
            .await
            .unwrap();
    }
    assert!(
        read("data_health_details", json!({"section": "storage"}))
            .await
            .is_err()
    );
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn agent_annotation_and_context_edits_use_attricat_validation(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    let blueprint = create_blueprint(&client, &base_url,
        "format_version: 1\ncode: annotation_product\nname: Annotation product\nkind: record\nviews:\n  dropdown_option:\n    type: dropdown_option\n    fields: [title]\nattributes:\n  - code: title\n    value_type: string").await;
    let record = create_record(&client, &base_url, &blueprint).await;
    let record_id = record["id"].as_str().unwrap();
    let workspace: Uuid = BOOTSTRAP_WORKSPACE_ID.parse().unwrap();
    let actor: Uuid = BOOTSTRAP_OWNER_ID.parse().unwrap();
    let repository = AttricatRepository::system(pool).for_workspace(workspace);
    let updated = execute_mutation(&repository, actor, "update_record_annotations",
        json!({"record_id":record_id,"system_tags":["reviewed"],"system_metadata":{"source":"agent"}})).await.unwrap();
    assert_eq!(updated["system_tags"], json!(["reviewed"]));
    assert_eq!(updated["system_metadata"]["source"], "agent");
    let patched = execute_mutation(&repository, actor, "update_record_annotations",
        json!({"record_id":record_id,"add_tags":["approved"],"remove_tags":["reviewed"],"set_metadata":{"stage":"final"}})).await.unwrap();
    assert_eq!(patched["system_tags"], json!(["approved"]));
    assert_eq!(patched["system_metadata"]["source"], "agent");
    assert_eq!(patched["system_metadata"]["stage"], "final");
    let patched = execute_mutation(
        &repository,
        actor,
        "update_record_annotations",
        json!({"record_id":record_id,"remove_metadata":["source"]}),
    )
    .await
    .unwrap();
    assert_eq!(patched["system_tags"], json!(["approved"]));
    assert_eq!(patched["system_metadata"], json!({"stage":"final"}));
    let context = execute_mutation(
        &repository,
        actor,
        "create_context",
        json!({"code":"agent_region","data":{"region":"one"}}),
    )
    .await
    .unwrap();
    let id = context["id"].as_str().unwrap();
    let read = execute_read(
        &repository,
        actor,
        workspace,
        "get_context",
        json!({"context_id":id}),
    )
    .await
    .unwrap();
    assert_eq!(read["data"]["region"], "one");
    let updated = execute_mutation(&repository, actor, "update_context",
        json!({"context_id":id,"parent_id":"00000000-0000-4000-8000-000000000001","data":{"region":"two"}})).await.unwrap();
    assert_eq!(updated["data"]["region"], "two");
    assert_eq!(
        execute_mutation(
            &repository,
            actor,
            "delete_context",
            json!({"context_id":id})
        )
        .await
        .unwrap()["deleted"],
        true
    );
    assert!(
        execute_mutation(
            &repository,
            actor,
            "update_record_annotations",
            json!({"record_id":record_id})
        )
        .await
        .is_err()
    );
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn agent_operational_diagnostics_are_bounded_and_omit_internal_payloads(pool: PgPool) {
    AttricatRepository::system(pool.clone())
        .ensure_builtin_permissions()
        .await
        .unwrap();
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    let blueprint = create_blueprint(&client, &base_url,
        "format_version: 1\ncode: diagnostic_product\nname: Diagnostic product\nkind: record\nviews:\n  dropdown_option:\n    type: dropdown_option\n    fields: [title]\nattributes:\n  - code: title\n    value_type: string").await;
    let record = create_record(&client, &base_url, &blueprint).await;
    let record_id = record["id"].as_str().unwrap();
    let rule: Value = client.post(format!("{base_url}/rules"))
        .json(&json!({"blueprint_id":blueprint["blueprint"]["id"],"context_id":null,
            "definition":"format_version: 1\ncode: diagnostic_rule\nname: Diagnostic rule\nseverity: warning\ntriggers:\n  - type: manual\npredicate:\n  type: required\n  attribute_code: title"}))
        .send().await.unwrap().error_for_status().unwrap().json().await.unwrap();
    let rule_id: Uuid = rule["id"].as_str().unwrap().parse().unwrap();
    let workspace: Uuid = BOOTSTRAP_WORKSPACE_ID.parse().unwrap();
    let actor: Uuid = BOOTSTRAP_OWNER_ID.parse().unwrap();
    for index in 0..2 {
        sqlx::query("INSERT INTO rule_findings (id,workspace_id,rule_id,rule_version,record_id,evaluation_key,severity,message,evidence) VALUES ($1,$2,$3,1,$4,$5,'warning','Check title','{\"secret\":\"hidden\"}')")
            .bind(Uuid::new_v4()).bind(workspace).bind(rule_id).bind(record_id.parse::<Uuid>().unwrap())
            .bind(format!("check-{index}")).execute(&pool).await.unwrap();
    }
    client
        .post(format!("{base_url}/rules/{rule_id}/enable"))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    client
        .post(format!("{base_url}/rules/{rule_id}/run-now"))
        .json(&json!({"record_id":record_id,"dry_run":true,"idempotency_key":"diagnostic"}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    let definition = "format_version: 2\ncode: diagnostic_workflow\nname: Diagnostic workflow\ntriggers:\n  - type: manual\nactions:\n  - type: system_tags_add\n    tags: [checked]";
    let workflow: Value = client
        .post(format!("{base_url}/workflows"))
        .json(&json!({"definition":definition}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let workflow_id = workflow["id"].as_str().unwrap();
    client
        .post(format!(
            "{base_url}/workflows/{workflow_id}/versions/1/publish"
        ))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    client
        .post(format!(
            "{base_url}/workflows/{workflow_id}/versions/1/enable"
        ))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    for index in 0..2 {
        client
            .post(format!("{base_url}/workflows/{workflow_id}/run-now"))
            .json(&json!({"record_id":record_id,"idempotency_key":format!("run-{index}")}))
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap();
    }
    let repository = AttricatRepository::system(pool).for_workspace(workspace);
    let health = execute_read(
        &repository,
        actor,
        workspace,
        "data_health_summary",
        json!({}),
    )
    .await
    .unwrap();
    assert_eq!(health["active_records"], 1);
    let findings = execute_read(
        &repository,
        actor,
        workspace,
        "list_rule_findings",
        json!({"record_id":record_id,"limit":1}),
    )
    .await
    .unwrap();
    assert_eq!(findings["items"].as_array().unwrap().len(), 1);
    assert_eq!(findings["next_offset"], 1);
    assert!(findings.to_string().contains("Check title"));
    assert!(!findings.to_string().contains("hidden"));
    let workflows = execute_read(
        &repository,
        actor,
        workspace,
        "list_workflow_runs",
        json!({"limit":1}),
    )
    .await
    .unwrap();
    assert_eq!(workflows["items"].as_array().unwrap().len(), 1);
    assert_eq!(workflows["next_offset"], 1);
    assert!(workflows["items"][0].get("trigger_event").is_none());
    assert!(workflows["items"][0].get("last_error").is_none());
    let rule_definition = execute_read(
        &repository,
        actor,
        workspace,
        "get_rule_definition",
        json!({"rule_id":rule_id,"version":1}),
    )
    .await
    .unwrap();
    assert!(
        rule_definition["definition"]
            .as_str()
            .unwrap()
            .contains("required")
    );
    assert!(rule_definition.get("compiled_plan").is_none());
    let workflow_definition = execute_read(
        &repository,
        actor,
        workspace,
        "get_workflow_definition",
        json!({"workflow_id":workflow_id,"version":1}),
    )
    .await
    .unwrap();
    assert!(
        workflow_definition["definition"]
            .as_str()
            .unwrap()
            .contains("system_tags_add")
    );
    assert!(workflow_definition.get("compiled_plan").is_none());
    let rule_runs = execute_read(
        &repository,
        actor,
        workspace,
        "list_rule_runs",
        json!({"rule_id":rule_id,"limit":1}),
    )
    .await
    .unwrap();
    assert_eq!(rule_runs["items"].as_array().unwrap().len(), 1);
    assert_eq!(rule_runs["items"][0]["rule_id"], rule_id.to_string());
    assert!(rule_runs["items"][0].get("candidate_cursor").is_none());
    let workflow_run = execute_read(
        &repository,
        actor,
        workspace,
        "get_workflow_run",
        json!({"run_id":workflows["items"][0]["id"]}),
    )
    .await
    .unwrap();
    assert_eq!(workflow_run["id"], workflows["items"][0]["id"]);
    assert!(workflow_run.get("trigger_event").is_none());
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn agent_history_reads_and_record_value_edits_use_scoped_attricat_services(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    let blueprint = create_blueprint(&client, &base_url,
        "format_version: 1\ncode: agent_history_product\nname: Agent history product\nkind: record\nviews:\n  dropdown_option:\n    type: dropdown_option\n    fields: [title]\nattributes:\n  - code: title\n    value_type: string").await;
    let record = create_record(&client, &base_url, &blueprint).await;
    let record_id = record["id"].as_str().unwrap();
    for title in ["first", "second", "third"] {
        client
            .post(format!("{base_url}/records/{record_id}/values"))
            .json(&json!({"values":[{"kind":"scalar","attribute_code":"title","value":title}]}))
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap();
    }
    let workspace = BOOTSTRAP_WORKSPACE_ID.parse().unwrap();
    let actor = BOOTSTRAP_OWNER_ID.parse().unwrap();
    let repository = AttricatRepository::system(pool).for_workspace(workspace);
    let changes = execute_read(
        &repository,
        actor,
        workspace,
        "get_record_changes",
        json!({"record_id":record_id,"limit":1}),
    )
    .await
    .unwrap();
    assert_eq!(changes["items"].as_array().unwrap().len(), 1);
    assert_eq!(changes["next_offset"], 1);
    let history = execute_read(
        &repository,
        actor,
        workspace,
        "get_value_history",
        json!({"record_id":record_id,"limit":1}),
    )
    .await
    .unwrap();
    assert_eq!(history["items"].as_array().unwrap().len(), 1);
    assert_eq!(history["next_offset"], 1);
    let history_id = history["items"][0]["id"].clone();
    execute_mutation(
        &repository,
        actor,
        "remove_record_values",
        json!({"record_id":record_id,"remove_values":[{"attribute_code":"title"}]}),
    )
    .await
    .unwrap();
    let current: Value = client
        .get(format!("{base_url}/records/{record_id}/values/current"))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(current.as_array().unwrap().is_empty());
    execute_mutation(
        &repository,
        actor,
        "restore_record_value",
        json!({"record_id":record_id,"history_id":history_id}),
    )
    .await
    .unwrap();
    let current: Value = client
        .get(format!("{base_url}/records/{record_id}/values/current"))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(current[0]["value"], "second");
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn agent_conversation_reads_and_persisted_sse_replay(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    let conversation: Value = client
        .post(format!("{base_url}/agent/conversations"))
        .json(&json!({"title": "nightly catalog review"}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let conversation_id = conversation["id"].as_str().unwrap();
    let conversations: Value = client
        .get(format!("{base_url}/agent/conversations/search"))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(conversations["items"][0]["id"], conversation["id"]);

    let message_id = Uuid::new_v4();
    let file_id = Uuid::new_v4();
    let workspace_id = BOOTSTRAP_WORKSPACE_ID.parse::<Uuid>().unwrap();
    sqlx::query("INSERT INTO files (id, workspace_id, original_filename, display_filename, mime_type, byte_size, sha256, original_key, status) VALUES ($1, $2, 'report.pdf', 'report.pdf', 'application/pdf', 7, $3, 'files/report.pdf', 'ready')")
        .bind(file_id).bind(workspace_id).bind("0".repeat(64)).execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO conversation_messages (id, conversation_id, sequence, role, content) VALUES ($1, $2, 0, 'user', '\"Review this report\"')")
        .bind(message_id).bind(conversation_id.parse::<Uuid>().unwrap()).execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO conversation_message_attachments (id, workspace_id, message_id, file_id, position) VALUES ($1, $2, $3, $4, 0)")
        .bind(Uuid::new_v4()).bind(workspace_id).bind(message_id).bind(file_id).execute(&pool).await.unwrap();
    let messages: Value = client
        .get(format!(
            "{base_url}/agent/conversations/{conversation_id}/messages"
        ))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(messages[0]["attachments"][0]["id"], file_id.to_string());
    assert_eq!(messages[0]["attachments"][0]["filename"], "report.pdf");

    let run_id = Uuid::new_v4();
    sqlx::query("INSERT INTO agent_runs (id, workspace_id, conversation_id, origin, status, provider_base_url, model, finished_at) VALUES ($1, $2, $3, 'manual', 'skipped', 'https://provider.test/v1', 'test', now())")
        .bind(run_id).bind(BOOTSTRAP_WORKSPACE_ID.parse::<Uuid>().unwrap()).bind(conversation_id.parse::<Uuid>().unwrap()).execute(&pool).await.unwrap();
    let event_id = Uuid::new_v4();
    sqlx::query("INSERT INTO agent_run_events (id, run_id, sequence, event_type, payload) VALUES ($1, $2, 0, 'terminal', '{\"status\":\"skipped\"}')")
        .bind(event_id).bind(run_id).execute(&pool).await.unwrap();
    let response = client
        .get(format!("{base_url}/agent/runs/{run_id}/events"))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    let replay = response.text().await.unwrap();
    assert!(replay.contains(&format!("id: {event_id}")));
    assert!(replay.contains("event: terminal"));
    let run: Value = client
        .get(format!("{base_url}/agent/runs/{run_id}"))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(run["id"], run_id.to_string());
    assert_eq!(run["status"], "skipped");
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn completed_conversation_gets_a_provider_generated_title(pool: PgPool) {
    let (_, server) = start_server(pool.clone()).await;
    let provider_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let provider_address = provider_listener.local_addr().unwrap();
    let provider_server = tokio::spawn(async move {
        axum::serve(provider_listener, Router::new().route("/v1/chat/completions", post(|| async {
            axum::Json(json!({"choices":[{"message":{"content":"\"Compare product prices\"","tool_calls":[]}}]}))
        }))).await.unwrap();
    });
    let config = AgentProviderConfig::from_values(
        |name| match name {
            "LLM_BASE_URL" => Some(format!("http://{provider_address}/v1")),
            _ => None,
        },
        Some(secrecy::SecretString::from("test-key")),
    )
    .unwrap()
    .unwrap();
    let provider = api::agent_provider::OpenAiCompatibleClient::new(&config).unwrap();
    let repository =
        AttricatRepository::system(pool).for_workspace(BOOTSTRAP_WORKSPACE_ID.parse().unwrap());
    let conversation = repository
        .create_conversation(
            Some(BOOTSTRAP_OWNER_ID.parse().unwrap()),
            "Compare these items",
        )
        .await
        .unwrap();
    repository
        .append_conversation_message(conversation.id, None, "user", json!("Compare prices"))
        .await
        .unwrap();
    repository
        .append_conversation_message(
            conversation.id,
            None,
            "assistant",
            json!("The second item is cheaper"),
        )
        .await
        .unwrap();
    attricat_agent_runtime::conversation_title::maybe_generate_title(
        &repository,
        &provider,
        conversation.id,
    )
    .await;
    let updated = repository.get_conversation(conversation.id).await.unwrap();
    assert_eq!(updated.title, "Compare product prices");
    assert_eq!(updated.title_source, "generated");
    let draft = repository
        .create_conversation(Some(BOOTSTRAP_OWNER_ID.parse().unwrap()), "Smart fill")
        .await
        .unwrap();
    repository
        .append_conversation_message(draft.id, None, "user", json!("Fill from the spec"))
        .await
        .unwrap();
    repository
        .append_conversation_message(
            draft.id,
            None,
            "assistant",
            json!({"draft_proposal":{"fields":{},"explanation":"Suggested a title"}}),
        )
        .await
        .unwrap();
    attricat_agent_runtime::conversation_title::maybe_generate_title(
        &repository,
        &provider,
        draft.id,
    )
    .await;
    assert_eq!(
        repository
            .get_conversation(draft.id)
            .await
            .unwrap()
            .title_source,
        "generated"
    );
    provider_server.abort();
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn conversation_search_paginates_and_manual_titles_win(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let repository =
        AttricatRepository::system(pool).for_workspace(BOOTSTRAP_WORKSPACE_ID.parse().unwrap());
    let mut ids = Vec::new();
    for n in 0..32 {
        ids.push(
            repository
                .create_conversation(
                    Some(BOOTSTRAP_OWNER_ID.parse().unwrap()),
                    &format!("Review product {n}"),
                )
                .await
                .unwrap()
                .id,
        );
    }
    repository
        .append_conversation_message(ids[0], None, "user", json!("special request about sizing"))
        .await
        .unwrap();
    let client = authenticated_client();
    let first: Value = client
        .get(format!("{base_url}/agent/conversations/search?q=review"))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(first["items"].as_array().unwrap().len(), 30);
    let cursor = first["next_cursor"].as_str().unwrap();
    let malformed = client
        .get(format!(
            "{base_url}/agent/conversations/search?cursor=invalid"
        ))
        .send()
        .await
        .unwrap();
    assert_eq!(malformed.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let second: Value = client
        .get(format!("{base_url}/agent/conversations/search"))
        .query(&[("q", "review"), ("cursor", cursor)])
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(second["items"].as_array().unwrap().len(), 2);
    assert!(second["next_cursor"].is_null());
    let matching: Value = client
        .get(format!("{base_url}/agent/conversations/search?q=sizing"))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(matching["items"][0]["id"], ids[0].to_string());
    assert!(
        repository
            .set_generated_conversation_title(ids[0], "Sizing research")
            .await
            .unwrap()
    );
    assert!(
        !repository
            .set_generated_conversation_title(ids[0], "Overwrite")
            .await
            .unwrap()
    );
    let manual = repository
        .update_conversation_title(ids[1], "Human title")
        .await
        .unwrap();
    assert_eq!(manual.title_source, "manual");
    assert!(
        !repository
            .set_generated_conversation_title(ids[1], "Overwrite")
            .await
            .unwrap()
    );
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn record_conversations_validate_their_context_and_record(pool: PgPool) {
    let (base_url, server) = start_server(pool).await;
    let client = authenticated_client();
    let context = Uuid::new_v4();
    let invalid = client
        .post(format!("{base_url}/agent/conversations"))
        .json(&json!({"title":"Record discussion","context_id":context}))
        .send()
        .await
        .unwrap();
    assert_eq!(invalid.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let missing = client
        .post(format!("{base_url}/agent/conversations"))
        .json(&json!({"title":"Record discussion","record_id":Uuid::new_v4()}))
        .send()
        .await
        .unwrap();
    assert!(!missing.status().is_success());
    let blueprint = create_blueprint(&client, &base_url,
        "format_version: 1\ncode: record_chat_test\nname: Record chat test\nkind: record\nviews:\n  dropdown_option:\n    type: dropdown_option\n    fields: [title]\nattributes:\n  - code: title\n    value_type: string").await;
    let record = create_record(&client, &base_url, &blueprint).await;
    let selected_context: Value = client
        .post(format!("{base_url}/contexts"))
        .json(&json!({"code":"record-chat-context","data":{}}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let created: Value = client
        .post(format!("{base_url}/agent/conversations"))
        .json(&json!({"title":"About this record","record_id":record["id"],"context_id":selected_context["id"]}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let loaded: Value = client
        .get(format!(
            "{base_url}/agent/conversations/{}",
            created["id"].as_str().unwrap()
        ))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(loaded["record_id"], record["id"]);
    assert_eq!(loaded["context_id"], selected_context["id"]);

    let second: Value = client
        .post(format!("{base_url}/agent/conversations"))
        .json(&json!({"title":"Another question","record_id":record["id"]}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let unattached: Value = client
        .post(format!("{base_url}/agent/conversations"))
        .json(&json!({"title":"General question"}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let list = |query: Vec<(&'static str, String)>| {
        let request = client
            .get(format!("{base_url}/agent/conversations/search"))
            .query(&query);
        async move {
            let page: Value = request
                .send()
                .await
                .unwrap()
                .error_for_status()
                .unwrap()
                .json()
                .await
                .unwrap();
            page["items"]
                .as_array()
                .unwrap()
                .iter()
                .map(|item| item["id"].clone())
                .collect::<Vec<_>>()
        }
    };
    let record_id = record["id"].as_str().unwrap().to_owned();
    assert_eq!(list(vec![]).await, vec![unattached["id"].clone()]);
    assert_eq!(
        list(vec![("record_id", record_id.clone())]).await,
        vec![second["id"].clone(), created["id"].clone()]
    );
    assert_eq!(
        list(vec![
            ("record_id", record_id.clone()),
            (
                "context_id",
                selected_context["id"].as_str().unwrap().to_owned()
            ),
        ])
        .await,
        vec![created["id"].clone()]
    );
    assert_eq!(list(vec![("scope", "all".into())]).await.len(), 3);
    let orphan_context = client
        .get(format!("{base_url}/agent/conversations/search"))
        .query(&[("context_id", selected_context["id"].as_str().unwrap())])
        .send()
        .await
        .unwrap();
    assert_eq!(orphan_context.status(), StatusCode::UNPROCESSABLE_ENTITY);
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn submitting_a_message_and_enqueuing_its_run_are_atomic(pool: PgPool) {
    let workspace_id = BOOTSTRAP_WORKSPACE_ID.parse::<Uuid>().unwrap();
    let conversation_id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO conversations (id, workspace_id, title) VALUES ($1, $2, 'Atomic send')",
    )
    .bind(conversation_id)
    .bind(workspace_id)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO users (id, email) VALUES ($1, 'atomic-send@example.test')")
        .bind(BOOTSTRAP_OWNER_ID.parse::<Uuid>().unwrap())
        .execute(&pool)
        .await
        .unwrap();
    let repository = AttricatRepository::system(pool.clone()).for_workspace(workspace_id);
    // The run's actor foreign key rejects the insert after the message insert.
    assert!(
        repository
            .submit_agent_message(
                conversation_id,
                Uuid::new_v4(),
                json!("failed send"),
                &[],
                "https://provider.test/v1",
                "test"
            )
            .await
            .is_err()
    );
    assert!(
        repository
            .conversation_messages(conversation_id)
            .await
            .unwrap()
            .is_empty()
    );

    let run = repository
        .submit_agent_message(
            conversation_id,
            BOOTSTRAP_OWNER_ID.parse().unwrap(),
            json!("good send"),
            &[],
            "https://provider.test/v1",
            "test",
        )
        .await
        .unwrap();
    let messages = repository
        .conversation_messages(conversation_id)
        .await
        .unwrap();
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0].content, json!("good send"));
    let task_id: Uuid =
        sqlx::query_scalar("SELECT id FROM tasks WHERE subject_id = $1 AND kind = 'agent_run.v1'")
            .bind(run.id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_ne!(task_id, Uuid::nil());
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn reconciliation_retains_conversation_attachments(pool: PgPool) {
    let workspace_id = BOOTSTRAP_WORKSPACE_ID.parse::<Uuid>().unwrap();
    let conversation_id = Uuid::new_v4();
    let message_id = Uuid::new_v4();
    let attached_file_id = Uuid::new_v4();
    let orphan_file_id = Uuid::new_v4();

    sqlx::query(
        "INSERT INTO conversations (id, workspace_id, title) VALUES ($1, $2, 'Attachment retention')",
    )
    .bind(conversation_id)
    .bind(workspace_id)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO conversation_messages (id, conversation_id, sequence, role, content) VALUES ($1, $2, 0, 'user', '\"Keep this file\"')")
        .bind(message_id)
        .bind(conversation_id)
        .execute(&pool)
        .await
        .unwrap();
    for file_id in [attached_file_id, orphan_file_id] {
        sqlx::query("INSERT INTO files (id, workspace_id, original_filename, display_filename, mime_type, byte_size, sha256, original_key, status) VALUES ($1, $2, 'report.pdf', 'report.pdf', 'application/pdf', 7, $3, 'files/report.pdf', 'ready')")
            .bind(file_id)
            .bind(workspace_id)
            .bind("0".repeat(64))
            .execute(&pool)
            .await
            .unwrap();
    }
    sqlx::query("INSERT INTO conversation_message_attachments (id, workspace_id, message_id, file_id, position) VALUES ($1, $2, $3, $4, 0)")
        .bind(Uuid::new_v4())
        .bind(workspace_id)
        .bind(message_id)
        .bind(attached_file_id)
        .execute(&pool)
        .await
        .unwrap();

    let worker = FileWorker::new(
        pool.clone(),
        Arc::new(FakeObjectStore::available()),
        WorkerConfig {
            worker_id: "test-worker".into(),
            max_pixels: 1,
            max_attempts: 1,
            delete_grace: Duration::from_secs(60),
        },
    );
    worker.reconcile().await.unwrap();

    let attached_deleted_at: Option<chrono::DateTime<chrono::Utc>> =
        sqlx::query_scalar("SELECT deleted_at FROM files WHERE id = $1")
            .bind(attached_file_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    let orphan_deleted_at: Option<chrono::DateTime<chrono::Utc>> =
        sqlx::query_scalar("SELECT deleted_at FROM files WHERE id = $1")
            .bind(orphan_file_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(attached_deleted_at.is_none());
    assert!(orphan_deleted_at.is_some());
}

async fn slow_provider() -> axum::http::StatusCode {
    sleep(Duration::from_secs(2)).await;
    axum::http::StatusCode::OK
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn agent_deltas_are_persisted_before_the_provider_finishes(pool: PgPool) {
    let (_, api_server) = start_server(pool.clone()).await;
    let release = Arc::new(tokio::sync::Notify::new());
    let provider_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let provider_address = provider_listener.local_addr().unwrap();
    let provider_release = release.clone();
    let provider = tokio::spawn(async move {
        axum::serve(provider_listener, Router::new().route("/v1/chat/completions", post(move || {
            let release = provider_release.clone();
            async move {
                axum::response::Response::builder()
                    .header("content-type", "text/event-stream")
                    .body(axum::body::Body::from_stream(async_stream::stream! {
                        yield Ok::<_, std::convert::Infallible>(bytes::Bytes::from_static(b"data: {\"choices\":[{\"delta\":{\"content\":\"hello\"}}]}\n\n"));
                        release.notified().await;
                        yield Ok(bytes::Bytes::from_static(b"data: [DONE]\n\n"));
                    }))
                    .unwrap()
            }
        }))).await.unwrap();
    });
    let config = AgentProviderConfig::from_values(
        |name| match name {
            "LLM_BASE_URL" => Some(format!("http://{provider_address}/v1")),
            _ => None,
        },
        Some(secrecy::SecretString::from("test-key")),
    )
    .unwrap()
    .unwrap();
    let repository = AttricatRepository::system(pool.clone())
        .for_workspace(BOOTSTRAP_WORKSPACE_ID.parse().unwrap());
    let conversation = repository
        .create_conversation(Some(BOOTSTRAP_OWNER_ID.parse().unwrap()), "streamed")
        .await
        .unwrap();
    let run = repository
        .create_agent_run_for_user(
            conversation.id,
            BOOTSTRAP_OWNER_ID.parse().unwrap(),
            config.base_url.as_str(),
            &config.model,
        )
        .await
        .unwrap();
    let client = api::agent_provider::OpenAiCompatibleClient::new(&config).unwrap();
    let store: Arc<dyn api::storage::ObjectStore> = Arc::new(FakeObjectStore::available());
    let worker_repository = repository.clone();
    let worker = tokio::spawn(async move {
        api::agent_runner::run(&worker_repository, &client, &store, run.id, conversation.id).await
    });
    timeout(Duration::from_secs(3), async {
        loop {
            if repository
                .agent_run_events_after(run.id, -1)
                .await
                .unwrap()
                .iter()
                .any(|event| {
                    event.event_type == "message_delta" && event.payload == json!({"text":"hello"})
                })
            {
                break;
            }
            sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("first delta should be visible before provider completion");
    assert!(!worker.is_finished());
    release.notify_one();
    timeout(Duration::from_secs(3), worker)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    api_server.abort();
    provider.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn agent_run_timeout_is_durably_failed_without_provider_details(pool: PgPool) {
    let (base_url, api_server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    let conversation: Value = client
        .post(format!("{base_url}/agent/conversations"))
        .json(&json!({"title": "timeout test"}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let provider_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let provider_address = provider_listener.local_addr().unwrap();
    let provider_server = tokio::spawn(async move {
        axum::serve(
            provider_listener,
            Router::new().route("/v1/chat/completions", post(slow_provider)),
        )
        .await
        .unwrap();
    });
    let config = AgentProviderConfig::from_values(
        |name| match name {
            "LLM_BASE_URL" => Some(format!("http://{provider_address}/v1")),
            "LLM_RUN_TIMEOUT_SECONDS" => Some("1".to_owned()),
            _ => None,
        },
        Some(secrecy::SecretString::from("test-key")),
    )
    .unwrap()
    .unwrap();
    let workspace_id = BOOTSTRAP_WORKSPACE_ID.parse::<Uuid>().unwrap();
    let user_id = BOOTSTRAP_OWNER_ID.parse::<Uuid>().unwrap();
    let repository = AttricatRepository::system(pool.clone()).for_workspace(workspace_id);
    let task_repository =
        AttricatRepository::new(pool, support::BOOTSTRAP_WORKSPACE_ID.parse().unwrap());
    let handler = agent_worker::AgentTaskHandler::new(
        task_repository.clone(),
        config.clone(),
        Arc::new(FakeObjectStore::available()),
    );
    let run = repository
        .create_agent_run_for_user(
            conversation["id"].as_str().unwrap().parse().unwrap(),
            user_id,
            config.base_url.as_str(),
            &config.model,
        )
        .await
        .unwrap();
    let task = task_repository
        .claim_task("agent-timeout-test", Duration::from_secs(30))
        .await
        .unwrap()
        .expect("agent run creation atomically enqueues a task");
    handler.handle(task).await.unwrap();

    let timed_out_run = timeout(Duration::from_secs(5), async {
        loop {
            let run = repository.get_agent_run(run.id).await.unwrap();
            if run.status == AgentRunStatus::Failed {
                break run;
            }
            sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("run should fail before the test deadline");
    assert_eq!(timed_out_run.error_code.as_deref(), Some("run_timeout"));
    assert_eq!(
        timed_out_run.error_message.as_deref(),
        Some("agent run exceeded configured timeout")
    );
    assert!(timed_out_run.finished_at.is_some());
    // The initiator is told in their inbox, linked to the conversation.
    let inbox = repository
        .list_notifications(user_id, false, None, 10)
        .await
        .unwrap();
    assert_eq!(inbox.len(), 1);
    assert_eq!(inbox[0].kind, "agent.run_failed");
    assert_eq!(inbox[0].data["error_code"], "run_timeout");
    assert_eq!(
        inbox[0].subject,
        Some(NotificationSubject {
            kind: NotificationSubjectKind::AgentConversation,
            id: run.conversation_id,
        })
    );
    let events = repository.agent_run_events_after(run.id, -1).await.unwrap();
    assert!(events.iter().any(|event| {
        event.event_type == "error"
            && event.payload
                == json!({"code":"run_timeout","message":"agent run exceeded configured timeout"})
    }));
    assert!(events.iter().any(|event| {
        event.event_type == "terminal"
            && event.payload == json!({"status":"failed","code":"run_timeout"})
    }));
    assert!(events.iter().all(|event| {
        !event
            .payload
            .to_string()
            .contains(&provider_address.to_string())
    }));
    api_server.abort();
    provider_server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn record_conversation_mutations_uploads_and_events_require_record_read(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let owner = authenticated_client();
    let blueprint = create_blueprint(
        &owner,
        &base_url,
        "format_version: 1\ncode: conversation_access\nname: Conversation access\nkind: record\nviews:\n  dropdown_option:\n    type: dropdown_option\n    fields: [title]\nattributes:\n  - code: title\n    value_type: string",
    )
    .await;
    let record = create_record(&owner, &base_url, &blueprint).await;
    let conversation: Value = owner
        .post(format!("{base_url}/agent/conversations"))
        .json(&json!({"record_id": record["id"], "title": "Private discussion"}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let conversation_id = conversation["id"]
        .as_str()
        .unwrap()
        .parse::<Uuid>()
        .unwrap();
    let workspace = BOOTSTRAP_WORKSPACE_ID.parse::<Uuid>().unwrap();
    let run_id = Uuid::new_v4();
    sqlx::query("INSERT INTO agent_runs (id, workspace_id, conversation_id, origin, status, provider_base_url, model) VALUES ($1, $2, $3, 'interactive', 'awaiting_approval', 'https://provider.test/v1', 'test')")
        .bind(run_id).bind(workspace).bind(conversation_id).execute(&pool).await.unwrap();
    let call_id = Uuid::new_v4();
    sqlx::query("INSERT INTO agent_tool_calls (id, run_id, sequence, tool_name, arguments, state) VALUES ($1, $2, 0, 'test', '{}', 'pending_approval')")
        .bind(call_id).bind(run_id).execute(&pool).await.unwrap();

    let actor = Uuid::new_v4();
    sqlx::query("INSERT INTO users (id, email) VALUES ($1, $2)")
        .bind(actor)
        .bind(format!("{actor}@example.test"))
        .execute(&pool)
        .await
        .unwrap();
    let membership = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO workspace_memberships (id, workspace_id, user_id) VALUES ($1, $2, $3)",
    )
    .bind(membership)
    .bind(workspace)
    .bind(actor)
    .execute(&pool)
    .await
    .unwrap();
    let repository = AttricatRepository::system(pool.clone()).for_workspace(workspace);
    let role = repository
        .create_workspace_role(
            BOOTSTRAP_OWNER_ID.parse().unwrap(),
            workspace,
            "conversation-agent-only",
            &["agents.run".to_owned()],
        )
        .await
        .unwrap();
    repository
        .grant_workspace_member_role(
            BOOTSTRAP_OWNER_ID.parse().unwrap(),
            workspace,
            membership,
            role,
            "workspace",
            workspace,
        )
        .await
        .unwrap();
    let client = reqwest::Client::builder()
        .default_headers(reqwest::header::HeaderMap::from_iter([
            (
                "x-attricat-user-id".parse().unwrap(),
                actor.to_string().parse().unwrap(),
            ),
            (
                "x-attricat-workspace-id".parse().unwrap(),
                workspace.to_string().parse().unwrap(),
            ),
        ]))
        .build()
        .unwrap();
    let conversation_url = format!("{base_url}/agent/conversations/{conversation_id}");
    let rename = client
        .patch(&conversation_url)
        .json(&json!({"title": "Changed"}))
        .send()
        .await
        .unwrap();
    assert_eq!(rename.status(), reqwest::StatusCode::FORBIDDEN);
    let delete = client.delete(&conversation_url).send().await.unwrap();
    assert_eq!(delete.status(), reqwest::StatusCode::FORBIDDEN);
    let upload = client
        .post(format!("{conversation_url}/uploads"))
        .multipart(Form::new().part("file", Part::bytes(b"hello".to_vec()).file_name("note.txt")))
        .send()
        .await
        .unwrap();
    assert_eq!(upload.status(), reqwest::StatusCode::FORBIDDEN);
    let events = client
        .get(format!("{base_url}/agent/runs/{run_id}/events"))
        .send()
        .await
        .unwrap();
    assert_eq!(events.status(), reqwest::StatusCode::FORBIDDEN);
    let approvals: Value = client
        .get(format!("{base_url}/agent/approvals"))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(approvals, json!([]));
    let scoped_approvals = client
        .get(format!(
            "{base_url}/agent/approvals?conversation_id={conversation_id}"
        ))
        .send()
        .await
        .unwrap();
    assert_eq!(scoped_approvals.status(), reqwest::StatusCode::FORBIDDEN);
    let owner_approvals: Value = owner
        .get(format!("{base_url}/agent/approvals"))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(owner_approvals[0]["id"], call_id.to_string());
    for action in ["approve", "reject"] {
        let decision = client
            .post(format!("{base_url}/agent/tool-calls/{call_id}/{action}"))
            .send()
            .await
            .unwrap();
        assert_eq!(decision.status(), reqwest::StatusCode::FORBIDDEN);
    }
    let unchanged: Value = owner
        .get(&conversation_url)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(unchanged["title"], "Private discussion");
    let renamed: Value = owner
        .patch(&conversation_url)
        .json(&json!({"title": "Owner discussion"}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(renamed["title"], "Owner discussion");
    assert_eq!(
        owner
            .delete(&conversation_url)
            .send()
            .await
            .unwrap()
            .status(),
        reqwest::StatusCode::NO_CONTENT
    );
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn agent_read_tools_enforce_initiator_permissions_and_scopes(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let owner = authenticated_client();
    let blueprint = create_blueprint(
        &owner,
        &base_url,
        "format_version: 1\ncode: agent_scoped\nname: Agent scoped\nkind: record\nviews:\n  dropdown_option:\n    type: dropdown_option\n    fields: [title]\nattributes:\n  - code: title\n    value_type: string",
    )
    .await;
    let record = create_record(&owner, &base_url, &blueprint).await;
    let context: Value = owner
        .post(format!("{base_url}/contexts"))
        .json(&json!({"code": "agent-scoped", "data": {}}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();

    let workspace = BOOTSTRAP_WORKSPACE_ID.parse::<Uuid>().unwrap();
    let actor = Uuid::new_v4();
    let membership = Uuid::new_v4();
    sqlx::query("INSERT INTO users (id, email) VALUES ($1, $2)")
        .bind(actor)
        .bind(format!("{actor}@example.test"))
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO workspace_memberships (id, workspace_id, user_id) VALUES ($1, $2, $3)",
    )
    .bind(membership)
    .bind(workspace)
    .bind(actor)
    .execute(&pool)
    .await
    .unwrap();

    let repository = AttricatRepository::system(pool.clone()).for_workspace(workspace);
    let agent_only = repository
        .create_workspace_role(
            BOOTSTRAP_OWNER_ID.parse().unwrap(),
            workspace,
            "agent-only",
            &["agents.run".to_owned()],
        )
        .await
        .unwrap();
    repository
        .grant_workspace_member_role(
            BOOTSTRAP_OWNER_ID.parse().unwrap(),
            workspace,
            membership,
            agent_only,
            "workspace",
            workspace,
        )
        .await
        .unwrap();

    for (name, arguments) in [
        ("list_blueprints", json!({})),
        ("get_blueprint", json!({"code":"product"})),
        ("list_contexts", json!({})),
        ("get_context", json!({"context_id":context["id"]})),
        ("data_health_summary", json!({})),
        ("list_rule_findings", json!({})),
        ("list_workflow_runs", json!({})),
        ("get_rule_definition", json!({"rule_id":Uuid::new_v4()})),
        (
            "get_workflow_definition",
            json!({"workflow_id":Uuid::new_v4()}),
        ),
        ("list_rule_runs", json!({})),
        ("get_workflow_run", json!({"run_id":Uuid::new_v4()})),
        ("list_extension_operation_runs", json!({})),
        (
            "get_extension_operation_run",
            json!({"run_id":Uuid::new_v4()}),
        ),
        ("list_extension_run_failures", json!({})),
        ("list_extension_delivery_failures", json!({})),
        (
            "list_blueprint_connector_jobs",
            json!({"blueprint_id":Uuid::new_v4()}),
        ),
        ("get_record", json!({"record_id": record["id"]})),
        (
            "get_incoming_relationships",
            json!({"record_id": record["id"]}),
        ),
        (
            "get_record_hierarchy",
            json!({"record_id": record["id"], "field": "parent"}),
        ),
        ("list_reusable_attributes", json!({})),
        ("list_record_comments", json!({"record_id": record["id"]})),
        (
            "validate_rule_definition",
            json!({"definition": "format_version: 1"}),
        ),
        ("data_health_details", json!({"section": "blueprints"})),
        (
            "get_record_context_preview",
            json!({"record_id": record["id"], "context_id": context["id"]}),
        ),
    ] {
        assert!(matches!(
            execute_read(&repository, actor, workspace, name, arguments).await,
            Err(ToolError::Forbidden)
        ));
    }
    // Labels are filtered per record, so an unreadable record is omitted.
    assert_eq!(
        execute_read(
            &repository,
            actor,
            workspace,
            "get_record_labels",
            json!({"record_ids": [record["id"]]}),
        )
        .await
        .unwrap()["items"],
        json!([])
    );

    let scoped_reader = repository
        .create_workspace_role(
            BOOTSTRAP_OWNER_ID.parse().unwrap(),
            workspace,
            "agent-scoped-reader",
            &["records.read".to_owned(), "contexts.read".to_owned()],
        )
        .await
        .unwrap();
    repository
        .grant_workspace_member_role(
            BOOTSTRAP_OWNER_ID.parse().unwrap(),
            workspace,
            membership,
            scoped_reader,
            "record",
            record["id"].as_str().unwrap().parse().unwrap(),
        )
        .await
        .unwrap();
    repository
        .grant_workspace_member_role(
            BOOTSTRAP_OWNER_ID.parse().unwrap(),
            workspace,
            membership,
            scoped_reader,
            "context_subtree",
            context["id"].as_str().unwrap().parse().unwrap(),
        )
        .await
        .unwrap();

    let loaded_record = execute_read(
        &repository,
        actor,
        workspace,
        "get_record",
        json!({"record_id": record["id"]}),
    )
    .await
    .unwrap();
    assert_eq!(loaded_record["id"], record["id"]);
    assert_eq!(loaded_record["values"], json!([]));
    assert_eq!(
        execute_read(&repository, actor, workspace, "list_contexts", json!({}))
            .await
            .unwrap(),
        json!([context])
    );
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn reconciliation_skips_a_file_locked_by_an_attachment_transaction(pool: PgPool) {
    let workspace_id = BOOTSTRAP_WORKSPACE_ID.parse::<Uuid>().unwrap();
    let conversation_id = Uuid::new_v4();
    let message_id = Uuid::new_v4();
    let file_id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO conversations (id, workspace_id, title) VALUES ($1, $2, 'locked attachment')",
    )
    .bind(conversation_id)
    .bind(workspace_id)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO files (id, workspace_id, original_filename, display_filename, mime_type, byte_size, sha256, original_key, status, attachment_expires_at) VALUES ($1, $2, 'report.pdf', 'report.pdf', 'application/pdf', 7, $3, 'files/locked-report.pdf', 'ready', now() - interval '1 second')")
        .bind(file_id)
        .bind(workspace_id)
        .bind("0".repeat(64))
        .execute(&pool)
        .await
        .unwrap();

    // This is the file-locking portion of append_conversation_message_with_attachments.
    // Reconciliation must skip it rather than decide from a stale absence of an attachment.
    let mut attachment = pool.begin().await.unwrap();
    sqlx::query("SELECT id FROM files WHERE id = $1 AND workspace_id = $2 AND deleted_at IS NULL FOR UPDATE")
        .bind(file_id)
        .bind(workspace_id)
        .fetch_one(&mut *attachment)
        .await
        .unwrap();
    sqlx::query("INSERT INTO conversation_messages (id, conversation_id, sequence, role, content) VALUES ($1, $2, 0, 'user', '\"keep it\"')")
        .bind(message_id)
        .bind(conversation_id)
        .execute(&mut *attachment)
        .await
        .unwrap();
    sqlx::query("INSERT INTO conversation_message_attachments (id, workspace_id, message_id, file_id, position) VALUES ($1, $2, $3, $4, 0)")
        .bind(Uuid::new_v4())
        .bind(workspace_id)
        .bind(message_id)
        .bind(file_id)
        .execute(&mut *attachment)
        .await
        .unwrap();

    let worker = FileWorker::new(
        pool.clone(),
        Arc::new(FakeObjectStore::available()),
        WorkerConfig {
            worker_id: "test-worker".into(),
            max_pixels: 1,
            max_attempts: 1,
            delete_grace: Duration::from_secs(60),
        },
    );
    worker.reconcile().await.unwrap();
    attachment.commit().await.unwrap();

    assert!(
        sqlx::query_scalar::<_, Option<chrono::DateTime<chrono::Utc>>>(
            "SELECT deleted_at FROM files WHERE id = $1"
        )
        .bind(file_id)
        .fetch_one(&pool)
        .await
        .unwrap()
        .is_none()
    );
    worker.reconcile().await.unwrap();
    assert!(
        sqlx::query_scalar::<_, Option<chrono::DateTime<chrono::Utc>>>(
            "SELECT deleted_at FROM files WHERE id = $1"
        )
        .bind(file_id)
        .fetch_one(&pool)
        .await
        .unwrap()
        .is_none()
    );
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn reconciliation_first_rejects_deleted_and_cross_tenant_attachments(pool: PgPool) {
    let workspace_id = BOOTSTRAP_WORKSPACE_ID.parse::<Uuid>().unwrap();
    let other_workspace_id = Uuid::new_v4();
    let conversation_id = Uuid::new_v4();
    let other_conversation_id = Uuid::new_v4();
    let deleted_file_id = Uuid::new_v4();
    let live_file_id = Uuid::new_v4();
    sqlx::query("INSERT INTO workspaces (id, slug, name, login_identifier) VALUES ($1, 'attachment-other', 'Attachment other', 'attachment-other.local')")
        .bind(other_workspace_id).execute(&pool).await.unwrap();
    for (id, workspace, title) in [
        (conversation_id, workspace_id, "local"),
        (other_conversation_id, other_workspace_id, "other"),
    ] {
        sqlx::query("INSERT INTO conversations (id, workspace_id, title) VALUES ($1, $2, $3)")
            .bind(id)
            .bind(workspace)
            .bind(title)
            .execute(&pool)
            .await
            .unwrap();
    }
    for (id, expires_at) in [
        (deleted_file_id, "now() - interval '1 second'"),
        (live_file_id, "now() + interval '1 hour'"),
    ] {
        sqlx::query(AssertSqlSafe(format!("INSERT INTO files (id, workspace_id, original_filename, display_filename, mime_type, byte_size, sha256, original_key, status, attachment_expires_at) VALUES ($1, $2, 'report.pdf', 'report.pdf', 'application/pdf', 7, $3, 'files/{id}', 'ready', {expires_at})")))
            .bind(id).bind(workspace_id).bind("0".repeat(64)).execute(&pool).await.unwrap();
    }
    let worker = FileWorker::new(
        pool.clone(),
        Arc::new(FakeObjectStore::available()),
        WorkerConfig {
            worker_id: "test-worker".into(),
            max_pixels: 1,
            max_attempts: 1,
            delete_grace: Duration::from_secs(60),
        },
    );
    worker.reconcile().await.unwrap();

    let repository = AttricatRepository::system(pool.clone()).for_workspace(workspace_id);
    assert!(matches!(
        repository
            .append_conversation_message_with_attachments(
                conversation_id,
                None,
                "user",
                json!("too late"),
                &[deleted_file_id]
            )
            .await,
        Err(RepositoryError::NotFound("file"))
    ));
    let other_repository =
        AttricatRepository::system(pool.clone()).for_workspace(other_workspace_id);
    assert!(matches!(
        other_repository
            .append_conversation_message_with_attachments(
                other_conversation_id,
                None,
                "user",
                json!("not ours"),
                &[live_file_id]
            )
            .await,
        Err(RepositoryError::NotFound("file"))
    ));
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*) FROM conversation_message_attachments WHERE file_id = ANY($1)"
        )
        .bind(&[deleted_file_id, live_file_id][..])
        .fetch_one(&pool)
        .await
        .unwrap(),
        0
    );
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn standalone_conversation_upload_survives_reconciliation_until_attached(pool: PgPool) {
    let store = Arc::new(FakeObjectStore::available());
    let (base_url, server) = start_server_with_object_store(pool.clone(), store.clone()).await;
    let client = authenticated_client();
    let conversation: Value = client
        .post(format!("{base_url}/agent/conversations"))
        .json(&json!({"title": "Upload retention"}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let conversation_id = conversation["id"]
        .as_str()
        .unwrap()
        .parse::<Uuid>()
        .unwrap();
    let upload: Value = client
        .post(format!(
            "{base_url}/agent/conversations/{conversation_id}/uploads"
        ))
        .multipart(
            Form::new().part(
                "file",
                Part::bytes(b"%PDF-1.4\nattachment".to_vec())
                    .file_name("attachment.pdf")
                    .mime_str("application/pdf")
                    .unwrap(),
            ),
        )
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let file_id = upload["files"][0]["id"]
        .as_str()
        .unwrap()
        .parse::<Uuid>()
        .unwrap();

    let worker = FileWorker::new(
        pool.clone(),
        store,
        WorkerConfig {
            worker_id: "test-worker".into(),
            max_pixels: 1,
            max_attempts: 1,
            delete_grace: Duration::from_secs(60),
        },
    );
    worker.reconcile().await.unwrap();
    let deleted_at: Option<chrono::DateTime<chrono::Utc>> =
        sqlx::query_scalar("SELECT deleted_at FROM files WHERE id = $1")
            .bind(file_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(deleted_at.is_none());

    let repository = AttricatRepository::system(pool.clone())
        .for_workspace(BOOTSTRAP_WORKSPACE_ID.parse().unwrap());
    let other_conversation = repository
        .create_conversation(None, "Other conversation")
        .await
        .unwrap();
    assert!(
        repository
            .submit_agent_message(
                other_conversation.id,
                BOOTSTRAP_OWNER_ID.parse().unwrap(),
                json!("Steal attachment"),
                &[file_id],
                "https://provider.test/v1",
                "test"
            )
            .await
            .is_err()
    );
    assert!(
        repository
            .conversation_messages(other_conversation.id)
            .await
            .unwrap()
            .is_empty()
    );
    let unrelated_file = Uuid::new_v4();
    sqlx::query("INSERT INTO files (id, workspace_id, original_filename, display_filename, mime_type, byte_size, sha256, original_key, status) VALUES ($1, $2, 'private.pdf', 'private.pdf', 'application/pdf', 7, $3, 'files/private.pdf', 'ready')")
        .bind(unrelated_file)
        .bind(BOOTSTRAP_WORKSPACE_ID.parse::<Uuid>().unwrap())
        .bind("0".repeat(64))
        .execute(&pool).await.unwrap();
    assert!(
        repository
            .submit_agent_message(
                conversation_id,
                BOOTSTRAP_OWNER_ID.parse().unwrap(),
                json!("Unrelated file"),
                &[unrelated_file],
                "https://provider.test/v1",
                "test"
            )
            .await
            .is_err()
    );
    let other_user = Uuid::new_v4();
    sqlx::query("INSERT INTO users (id, email) VALUES ($1, 'another-agent@example.test')")
        .bind(other_user)
        .execute(&pool)
        .await
        .unwrap();
    assert!(
        repository
            .submit_agent_message(
                conversation_id,
                other_user,
                json!("Another user's upload"),
                &[file_id],
                "https://provider.test/v1",
                "test"
            )
            .await
            .is_err()
    );
    repository
        .submit_agent_message(
            conversation_id,
            BOOTSTRAP_OWNER_ID.parse().unwrap(),
            json!("Read the attachment"),
            &[file_id],
            "https://provider.test/v1",
            "test",
        )
        .await
        .unwrap();
    assert!(
        sqlx::query_scalar::<_, Option<chrono::DateTime<chrono::Utc>>>(
            "SELECT attachment_expires_at FROM files WHERE id = $1",
        )
        .bind(file_id)
        .fetch_one(&pool)
        .await
        .unwrap()
        .is_none()
    );

    assert!(worker.run_once().await.unwrap());
    let messages: Value = client
        .get(format!(
            "{base_url}/agent/conversations/{conversation_id}/messages"
        ))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(messages[0]["attachments"][0]["id"], file_id.to_string());
    assert_eq!(messages[0]["attachments"][0]["status"], "ready");

    let never_attached: Value = client
        .post(format!(
            "{base_url}/agent/conversations/{conversation_id}/uploads"
        ))
        .multipart(
            Form::new().part(
                "file",
                Part::bytes(b"%PDF-1.4\nnever attached".to_vec())
                    .file_name("never-attached.pdf")
                    .mime_str("application/pdf")
                    .unwrap(),
            ),
        )
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let never_attached_id = never_attached["files"][0]["id"]
        .as_str()
        .unwrap()
        .parse::<Uuid>()
        .unwrap();
    sqlx::query(
        "UPDATE files SET attachment_expires_at = now() - interval '1 second' WHERE id = $1",
    )
    .bind(never_attached_id)
    .execute(&pool)
    .await
    .unwrap();
    worker.reconcile().await.unwrap();
    assert!(
        sqlx::query_scalar::<_, Option<chrono::DateTime<chrono::Utc>>>(
            "SELECT deleted_at FROM files WHERE id = $1",
        )
        .bind(never_attached_id)
        .fetch_one(&pool)
        .await
        .unwrap()
        .is_some()
    );
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn agent_http_limits_accept_the_boundary_and_reject_the_next_value(pool: PgPool) {
    let (base_url, server) = start_server(pool).await;
    let client = authenticated_client();
    let accepted = client
        .post(format!("{base_url}/agent/conversations"))
        .json(&json!({"title": "x".repeat(512)}))
        .send()
        .await
        .unwrap();
    assert_eq!(accepted.status(), StatusCode::CREATED);
    let conversation: Value = accepted.json().await.unwrap();
    let oversized_title = client
        .post(format!("{base_url}/agent/conversations"))
        .json(&json!({"title": "x".repeat(513)}))
        .send()
        .await
        .unwrap();
    assert_eq!(oversized_title.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let message_url = format!(
        "{base_url}/agent/conversations/{}/messages",
        conversation["id"].as_str().unwrap()
    );
    let message_at_limit = client
        .post(&message_url)
        .json(&json!({"content": "x".repeat(32 * 1024)}))
        .send()
        .await
        .unwrap();
    assert_eq!(message_at_limit.status(), StatusCode::SERVICE_UNAVAILABLE);
    let oversized_message = client
        .post(&message_url)
        .json(&json!({"content": "x".repeat(32 * 1024 + 1)}))
        .send()
        .await
        .unwrap();
    assert_eq!(oversized_message.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let attachments_at_limit = client
        .post(&message_url)
        .json(&json!({
            "content": "",
            "attachment_ids": (0..16).map(|_| Uuid::new_v4()).collect::<Vec<_>>(),
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(
        attachments_at_limit.status(),
        StatusCode::SERVICE_UNAVAILABLE
    );
    let oversized_attachments = client
        .post(&message_url)
        .json(&json!({
            "content": "",
            "attachment_ids": (0..17).map(|_| Uuid::new_v4()).collect::<Vec<_>>(),
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(
        oversized_attachments.status(),
        StatusCode::UNPROCESSABLE_ENTITY
    );
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn agent_message_requires_a_configured_provider(pool: PgPool) {
    let (base_url, server) = start_server(pool).await;
    let client = authenticated_client();
    let conversation: Value = client
        .post(format!("{base_url}/agent/conversations"))
        .json(&json!({}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let response = client
        .post(format!(
            "{base_url}/agent/conversations/{}/messages",
            conversation["id"].as_str().unwrap()
        ))
        .json(&json!({"content":"hello"}))
        .send()
        .await
        .unwrap();
    let status = response.status();
    let response: Value = response.json().await.unwrap();
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{response}");
    assert_eq!(response["error"]["code"], "service_unavailable");
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn startup_recovery_only_interrupts_expired_agent_tasks(pool: PgPool) {
    use api::task_queue::{TaskInsert, TaskKind};

    let repository = AttricatRepository::new(
        pool.clone(),
        support::BOOTSTRAP_WORKSPACE_ID.parse().unwrap(),
    );
    let workspace_id = BOOTSTRAP_WORKSPACE_ID.parse::<Uuid>().unwrap();
    let conversation_id = Uuid::new_v4();
    sqlx::query("INSERT INTO conversations (id, workspace_id, title) VALUES ($1, $2, 'recovery')")
        .bind(conversation_id)
        .bind(workspace_id)
        .execute(&pool)
        .await
        .unwrap();
    for expired in [false, true] {
        let run_id = Uuid::new_v4();
        sqlx::query("INSERT INTO agent_runs (id,workspace_id,conversation_id,origin,status,provider_base_url,model,started_at) VALUES ($1,$2,$3,'interactive','running','https://provider.test','test',now())")
            .bind(run_id).bind(workspace_id).bind(conversation_id).execute(&pool).await.unwrap();
        let mut tx = pool.begin().await.unwrap();
        repository
            .enqueue_task(
                &mut tx,
                TaskInsert {
                    workspace_id,
                    kind: TaskKind::AgentRunV1,
                    subject_id: run_id,
                    generation: 0,
                    payload: json!({"agent_run_id": run_id.to_string()}),
                    correlation_id: None,
                    causation_id: None,
                },
            )
            .await
            .unwrap();
        tx.commit().await.unwrap();
        let task = repository
            .claim_task("agent-worker", Duration::from_secs(60))
            .await
            .unwrap()
            .unwrap();
        if expired {
            sqlx::query("UPDATE tasks SET lease_until=now()-interval '1 second' WHERE id=$1")
                .bind(task.id)
                .execute(&pool)
                .await
                .unwrap();
        }
    }

    repository.recover_interrupted_agent_runs().await.unwrap();
    let statuses: Vec<String> =
        sqlx::query_scalar("SELECT status FROM agent_runs ORDER BY created_at")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert!(statuses.contains(&"running".to_owned()));
    assert!(statuses.contains(&"failed".to_owned()));
    let recovered: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM tasks WHERE kind='agent_run.v1' AND status='succeeded'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(recovered, 1);
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn read_only_runs_offer_no_mutations_and_refuse_one_named_anyway(pool: PgPool) {
    let (_, api_server) = start_server(pool.clone()).await;
    let offered = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let provider_offered = offered.clone();
    let provider_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let provider_address = provider_listener.local_addr().unwrap();
    let provider = tokio::spawn(async move {
        axum::serve(
            provider_listener,
            Router::new().route(
                "/v1/chat/completions",
                post(move |axum::Json(request): axum::Json<Value>| {
                    let offered = provider_offered.clone();
                    async move {
                        *offered.lock().unwrap() = request["tools"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .map(|tool| tool["function"]["name"].as_str().unwrap().to_owned())
                            .collect();
                        axum::response::Response::builder()
                            .header("content-type", "text/event-stream")
                            .body(axum::body::Body::from(format!(
                                "data: {{\"choices\":[{{\"delta\":{{\"tool_calls\":[{{\"index\":0,\"id\":\"call_1\",\"type\":\"function\",\"function\":{{\"name\":\"delete_record\",\"arguments\":\"{{\\\"record_id\\\":\\\"{}\\\"}}\"}}}}]}}}}]}}\n\ndata: [DONE]\n\n",
                                Uuid::new_v4()
                            )))
                            .unwrap()
                    }
                }),
            ),
        )
        .await
        .unwrap();
    });
    let mut config = AgentProviderConfig::from_values(
        |name| match name {
            "LLM_BASE_URL" => Some(format!("http://{provider_address}/v1")),
            _ => None,
        },
        Some(secrecy::SecretString::from("test-key")),
    )
    .unwrap()
    .unwrap();
    config.read_only = true;
    let repository = AttricatRepository::system(pool.clone())
        .for_workspace(BOOTSTRAP_WORKSPACE_ID.parse().unwrap());
    let conversation = repository
        .create_conversation(Some(BOOTSTRAP_OWNER_ID.parse().unwrap()), "demo")
        .await
        .unwrap();
    let run = repository
        .create_agent_run_for_user(
            conversation.id,
            BOOTSTRAP_OWNER_ID.parse().unwrap(),
            config.base_url.as_str(),
            &config.model,
        )
        .await
        .unwrap();
    let client = api::agent_provider::OpenAiCompatibleClient::new(&config).unwrap();
    let store: Arc<dyn api::storage::ObjectStore> = Arc::new(FakeObjectStore::available());
    api::agent_runner::run(&repository, &client, &store, run.id, conversation.id)
        .await
        .unwrap();

    let offered = offered.lock().unwrap().clone();
    assert!(offered.iter().any(|name| name == "get_record"));
    for name in &offered {
        assert!(
            matches!(
                api::agent_tools::kind(name),
                Ok(api::agent_tools::ToolKind::Read)
            ),
            "{name} was offered to a read-only run"
        );
    }
    let run = repository.get_agent_run(run.id).await.unwrap();
    assert_eq!(run.status, AgentRunStatus::Failed);
    assert_eq!(run.error_code.as_deref(), Some("unknown_tool"));
    assert!(
        repository
            .pending_agent_tool_calls(Some(conversation.id))
            .await
            .unwrap()
            .is_empty()
    );
    api_server.abort();
    provider.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn agent_counts_stop_at_the_total_cap_and_groups_cover_every_target_blueprint(pool: PgPool) {
    let (base_url, api_server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    let definition = |code: &str, extra: &str| {
        format!(
            "format_version: 1\ncode: {code}\nname: {code}\nkind: record\nviews:\n  dropdown_option:\n    type: dropdown_option\n    fields: [title]\nattributes:\n  - code: title\n    value_type: string{extra}"
        )
    };
    create_blueprint(&client, &base_url, &definition("shelf", "")).await;
    create_blueprint(&client, &base_url, &definition("bin", "")).await;
    create_blueprint(
        &client,
        &base_url,
        &definition("stock", "\n  - code: place\n    value_type: relationship"),
    )
    .await;
    let title = |value: &str| scalar("title", value);
    let shelf = create_record_with(&client, &base_url, "shelf", json!([title("Shelf")])).await;
    let bin = create_record_with(&client, &base_url, "bin", json!([title("Bin")])).await;
    let cap = usize::try_from(SEARCH_TOTAL_COUNT_CAP).unwrap();
    for index in 0..=cap {
        let mut values = vec![title("Stock")];
        match index {
            0 | 1 => values.push(relationship("place", &shelf)),
            2 => values.push(relationship("place", &bin)),
            _ => {}
        }
        create_record_with(&client, &base_url, "stock", json!(values)).await;
    }
    let workspace: Uuid = BOOTSTRAP_WORKSPACE_ID.parse().unwrap();
    let actor: Uuid = BOOTSTRAP_OWNER_ID.parse().unwrap();
    let repository = AttricatRepository::system(pool.clone()).for_workspace(workspace);
    let count =
        |arguments: Value| execute_read(&repository, actor, workspace, "count_records", arguments);
    assert_eq!(
        count(json!({"blueprint": {"code": "stock"}}))
            .await
            .unwrap(),
        json!({"blueprint": "stock", "total_count": SEARCH_TOTAL_COUNT_CAP, "total_count_capped": true})
    );
    // A filter leaves the total under the cap.
    assert_eq!(
        count(json!({"blueprint": {"code": "stock"}, "filters": [{"field": "title", "operator": "eq", "value": "Other"}]}))
            .await
            .unwrap(),
        json!({"blueprint": "stock", "total_count": 0, "total_count_capped": false})
    );
    // Group counts are exact, over every blueprint the field may link to.
    let grouped = count(json!({"blueprint": {"code": "stock"}, "group_by": "place"}))
        .await
        .unwrap();
    assert_eq!(grouped["total_count"], SEARCH_TOTAL_COUNT_CAP + 1);
    assert_eq!(grouped["total_count_capped"], false);
    assert_eq!(grouped["ungrouped_count"], SEARCH_TOTAL_COUNT_CAP - 2);
    assert_eq!(grouped["groups"][0]["target_id"], shelf["id"]);
    assert_eq!(grouped["groups"][0]["count"], 2);
    assert_eq!(grouped["groups"][1]["target_id"], bin["id"]);
    assert_eq!(grouped["groups"][1]["count"], 1);
    api_server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn agent_finds_a_named_record_and_counts_what_links_to_it(pool: PgPool) {
    let (base_url, api_server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    let category = create_blueprint(
        &client,
        &base_url,
        "format_version: 1\ncode: category\nname: Categories\ndescription: 'Product groupings, such as Basic tools'\nkind: record\nviews:\n  dropdown_option:\n    type: dropdown_option\n    fields: [title]\nattributes:\n  - code: title\n    value_type: string",
    )
    .await;
    let product = create_blueprint(
        &client,
        &base_url,
        "format_version: 1\ncode: product\nname: Products\nkind: record\nviews:\n  dropdown_option:\n    type: dropdown_option\n    fields: [title]\nattributes:\n  - code: title\n    value_type: string\n  - code: category\n    description: Where the product is shelved\n    value_type: relationship\n    target_blueprint: category",
    )
    .await;
    let create = |blueprint: &Value, values: Value| {
        let request = client.post(format!("{base_url}/v1/records")).json(&json!({
            "blueprint": {"code": blueprint["blueprint"]["code"], "version": blueprint["blueprint"]["version"]},
            "values": values,
        }));
        async move {
            request
                .send()
                .await
                .unwrap()
                .error_for_status()
                .unwrap()
                .json::<Value>()
                .await
                .unwrap()
        }
    };
    let title = |value: &str| json!({"kind":"scalar","attribute_code":"title","context_id":null,"value":value});
    // A product whose own title contains the words ranks below the category.
    let basic = create(&category, json!([title("Basic tools")])).await;
    let power = create(&category, json!([title("Power tools")])).await;
    for (name, target) in [
        ("Hammer", &basic),
        ("Screwdriver", &basic),
        ("Basic tools starter kit", &basic),
        ("Drill", &power),
    ] {
        create(
            &product,
            json!([title(name), {"kind":"relationship","attribute_code":"category","context_id":null,"target_record_id":target["id"]}]),
        )
        .await;
    }
    let workspace: Uuid = BOOTSTRAP_WORKSPACE_ID.parse().unwrap();
    let actor: Uuid = BOOTSTRAP_OWNER_ID.parse().unwrap();
    let repository = AttricatRepository::system(pool.clone()).for_workspace(workspace);

    // Search syntax in the name is matched as plain words.
    let found = execute_read(
        &repository,
        actor,
        workspace,
        "find_records",
        json!({"text": "basic: tools*"}),
    )
    .await
    .unwrap();
    assert_eq!(found["total_matches"], 2);
    assert_eq!(found["truncated"], false);
    assert_eq!(found["items"][0]["id"], basic["id"]);
    assert_eq!(found["items"][0]["blueprint_code"], "category");
    assert_eq!(found["items"][0]["display"]["default"], "Basic tools");
    assert_eq!(found["items"][1]["blueprint_code"], "product");

    let linked = execute_read(
        &repository,
        actor,
        workspace,
        "search_records",
        json!({
            "blueprint": {"code": "product"},
            "relationship_filters": [{"field": "category", "selected_target_ids": [basic["id"]]}],
            "page": {"size": 1},
        }),
    )
    .await
    .unwrap();
    // The total covers every match, not only the returned page.
    assert_eq!(linked["items"].as_array().unwrap().len(), 1);
    assert_eq!(linked["total_count"], 3);
    assert_eq!(linked["total_count_capped"], false);

    let count =
        |arguments: Value| execute_read(&repository, actor, workspace, "count_records", arguments);
    let counted = count(json!({
        "blueprint": {"code": "product"},
        "relationship_filters": [{"field": "category", "selected_target_ids": [basic["id"]]}],
    }))
    .await
    .unwrap();
    assert_eq!(
        counted,
        json!({"blueprint": "product", "total_count": 3, "total_count_capped": false})
    );
    // A product without a category counts as ungrouped.
    create(&product, json!([title("Loose part")])).await;
    let grouped = count(json!({"blueprint": {"code": "product"}, "group_by": "category"}))
        .await
        .unwrap();
    assert_eq!(grouped["total_count"], 5);
    assert_eq!(grouped["ungrouped_count"], 1);
    assert_eq!(grouped["groups_truncated"], false);
    assert_eq!(grouped["groups"][0]["target_id"], basic["id"]);
    assert_eq!(grouped["groups"][0]["display"]["default"], "Basic tools");
    assert_eq!(grouped["groups"][0]["count"], 3);
    assert_eq!(grouped["groups"][1]["target_id"], power["id"]);
    assert_eq!(grouped["groups"][1]["count"], 1);
    // Filters and text queries narrow the groups and the totals.
    let filtered = count(json!({
        "blueprint": {"code": "product"},
        "group_by": "category",
        "filters": [{"field": "title", "operator": "contains", "value": "er"}],
    }))
    .await
    .unwrap();
    assert_eq!(filtered["total_count"], 3);
    assert_eq!(filtered["ungrouped_count"], 0);
    assert_eq!(filtered["groups"].as_array().unwrap().len(), 1);
    assert_eq!(filtered["groups"][0]["target_id"], basic["id"]);
    assert_eq!(filtered["groups"][0]["count"], 3);
    let searched =
        count(json!({"blueprint": {"code": "product"}, "group_by": "category", "query": "Drill"}))
            .await
            .unwrap();
    assert_eq!(searched["total_count"], 1);
    assert_eq!(searched["groups"][0]["target_id"], power["id"]);
    let limited =
        count(json!({"blueprint": {"code": "product"}, "group_by": "category", "group_limit": 1}))
            .await
            .unwrap();
    assert_eq!(limited["groups"].as_array().unwrap().len(), 1);
    assert_eq!(limited["groups"][0]["target_id"], basic["id"]);
    assert_eq!(limited["groups_truncated"], true);
    assert_eq!(limited["total_count"], 5);
    assert_eq!(limited["ungrouped_count"], 1);
    // A target the user can't read is omitted, but its sources are still linked.
    let reader_role = create_role(
        &pool,
        "category_reader",
        &[Permission::RecordsRead.as_str()],
    )
    .await;
    let (reader, membership) = add_workspace_user(&pool).await;
    let basic_id: Uuid = basic["id"].as_str().unwrap().parse().unwrap();
    grant_role(&pool, membership, reader_role, GrantScope::Record(basic_id)).await;
    let product_id: Uuid = product["blueprint"]["id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    grant_role(
        &pool,
        membership,
        reader_role,
        GrantScope::BlueprintFamily(product_id),
    )
    .await;
    let restricted = repository
        .relationship_target_groups(
            product_id,
            None,
            RecordMatching::ALL,
            "category",
            &[category["blueprint"]["id"]
                .as_str()
                .unwrap()
                .parse()
                .unwrap()],
            repository
                .search_context("default")
                .await
                .unwrap()
                .unwrap()
                .requested_id(),
            reader,
            workspace,
            20,
        )
        .await
        .unwrap();
    assert_eq!(restricted.groups, [(basic_id, 3)]);
    assert!(!restricted.truncated);
    assert_eq!(restricted.total, 5);
    assert_eq!(restricted.linked, 4);
    let error = count(json!({"blueprint": {"code": "product"}, "group_by": "title"}))
        .await
        .unwrap_err()
        .to_string();
    assert!(error.contains("it has: category"), "{error}");

    // A search on a field that does not fit names what the blueprint offers
    // at that point of the path.
    let product_fields =
        "product has relationship fields: category -> category; attributes: title (string)";
    for (arguments, hint) in [
        (
            json!({"blueprint": {"code": "product"}, "filters": [{"field": "categry.title", "operator": "eq", "value": "x"}]}),
            product_fields,
        ),
        (
            json!({"blueprint": {"code": "product"}, "filters": [{"field": "colour", "operator": "eq", "value": "red"}]}),
            product_fields,
        ),
        (
            json!({"blueprint": {"code": "product"}, "relationship_filters": [{"field": "category.title", "selected_target_ids": [basic["id"]]}]}),
            "category has relationship fields: none; attributes: title (string)",
        ),
        (
            json!({"blueprint": {"code": "product"}, "query": "colour:red"}),
            product_fields,
        ),
        (
            json!({"blueprint": {"code": "product"}, "sort": {"field": "title", "direction": "asc"}}),
            "product table columns: none",
        ),
    ] {
        let error = execute_read(&repository, actor, workspace, "search_records", arguments)
            .await
            .unwrap_err()
            .to_string();
        assert!(error.contains(hint), "{error}");
    }

    // A mistyped blueprint names the blueprints that do exist.
    for (tool, arguments) in [
        ("search_records", json!({"blueprint": {"code": "products"}})),
        ("get_blueprint", json!({"code": "products"})),
    ] {
        let error = execute_read(&repository, actor, workspace, tool, arguments)
            .await
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("blueprint 'products' does not exist"),
            "{error}"
        );
        assert!(error.contains("product (Products)"), "{error}");
        assert!(error.contains("category (Categories)"), "{error}");
    }

    // Every run's system prompt maps blueprints to the blueprints they link to.
    let system_prompt = Arc::new(std::sync::Mutex::new(String::new()));
    let provider_prompt = system_prompt.clone();
    let provider_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let provider_address = provider_listener.local_addr().unwrap();
    let provider = tokio::spawn(async move {
        axum::serve(
            provider_listener,
            Router::new().route(
                "/v1/chat/completions",
                post(move |axum::Json(request): axum::Json<Value>| {
                    *provider_prompt.lock().unwrap() =
                        request["messages"][0]["content"].as_str().unwrap().to_owned();
                    async {
                        axum::response::Response::builder()
                            .header("content-type", "text/event-stream")
                            .body(axum::body::Body::from(
                                "data: {\"choices\":[{\"delta\":{\"content\":\"3\"}}]}\n\ndata: [DONE]\n\n",
                            ))
                            .unwrap()
                    }
                }),
            ),
        )
        .await
        .unwrap();
    });
    let config = AgentProviderConfig::from_values(
        |name| match name {
            "LLM_BASE_URL" => Some(format!("http://{provider_address}/v1")),
            _ => None,
        },
        Some(secrecy::SecretString::from("test-key")),
    )
    .unwrap()
    .unwrap();
    let conversation = repository
        .create_conversation(Some(actor), "categories")
        .await
        .unwrap();
    let run = repository
        .create_agent_run_for_user(
            conversation.id,
            actor,
            config.base_url.as_str(),
            &config.model,
        )
        .await
        .unwrap();
    let provider_client = api::agent_provider::OpenAiCompatibleClient::new(&config).unwrap();
    let store: Arc<dyn api::storage::ObjectStore> = Arc::new(FakeObjectStore::available());
    api::agent_runner::run(
        &repository,
        &provider_client,
        &store,
        run.id,
        conversation.id,
    )
    .await
    .unwrap();
    let system_prompt = system_prompt.lock().unwrap().clone();
    assert!(
        system_prompt
            .contains("product (Products): category -> category (Where the product is shelved);"),
        "{system_prompt}"
    );
    assert!(
        system_prompt.contains(
            "category (Categories) — Product groupings, such as Basic tools: no relationship fields;"
        ),
        "{system_prompt}"
    );
    api_server.abort();
    provider.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn runs_stop_after_the_configured_tool_round_limit(pool: PgPool) {
    let (_, api_server) = start_server(pool.clone()).await;
    let requests = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let provider_requests = requests.clone();
    let provider_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let provider_address = provider_listener.local_addr().unwrap();
    // A model that never stops asking for another read.
    let provider = tokio::spawn(async move {
        axum::serve(
            provider_listener,
            Router::new().route(
                "/v1/chat/completions",
                post(move || {
                    let round = provider_requests.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    async move {
                        axum::response::Response::builder()
                            .header("content-type", "text/event-stream")
                            .body(axum::body::Body::from(format!(
                                "data: {{\"choices\":[{{\"delta\":{{\"tool_calls\":[{{\"index\":0,\"id\":\"call_{round}\",\"type\":\"function\",\"function\":{{\"name\":\"list_blueprints\",\"arguments\":\"{{}}\"}}}}]}}}}]}}\n\ndata: [DONE]\n\n"
                            )))
                            .unwrap()
                    }
                }),
            ),
        )
        .await
        .unwrap();
    });
    let config = AgentProviderConfig::from_values(
        |name| match name {
            "LLM_BASE_URL" => Some(format!("http://{provider_address}/v1")),
            "LLM_MAX_TOOL_ROUNDS" => Some("2".to_owned()),
            _ => None,
        },
        Some(secrecy::SecretString::from("test-key")),
    )
    .unwrap()
    .unwrap();
    let repository = AttricatRepository::system(pool.clone())
        .for_workspace(BOOTSTRAP_WORKSPACE_ID.parse().unwrap());
    let conversation = repository
        .create_conversation(Some(BOOTSTRAP_OWNER_ID.parse().unwrap()), "rounds")
        .await
        .unwrap();
    let run = repository
        .create_agent_run_for_user(
            conversation.id,
            BOOTSTRAP_OWNER_ID.parse().unwrap(),
            config.base_url.as_str(),
            &config.model,
        )
        .await
        .unwrap();
    let client = api::agent_provider::OpenAiCompatibleClient::new(&config).unwrap();
    let store: Arc<dyn api::storage::ObjectStore> = Arc::new(FakeObjectStore::available());
    api::agent_runner::run(&repository, &client, &store, run.id, conversation.id)
        .await
        .unwrap();

    let run = repository.get_agent_run(run.id).await.unwrap();
    assert_eq!(run.status, AgentRunStatus::Failed);
    assert_eq!(run.error_code.as_deref(), Some("tool_limit"));
    assert_eq!(requests.load(std::sync::atomic::Ordering::SeqCst), 2);
    api_server.abort();
    provider.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn conversation_detail_reports_a_read_only_agent(pool: PgPool) {
    let (base_url, server) = start_server_with_config(pool, |state| {
        let mut config = AgentProviderConfig::from_values(
            |_| None,
            Some(secrecy::SecretString::from("test-key")),
        )
        .unwrap()
        .unwrap();
        config.read_only = true;
        state.agent_provider = Some(config);
    })
    .await;
    let client = authenticated_client();
    let conversation: Value = client
        .post(format!("{base_url}/agent/conversations"))
        .json(&json!({"title": "demo"}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let detail: Value = client
        .get(format!(
            "{base_url}/agent/conversations/{}",
            conversation["id"].as_str().unwrap()
        ))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(detail["read_only"], json!(true));
    assert_eq!(detail["title"], json!("demo"));
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn agents_read_attached_documents_and_page_through_them(pool: PgPool) {
    const SPECIFICATION_DOCX: &[u8] =
        include_bytes!("../../../crates/document-text/tests/fixtures/specification.docx");
    const PRICES_XLSX: &[u8] =
        include_bytes!("../../../crates/document-text/tests/fixtures/prices.xlsx");
    const ENCRYPTED_PDF: &[u8] =
        include_bytes!("../../../crates/document-text/tests/fixtures/encrypted.pdf");
    let store = Arc::new(FakeObjectStore::available());
    let (base_url, server) = start_server_with_object_store(pool.clone(), store.clone()).await;
    let client = authenticated_client();
    let conversation: Value = client
        .post(format!("{base_url}/agent/conversations"))
        .json(&json!({"title": "Documents"}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let conversation_id: Uuid = conversation["id"].as_str().unwrap().parse().unwrap();
    let upload = |name: &'static str, mime: &'static str, bytes: &'static [u8]| {
        let client = client.clone();
        let url = format!("{base_url}/agent/conversations/{conversation_id}/uploads");
        async move {
            let upload: Value = client
                .post(url)
                .multipart(
                    Form::new().part(
                        "file",
                        Part::bytes(bytes.to_vec())
                            .file_name(name)
                            .mime_str(mime)
                            .unwrap(),
                    ),
                )
                .send()
                .await
                .unwrap()
                .error_for_status()
                .unwrap()
                .json()
                .await
                .unwrap();
            upload["files"][0]["id"]
                .as_str()
                .unwrap()
                .parse::<Uuid>()
                .unwrap()
        }
    };
    let docx = upload(
        "specification.docx",
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        SPECIFICATION_DOCX,
    )
    .await;
    let xlsx = upload(
        "prices.xlsx",
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        PRICES_XLSX,
    )
    .await;
    let pdf = upload("locked.pdf", "application/pdf", ENCRYPTED_PDF).await;

    // The model reads the Prices sheet in a 12-character window.
    let requests = Arc::new(std::sync::Mutex::new(Vec::<Value>::new()));
    let provider_requests = requests.clone();
    let provider_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let provider_address = provider_listener.local_addr().unwrap();
    let provider = tokio::spawn(async move {
        axum::serve(
            provider_listener,
            Router::new().route(
                "/v1/chat/completions",
                post(move |axum::Json(request): axum::Json<Value>| {
                    let mut requests = provider_requests.lock().unwrap();
                    requests.push(request);
                    let body = if requests.len() == 1 {
                        let arguments = json!({"file_id": xlsx, "section": "prices", "limit": 12}).to_string();
                        format!(
                            "data: {}\n\ndata: [DONE]\n\n",
                            json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call_read","type":"function","function":{"name":"read_file","arguments":arguments}}]}}]})
                        )
                    } else {
                        "data: {\"choices\":[{\"delta\":{\"content\":\"Read.\"}}]}\n\ndata: [DONE]\n\n".to_owned()
                    };
                    async move {
                        axum::response::Response::builder()
                            .header("content-type", "text/event-stream")
                            .body(axum::body::Body::from(body))
                            .unwrap()
                    }
                }),
            ),
        )
        .await
        .unwrap();
    });
    let config = AgentProviderConfig::from_values(
        |name| match name {
            "LLM_BASE_URL" => Some(format!("http://{provider_address}/v1")),
            _ => None,
        },
        Some(secrecy::SecretString::from("test-key")),
    )
    .unwrap()
    .unwrap();
    let workspace: Uuid = BOOTSTRAP_WORKSPACE_ID.parse().unwrap();
    let owner: Uuid = BOOTSTRAP_OWNER_ID.parse().unwrap();
    let repository = AttricatRepository::system(pool.clone()).for_workspace(workspace);
    let run = repository
        .submit_agent_message(
            conversation_id,
            owner,
            json!("What do these say?"),
            &[docx, xlsx, pdf],
            config.base_url.as_str(),
            &config.model,
        )
        .await
        .unwrap();
    let provider_client = api::agent_provider::OpenAiCompatibleClient::new(&config).unwrap();
    let object_store: Arc<dyn api::storage::ObjectStore> = store.clone();
    // The file worker has not run: the text is extracted on demand.
    api::agent_runner::run(
        &repository,
        &provider_client,
        &object_store,
        run.id,
        conversation_id,
    )
    .await
    .unwrap();
    assert_eq!(
        repository.get_agent_run(run.id).await.unwrap().status,
        AgentRunStatus::Completed
    );
    let requests = requests.lock().unwrap().clone();
    assert_eq!(requests.len(), 2);
    let user_message = requests[0]["messages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|message| message["role"] == "user")
        .unwrap()
        .to_string();
    assert!(
        user_message.contains("# Widget specification"),
        "{user_message}"
    );
    assert!(user_message.contains("| Part | Weight |"), "{user_message}");
    assert!(
        user_message.contains("the document has no readable text (encrypted)"),
        "{user_message}"
    );
    let tool_message = requests[1]["messages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|message| message["role"] == "tool")
        .unwrap()
        .to_string();
    assert!(
        tool_message.contains("Contents of prices.xlsx, section prices (characters 0-12 of 66; call read_file with section prices and offset 12 for more)"),
        "{tool_message}"
    );
    assert!(tool_message.contains("## Sheet: P"), "{tool_message}");

    // Once the worker has recorded why a document has no text, read_file
    // reports it before any provider round.
    let worker = FileWorker::new(
        pool.clone(),
        store,
        WorkerConfig {
            worker_id: "document-test-worker".into(),
            max_pixels: 1,
            max_attempts: 1,
            delete_grace: Duration::from_secs(60),
        },
    );
    while worker.run_once().await.unwrap() {}
    let error = execute_read(
        &repository,
        owner,
        workspace,
        "read_file",
        json!({"file_id": pdf}),
    )
    .await
    .unwrap_err();
    assert!(
        matches!(
            error,
            ToolError::Coded {
                code: "document_text_unavailable",
                ..
            }
        ),
        "{error}"
    );
    let read = execute_read(
        &repository,
        owner,
        workspace,
        "read_file",
        json!({"file_id": docx, "section": "body", "offset": 5}),
    )
    .await
    .unwrap();
    assert_eq!(read["section"], json!("body"));
    assert_eq!(read["offset"], json!(5));
    // Another reader's agent cannot read someone else's attachment.
    let reader = member_with_role(
        &pool,
        create_role(&pool, "document_reader", &["records.read"]).await,
    )
    .await;
    let error = execute_read(
        &repository,
        reader,
        workspace,
        "read_file",
        json!({"file_id": docx}),
    )
    .await
    .unwrap_err();
    assert!(matches!(error, ToolError::Forbidden), "{error}");
    server.abort();
    provider.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn smart_fill_reads_attached_documents(pool: PgPool) {
    const SPECIFICATION_PDF: &[u8] =
        include_bytes!("../../../crates/document-text/tests/fixtures/specification.pdf");
    let store = Arc::new(FakeObjectStore::available());
    let (base_url, server) = start_server_with_object_store(pool.clone(), store.clone()).await;
    let client = authenticated_client();
    let blueprint = create_blueprint(&client, &base_url,
        "format_version: 1\ncode: spec_sheet\nname: Spec sheet\nkind: record\nviews:\n  dropdown_option:\n    type: dropdown_option\n    fields: [title]\nattributes:\n  - code: title\n    value_type: string").await;
    let record_id: Uuid = create_record(&client, &base_url, &blueprint).await["id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    let conversation: Value = client
        .post(format!("{base_url}/agent/conversations"))
        .json(&json!({"title": "Fill", "record_id": record_id}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let conversation_id: Uuid = conversation["id"].as_str().unwrap().parse().unwrap();
    let upload: Value = client
        .post(format!(
            "{base_url}/agent/conversations/{conversation_id}/uploads"
        ))
        .multipart(
            Form::new().part(
                "file",
                Part::bytes(SPECIFICATION_PDF.to_vec())
                    .file_name("specification.pdf")
                    .mime_str("application/pdf")
                    .unwrap(),
            ),
        )
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let file_id: Uuid = upload["files"][0]["id"].as_str().unwrap().parse().unwrap();

    let request = Arc::new(std::sync::Mutex::new(Value::Null));
    let provider_request = request.clone();
    let provider_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let provider_address = provider_listener.local_addr().unwrap();
    let provider = tokio::spawn(async move {
        axum::serve(
            provider_listener,
            Router::new().route(
                "/v1/chat/completions",
                post(move |axum::Json(body): axum::Json<Value>| {
                    *provider_request.lock().unwrap() = body;
                    let arguments = json!({"fields": {"title": "Widget specification"}, "explanation": "From the PDF."}).to_string();
                    // Smart fill asks for one complete, non-streamed answer.
                    async move {
                        axum::Json(json!({"choices":[{"message":{"role":"assistant","content":null,"tool_calls":[{"id":"call_fill","type":"function","function":{"name":"propose_record_form_values","arguments":arguments}}]}}]}))
                    }
                }),
            ),
        )
        .await
        .unwrap();
    });
    let config = AgentProviderConfig::from_values(
        |name| match name {
            "LLM_BASE_URL" => Some(format!("http://{provider_address}/v1")),
            _ => None,
        },
        Some(secrecy::SecretString::from("test-key")),
    )
    .unwrap()
    .unwrap();
    let repository = AttricatRepository::system(pool.clone())
        .for_workspace(BOOTSTRAP_WORKSPACE_ID.parse().unwrap());
    let proposal = api::smart_fill::propose_record_form_values(
        &repository,
        store.as_ref(),
        &config,
        BOOTSTRAP_OWNER_ID.parse().unwrap(),
        api::smart_fill::SmartFillRequest {
            record_id,
            context_id: None,
            is_default_context: true,
            content: "Fill the title from the specification".to_owned(),
            conversation_id: Some(conversation_id),
            draft_values: Default::default(),
            attachment_ids: vec![file_id],
            language: None,
        },
    )
    .await
    .unwrap();
    assert_eq!(proposal.fields["title"], "Widget specification");
    let request = request.lock().unwrap().to_string();
    assert!(
        request.contains("Attachment specification.pdf:\\n--- Page 1 ---"),
        "{request}"
    );
    assert!(request.contains("brushed aluminium"), "{request}");
    server.abort();
    provider.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn record_form_runs_propose_draft_values_alongside_every_other_tool(pool: PgPool) {
    let (base_url, api_server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    let blueprint = create_blueprint(&client, &base_url,
        "format_version: 1\ncode: brand\nname: Brand\nkind: record\nviews:\n  dropdown_option:\n    type: dropdown_option\n    fields: [title]\nattributes:\n  - code: title\n    value_type: string\n  - code: founded\n    value_type: integer").await;
    let record_id: Uuid = create_record(&client, &base_url, &blueprint).await["id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    let conversation: Value = client
        .post(format!("{base_url}/agent/conversations"))
        .json(&json!({"title": "Fill", "record_id": record_id}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let conversation_id: Uuid = conversation["id"].as_str().unwrap().parse().unwrap();

    // Draft values belong to a record's form and are bounded like a message.
    let standalone: Value = client
        .post(format!("{base_url}/agent/conversations"))
        .json(&json!({"title": "Chat"}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    for (id, draft) in [
        (
            standalone["id"].as_str().unwrap().to_owned(),
            json!({"title": "VW"}),
        ),
        (
            conversation_id.to_string(),
            json!({"notes": "x".repeat(api::agents::MAX_CONVERSATION_MESSAGE_BYTES)}),
        ),
    ] {
        let response = client
            .post(format!("{base_url}/agent/conversations/{id}/messages"))
            .json(&json!({"content": "Fill it in", "draft_values": draft}))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), reqwest::StatusCode::UNPROCESSABLE_ENTITY);
        let body: Value = response.json().await.unwrap();
        assert_eq!(body["error"]["code"], "invalid_input");
    }

    let requests = Arc::new(std::sync::Mutex::new(Vec::<Value>::new()));
    let provider_requests = requests.clone();
    let provider_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let provider_address = provider_listener.local_addr().unwrap();
    let provider = tokio::spawn(async move {
        axum::serve(
            provider_listener,
            Router::new().route(
                "/v1/chat/completions",
                post(move |axum::Json(request): axum::Json<Value>| {
                    let requests = provider_requests.clone();
                    async move {
                        let round = {
                            let mut requests = requests.lock().unwrap();
                            requests.push(request);
                            requests.len()
                        };
                        let delta = if round == 1 {
                            json!({"tool_calls": [{
                                "index": 0,
                                "id": "call_fill",
                                "type": "function",
                                "function": {
                                    "name": "propose_record_form_values",
                                    "arguments": json!({
                                        "fields": {"title": "Volkswagen", "founded": "soon", "secret": "x"},
                                        "explanation": "From the fact sheet.",
                                    }).to_string(),
                                },
                            }]})
                        } else {
                            json!({"content": "I proposed the name."})
                        };
                        axum::response::Response::builder()
                            .header("content-type", "text/event-stream")
                            .body(axum::body::Body::from(format!(
                                "data: {}\n\ndata: [DONE]\n\n",
                                json!({"choices": [{"delta": delta}]})
                            )))
                            .unwrap()
                    }
                }),
            ),
        )
        .await
        .unwrap();
    });
    let config = AgentProviderConfig::from_values(
        |name| match name {
            "LLM_BASE_URL" => Some(format!("http://{provider_address}/v1")),
            _ => None,
        },
        Some(secrecy::SecretString::from("test-key")),
    )
    .unwrap()
    .unwrap();
    let repository = AttricatRepository::system(pool.clone())
        .for_workspace(BOOTSTRAP_WORKSPACE_ID.parse().unwrap());
    let owner: Uuid = BOOTSTRAP_OWNER_ID.parse().unwrap();
    let run = repository
        .submit_agent_message_with_record_form(
            conversation_id,
            owner,
            json!("Fill it in from the fact sheet"),
            &[],
            config.base_url.as_str(),
            &config.model,
            Some(&json!({"title": "VW"})),
        )
        .await
        .unwrap();
    let provider_client = api::agent_provider::OpenAiCompatibleClient::new(&config).unwrap();
    let store: Arc<dyn api::storage::ObjectStore> = Arc::new(FakeObjectStore::available());
    api::agent_runner::run(
        &repository,
        &provider_client,
        &store,
        run.id,
        conversation_id,
    )
    .await
    .unwrap();

    let first = requests.lock().unwrap()[0].clone();
    let offered = first["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| tool["function"]["name"].as_str().unwrap().to_owned())
        .collect::<Vec<_>>();
    assert!(
        offered
            .iter()
            .any(|name| name == "propose_record_form_values")
    );
    assert!(offered.iter().any(|name| name == "add_record_comment"));
    let system = first["messages"][0]["content"].as_str().unwrap();
    assert!(system.contains("Record form:"));
    assert!(system.contains(r#""unsaved_draft_values":{"title":"VW"}"#));

    assert_eq!(
        repository.get_agent_run(run.id).await.unwrap().status,
        AgentRunStatus::Completed
    );
    let messages = repository
        .conversation_messages(conversation_id)
        .await
        .unwrap();
    let result = messages
        .iter()
        .find(|message| message.role == "tool")
        .map(|message| message.content["result"].clone())
        .unwrap();
    assert_eq!(
        result,
        json!({"proposed": ["title"], "skipped": ["founded", "secret"], "shown_to_user": true})
    );
    let proposal = messages
        .iter()
        .find_map(|message| message.content.get("draft_proposal"))
        .unwrap();
    assert_eq!(
        proposal,
        &json!({
            "fields": {"title": "Volkswagen"},
            "explanation": "From the fact sheet.",
            "base_values": {"title": "VW"},
        })
    );
    assert_eq!(
        messages.last().unwrap().content,
        json!("I proposed the name.")
    );

    // A run started without the form is not offered the proposal tool.
    let plain = repository
        .submit_agent_message(
            conversation_id,
            owner,
            json!("Any comments?"),
            &[],
            config.base_url.as_str(),
            &config.model,
        )
        .await
        .unwrap();
    requests.lock().unwrap().clear();
    api::agent_runner::run(
        &repository,
        &provider_client,
        &store,
        plain.id,
        conversation_id,
    )
    .await
    .unwrap();
    let offered = requests.lock().unwrap()[0]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| tool["function"]["name"].as_str().unwrap().to_owned())
        .collect::<Vec<_>>();
    assert!(
        !offered
            .iter()
            .any(|name| name == "propose_record_form_values")
    );
    api_server.abort();
    provider.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn auto_approval_applies_its_holders_edits_to_the_record_and_asks_for_the_rest(pool: PgPool) {
    let (base_url, api_server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    let blueprint = create_blueprint(&client, &base_url,
        "format_version: 1\ncode: brand\nname: Brand\nkind: record\nviews:\n  dropdown_option:\n    type: dropdown_option\n    fields: [title]\nattributes:\n  - code: title\n    value_type: string").await;
    let record_id: Uuid = create_record(&client, &base_url, &blueprint).await["id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    let create = |body: Value| {
        let client = client.clone();
        let base_url = base_url.clone();
        async move {
            client
                .post(format!("{base_url}/agent/conversations"))
                .json(&body)
                .send()
                .await
                .unwrap()
                .json::<Value>()
                .await
                .unwrap()
        }
    };
    let conversation = create(json!({"title": "Edit", "record_id": record_id})).await;
    let conversation_id: Uuid = conversation["id"].as_str().unwrap().parse().unwrap();
    let standalone = create(json!({"title": "Chat"})).await;
    let switch = |id: String, enabled: bool| {
        let client = client.clone();
        let base_url = base_url.clone();
        async move {
            client
                .put(format!("{base_url}/agent/conversations/{id}/auto-approval"))
                .json(&json!({"enabled": enabled}))
                .send()
                .await
                .unwrap()
        }
    };
    let response = switch(standalone["id"].as_str().unwrap().to_owned(), true).await;
    assert_eq!(response.status(), reqwest::StatusCode::UNPROCESSABLE_ENTITY);
    let owner: Uuid = BOOTSTRAP_OWNER_ID.parse().unwrap();
    let switched: Value = switch(conversation_id.to_string(), true)
        .await
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(switched["auto_approve_user_id"], json!(owner));

    let round = Arc::new(std::sync::Mutex::new(0usize));
    let provider_round = round.clone();
    let provider_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let provider_address = provider_listener.local_addr().unwrap();
    let provider = tokio::spawn(async move {
        axum::serve(
            provider_listener,
            Router::new().route(
                "/v1/chat/completions",
                post(move || {
                    let round = provider_round.clone();
                    async move {
                        let call = |name: &str, arguments: Value| {
                            json!({"tool_calls": [{
                                "index": 0,
                                "id": format!("call_{name}"),
                                "type": "function",
                                "function": {"name": name, "arguments": arguments.to_string()},
                            }]})
                        };
                        let delta = {
                            let mut round = round.lock().unwrap();
                            *round += 1;
                            match *round {
                                1 => call(
                                    "set_record_values",
                                    json!({"record_id": record_id, "values": [{
                                        "kind": "scalar", "attribute_code": "title",
                                        "context_id": null, "value": "Volkswagen",
                                    }]}),
                                ),
                                2 => json!({"content": "Saved the name."}),
                                _ => call("delete_record", json!({"record_id": record_id})),
                            }
                        };
                        axum::response::Response::builder()
                            .header("content-type", "text/event-stream")
                            .body(axum::body::Body::from(format!(
                                "data: {}\n\ndata: [DONE]\n\n",
                                json!({"choices": [{"delta": delta}]})
                            )))
                            .unwrap()
                    }
                }),
            ),
        )
        .await
        .unwrap();
    });
    let config = AgentProviderConfig::from_values(
        |name| match name {
            "LLM_BASE_URL" => Some(format!("http://{provider_address}/v1")),
            _ => None,
        },
        Some(secrecy::SecretString::from("test-key")),
    )
    .unwrap()
    .unwrap();
    let repository = AttricatRepository::system(pool.clone())
        .for_workspace(BOOTSTRAP_WORKSPACE_ID.parse().unwrap());
    let provider_client = api::agent_provider::OpenAiCompatibleClient::new(&config).unwrap();
    let store: Arc<dyn api::storage::ObjectStore> = Arc::new(FakeObjectStore::available());
    let submit = |content: &'static str| {
        let repository = repository.clone();
        let config = config.clone();
        async move {
            repository
                .submit_agent_message(
                    conversation_id,
                    owner,
                    json!(content),
                    &[],
                    config.base_url.as_str(),
                    &config.model,
                )
                .await
                .unwrap()
        }
    };

    // The holder's edit to the record is applied without a decision.
    let edit = submit("Name it Volkswagen").await;
    api::agent_runner::run(
        &repository,
        &provider_client,
        &store,
        edit.id,
        conversation_id,
    )
    .await
    .unwrap();
    assert_eq!(
        repository.get_agent_run(edit.id).await.unwrap().status,
        AgentRunStatus::Completed
    );
    let title = repository
        .form_values(record_id)
        .await
        .unwrap()
        .into_iter()
        .find_map(|value| match value {
            api::model::FormAttributeValue::Scalar {
                attribute_code,
                value,
                ..
            } if attribute_code == "title" => Some(value),
            _ => None,
        });
    assert_eq!(title, Some(json!("Volkswagen")));
    let (decision, approver, metadata): (Option<String>, Option<Uuid>, Value) = sqlx::query_as(
        "SELECT approval_decision, approved_by_user_id, metadata FROM audit_events WHERE agent_tool_name = 'set_record_values'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(decision.as_deref(), Some("approved"));
    assert_eq!(approver, Some(owner));
    assert_eq!(metadata["auto_approved"], true);

    // Deleting the record still asks.
    let delete = submit("Delete it").await;
    api::agent_runner::run(
        &repository,
        &provider_client,
        &store,
        delete.id,
        conversation_id,
    )
    .await
    .unwrap();
    assert_eq!(
        repository.get_agent_run(delete.id).await.unwrap().status,
        AgentRunStatus::AwaitingApproval
    );
    let pending = repository
        .pending_agent_tool_calls(Some(conversation_id))
        .await
        .unwrap();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].tool_name, "delete_record");
    assert!(!pending[0].auto_approved);

    // Any reader may switch it off; both switches are audited.
    let off: Value = switch(conversation_id.to_string(), false)
        .await
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(off["auto_approve_user_id"], Value::Null);
    let switches: i64 =
        sqlx::query_scalar("SELECT count(*) FROM audit_events WHERE metadata ? 'auto_approval'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(switches, 2);
    api_server.abort();
    provider.abort();
}
