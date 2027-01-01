//! Agent tools: catalog reads, record edits, diagnostics, permissions and counting.

use super::*;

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
        Err(ToolError::Repository(RepositoryError::NotFound(
            "blueprint revision"
        )))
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
                .post(format!("{base_url}/records"))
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
    assert!(current["items"].as_array().unwrap().is_empty());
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
    assert_eq!(current["items"][0]["value"], "second");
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
            config.snapshot(),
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
        let request = client.post(format!("{base_url}/records")).json(&json!({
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
        .create_agent_run_for_user(conversation.id, actor, config.snapshot())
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
async fn agent_starts_a_blueprint_migration_and_links_its_progress(pool: PgPool) {
    let (_base_url, server) = start_server(pool.clone()).await;
    let workspace: Uuid = BOOTSTRAP_WORKSPACE_ID.parse().unwrap();
    let actor: Uuid = BOOTSTRAP_OWNER_ID.parse().unwrap();
    let repository = AttricatRepository::system(pool.clone()).for_workspace(workspace);
    let definition = |extra: &str| {
        format!(
            "format_version: 1\ncode: agent_migrated\nname: Migrated\nkind: record\nviews:\n  dropdown_option:\n    type: dropdown_option\n    fields: [title]\nattributes:\n  - code: title\n    value_type: string\n{extra}"
        )
    };
    let created = execute_mutation(
        &repository,
        actor,
        "create_blueprint",
        json!({"definition": definition("  - code: legacy\n    value_type: string\n")}),
    )
    .await
    .unwrap();
    let blueprint_id = created["blueprint"]["id"].as_str().unwrap().to_owned();
    let mutate = |name: &'static str, arguments: Value| {
        execute_mutation(&repository, actor, name, arguments)
    };
    mutate(
        "publish_blueprint",
        json!({"blueprint_id": blueprint_id, "version": 1}),
    )
    .await
    .unwrap();
    mutate(
        "create_record",
        json!({"blueprint": {"code": "agent_migrated"}, "values": [
            {"kind": "scalar", "attribute_code": "title", "context_id": null, "value": "Boot"},
            {"kind": "scalar", "attribute_code": "legacy", "context_id": null, "value": "keep"},
        ]}),
    )
    .await
    .unwrap();
    mutate(
        "create_blueprint_revision",
        json!({"blueprint_id": blueprint_id, "definition": definition("")}),
    )
    .await
    .unwrap();
    mutate(
        "publish_blueprint",
        json!({"blueprint_id": blueprint_id, "version": 2}),
    )
    .await
    .unwrap();

    let link =
        |arguments: Value| execute_read(&repository, actor, workspace, "get_app_link", arguments);
    let migrations = format!("/manage/blueprints/{blueprint_id}?tab=migrations");
    assert_eq!(
        link(json!({"page": "blueprint", "blueprint_id": blueprint_id, "tab": "migrations"}))
            .await
            .unwrap()["url"],
        migrations
    );
    assert_eq!(
        link(json!({"page": "blueprint_revision", "blueprint_id": blueprint_id, "version": 2}))
            .await
            .unwrap()["url"],
        format!("/manage/blueprints/{blueprint_id}/revisions/2")
    );
    assert_eq!(
        link(json!({"page": "rule_findings"})).await.unwrap()["url"],
        "/manage/rules/findings"
    );
    assert!(
        link(json!({"page": "blueprint", "blueprint_id": Uuid::new_v4()}))
            .await
            .is_err(),
        "an unknown blueprint gets no link"
    );
    assert!(link(json!({"page": "blueprint"})).await.is_err());

    // The revision drops a field that holds data, so the user must choose to
    // archive those values before a batch can start.
    let refused = mutate(
        "start_blueprint_migration",
        json!({"blueprint_id": blueprint_id, "version": 2}),
    )
    .await
    .unwrap_err();
    assert_eq!(
        api::agent_tools::tool_error_payload(&refused)["code"],
        "blueprint_migration_not_safe"
    );
    let arguments =
        json!({"blueprint_id": blueprint_id, "version": 2, "archive_removed_values": true});
    let started = mutate("start_blueprint_migration", arguments.clone())
        .await
        .unwrap();
    assert_eq!(started["target_version"], 2);
    assert_eq!(started["url"], migrations);
    // Proposing it again while it runs returns the same batch.
    let again = mutate("start_blueprint_migration", arguments)
        .await
        .unwrap();
    assert_eq!(again["id"], started["id"]);
    let batches = repository
        .list_blueprint_migration_batches(blueprint_id.parse().unwrap())
        .await
        .unwrap();
    assert_eq!(batches.len(), 1);
    server.abort();
}
