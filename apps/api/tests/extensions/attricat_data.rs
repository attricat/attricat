//! Extension writes and lookups through Attricat data: upserts, intents and change feeds.

use super::*;

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn extension_attricat_upsert_create_writes_declared_relationships(pool: sqlx::PgPool) {
    let repository = AttricatRepository::system(pool.clone())
        .for_workspace(Uuid::from_u128(0x00000000000040008000000000000002))
        .for_extension("acme.sync");
    let blueprint = repository
        .create_blueprint(CreateBlueprint {
            definition: r#"
format_version: 1
code: extension_linked_item
name: Extension linked item
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [external_id]
attributes:
  - code: external_id
    value_type: string
  - code: related
    value_type: relationship
    target_blueprint: extension_linked_item
"#
            .into(),
        })
        .await
        .unwrap();
    repository
        .publish_blueprint_revision(blueprint.blueprint.id, blueprint.blueprint.version)
        .await
        .unwrap();
    let external_id = blueprint
        .attributes
        .iter()
        .find(|attribute| attribute.code == "external_id")
        .unwrap()
        .id;
    let upsert = |key: &str, related: Vec<Uuid>| ExtensionAttricatBatch {
        batch_key: key.into(),
        dry_run: false,
        intents: vec![ExtensionAttricatIntent::Upsert {
            remove_values: vec![],
            intent_key: "item".into(),
            blueprint_id: blueprint.blueprint.id,
            blueprint_version: blueprint.blueprint.version,
            lookup_attribute_id: external_id,
            lookup_value: key.into(),
            relationships: vec![api::model::RelationshipTargets {
                attribute_id: None,
                attribute_code: Some("related".into()),
                context_id: None,
                target_record_ids: related,
            }],
            system_tags: vec![],
            system_metadata: json!({}),
            values: vec![NewAttributeValue::Scalar {
                attribute_id: Some(external_id),
                attribute_code: None,
                context_id: None,
                value: json!(key),
            }],
        }],
    };
    let target = repository
        .execute_extension_attricat_batch(upsert("target", Vec::new()))
        .await
        .unwrap()[0]
        .record_id
        .unwrap();
    let created = repository
        .execute_extension_attricat_batch(upsert("source", vec![target, target]))
        .await
        .unwrap();
    assert_eq!(
        created[0].status,
        ExtensionAttricatIntentStatus::Applied,
        "{:?}",
        created[0].error
    );
    let targets: Vec<Uuid> = sqlx::query_scalar(
        "SELECT relationship_target_record_id FROM attribute_values WHERE record_id = $1 AND active AND relationship_target_record_id IS NOT NULL",
    )
    .bind(created[0].record_id.unwrap())
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(targets, vec![target]);
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn extension_attricat_upsert_is_idempotent_and_emits_a_change_feed(pool: sqlx::PgPool) {
    let repository = AttricatRepository::system(pool.clone())
        .for_workspace(Uuid::from_u128(0x00000000000040008000000000000002))
        .for_extension("acme.sync");
    let blueprint = repository
        .create_blueprint(CreateBlueprint {
            definition: SYNC_BLUEPRINT.into(),
        })
        .await
        .unwrap();
    repository
        .publish_blueprint_revision(blueprint.blueprint.id, blueprint.blueprint.version)
        .await
        .unwrap();
    let attributes = &blueprint.attributes;
    let external_id = attributes
        .iter()
        .find(|attribute| attribute.code == "external_id")
        .unwrap()
        .id;
    let batch = |key: &str, title: &str| ExtensionAttricatBatch {
        batch_key: key.into(),
        dry_run: false,
        intents: vec![ExtensionAttricatIntent::Upsert {
            remove_values: vec![],
            intent_key: "item-1".into(),
            blueprint_id: blueprint.blueprint.id,
            blueprint_version: blueprint.blueprint.version,
            lookup_attribute_id: external_id,
            lookup_value: "external-1".into(),
            relationships: vec![],
            system_tags: vec![],
            system_metadata: json!({}),
            values: vec![
                NewAttributeValue::Scalar {
                    attribute_id: Some(external_id),
                    attribute_code: None,
                    context_id: None,
                    value: json!("external-1"),
                },
                NewAttributeValue::Scalar {
                    attribute_id: None,
                    attribute_code: Some("title".into()),
                    context_id: None,
                    value: json!(title),
                },
            ],
        }],
    };
    let created = repository
        .execute_extension_attricat_batch(batch("batch-1", "first"))
        .await
        .unwrap();
    assert_eq!(
        created[0].status,
        ExtensionAttricatIntentStatus::Applied,
        "{:?}",
        created[0].error
    );
    let record_id = created[0].record_id.unwrap();
    let replay = repository
        .execute_extension_attricat_batch(batch("batch-1", "first"))
        .await
        .unwrap();
    assert_eq!(
        replay[0].status,
        ExtensionAttricatIntentStatus::AlreadyApplied
    );
    assert_eq!(replay[0].record_id, Some(record_id));
    let updated = repository
        .execute_extension_attricat_batch(batch("batch-2", "second"))
        .await
        .unwrap();
    assert_eq!(updated[0].record_id, Some(record_id));

    let record_version = repository
        .get_record(record_id)
        .await
        .unwrap()
        .unwrap()
        .blueprint_version;
    let snapshot = repository
        .extension_attricat_page(api::repository::ExtensionAttricatPageRequest {
            blueprint_id: blueprint.blueprint.id,
            blueprint_version: record_version,
            context_id: None,
            publication_context_id: None,
            cursor: None,
            limit: 1,
        })
        .await
        .unwrap();
    assert_eq!(snapshot.records.len(), 1);
    // An export filter must never include withdrawn approvals. A channel is
    // only exportable while explicitly enabled by the workspace.
    let channel = repository
        .create_context(api::model::CreateAttributeContext {
            code: format!("export_{}", Uuid::new_v4().simple()),
            data: json!({}),
            parent_id: None,
        })
        .await
        .unwrap();
    let channel_id = channel.id;
    let workspace_id = Uuid::from_u128(0x00000000000040008000000000000002);
    let page_for_channel = || {
        repository.extension_attricat_page(api::repository::ExtensionAttricatPageRequest {
            blueprint_id: blueprint.blueprint.id,
            blueprint_version: record_version,
            context_id: Some(channel_id),
            publication_context_id: Some(channel_id),
            cursor: None,
            limit: 10,
        })
    };
    assert!(
        page_for_channel().await.is_err(),
        "unconfigured channel must be rejected"
    );
    sqlx::query(
        "INSERT INTO publication_channels(workspace_id,context_id,enabled) VALUES($1,$2,true)",
    )
    .bind(workspace_id)
    .bind(channel_id)
    .execute(&pool)
    .await
    .unwrap();
    assert!(page_for_channel().await.unwrap().records.is_empty());
    let publisher_id = Uuid::new_v4();
    sqlx::query("INSERT INTO users(id,email) VALUES($1,$2)")
        .bind(publisher_id)
        .bind(format!("{publisher_id}@example.test"))
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO record_channel_publications(workspace_id,record_id,context_id,published_at,published_by_user_id) VALUES($1,$2,$3,now(),$4)")
        .bind(workspace_id).bind(record_id).bind(channel_id).bind(publisher_id).execute(&pool).await.unwrap();
    assert_eq!(page_for_channel().await.unwrap().records.len(), 1);
    sqlx::query("UPDATE record_channel_publications SET published_at=NULL,published_by_user_id=NULL WHERE workspace_id=$1 AND record_id=$2 AND context_id=$3")
        .bind(workspace_id).bind(record_id).bind(channel_id).execute(&pool).await.unwrap();
    assert!(page_for_channel().await.unwrap().records.is_empty());
    sqlx::query(
        "UPDATE publication_channels SET enabled=false WHERE workspace_id=$1 AND context_id=$2",
    )
    .bind(workspace_id)
    .bind(channel_id)
    .execute(&pool)
    .await
    .unwrap();
    assert!(
        page_for_channel().await.is_err(),
        "disabled channel must be rejected"
    );
    let changes = repository
        .extension_attricat_changes(blueprint.blueprint.id, record_version, None, 1)
        .await
        .unwrap();
    assert_eq!(changes.events.len(), 1);
    assert_eq!(changes.events[0].aggregate_id, record_id);
    let cursor = changes
        .next_cursor
        .expect("the initial create and update are paged");
    repository
        .execute_extension_attricat_batch(batch("batch-3", "third"))
        .await
        .unwrap();
    let stable_tail = repository
        .extension_attricat_changes(blueprint.blueprint.id, record_version, Some(cursor), 1)
        .await
        .unwrap();
    assert_eq!(stable_tail.events.len(), 1);
    assert!(
        stable_tail.next_cursor.is_none(),
        "new events cannot enter an established cursor"
    );
    assert_eq!(
        repository
            .extension_attricat_changes(blueprint.blueprint.id, record_version, None, 10)
            .await
            .unwrap()
            .events
            .len(),
        3
    );
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn extension_intents_use_unique_keys_and_withdraw_publications(pool: sqlx::PgPool) {
    let repository = AttricatRepository::system(pool.clone())
        .for_workspace(bootstrap_workspace_id())
        .for_extension("acme.sync");
    let blueprint = repository
        .create_blueprint(CreateBlueprint {
            definition: KEYED_SYNC_BLUEPRINT.into(),
        })
        .await
        .unwrap();
    repository
        .publish_blueprint_revision(blueprint.blueprint.id, blueprint.blueprint.version)
        .await
        .unwrap();
    let external_id = blueprint
        .attributes
        .iter()
        .find(|attribute| attribute.code == "external_id")
        .unwrap()
        .id;
    let upsert = |key: &str, lookup: &str, title: &str| ExtensionAttricatBatch {
        batch_key: key.into(),
        dry_run: false,
        intents: vec![ExtensionAttricatIntent::Upsert {
            remove_values: vec![],
            intent_key: "item".into(),
            blueprint_id: blueprint.blueprint.id,
            blueprint_version: blueprint.blueprint.version,
            lookup_attribute_id: external_id,
            lookup_value: lookup.into(),
            relationships: vec![],
            system_tags: vec![],
            system_metadata: json!({}),
            values: vec![NewAttributeValue::Scalar {
                attribute_id: None,
                attribute_code: Some("title".into()),
                context_id: None,
                value: json!(title),
            }],
        }],
    };
    // The first upsert creates; it must write the key value itself.
    let mut first = upsert("u1", "EXT-1", "first");
    if let ExtensionAttricatIntent::Upsert { values, .. } = &mut first.intents[0] {
        values.push(NewAttributeValue::Scalar {
            attribute_id: Some(external_id),
            attribute_code: None,
            context_id: None,
            value: json!("EXT-1"),
        });
    }
    let created = repository
        .execute_extension_attricat_batch(first)
        .await
        .unwrap();
    assert_eq!(
        created[0].status,
        ExtensionAttricatIntentStatus::Applied,
        "{:?}",
        created[0].error
    );
    let record_id = created[0].record_id.unwrap();

    // Publish the record in a channel; any later content change withdraws it.
    let channel = repository
        .create_context(api::model::CreateAttributeContext {
            code: format!("export_{}", Uuid::new_v4().simple()),
            data: json!({}),
            parent_id: None,
        })
        .await
        .unwrap();
    publish_in_channel(&pool, record_id, channel.id).await;
    assert!(is_published(&pool, record_id).await);

    // The declared key resolves the lookup with its normalization, so a
    // differently cased and spaced value updates the same record.
    let updated = repository
        .execute_extension_attricat_batch(upsert("u2", "  ext-1 ", "second"))
        .await
        .unwrap();
    assert_eq!(
        updated[0].status,
        ExtensionAttricatIntentStatus::Applied,
        "{:?}",
        updated[0].error
    );
    assert_eq!(updated[0].record_id, Some(record_id));
    assert!(
        !is_published(&pool, record_id).await,
        "an extension update withdraws publication"
    );
    let title: String = sqlx::query_scalar(
        "SELECT v.value_text FROM attribute_values v JOIN attributes a ON a.id=v.attribute_id WHERE v.record_id=$1 AND a.code='title' AND v.active",
    )
    .bind(record_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(title, "second");
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn extension_lookup_resolves_like_an_upsert(pool: sqlx::PgPool) {
    let workspace_id = Uuid::from_u128(0x00000000000040008000000000000002);
    let repository = AttricatRepository::system(pool.clone())
        .for_workspace(workspace_id)
        .for_extension("acme.sync");
    let blueprint = repository
        .create_blueprint(CreateBlueprint {
            definition: KEYED_SYNC_BLUEPRINT.into(),
        })
        .await
        .unwrap();
    repository
        .publish_blueprint_revision(blueprint.blueprint.id, blueprint.blueprint.version)
        .await
        .unwrap();
    let attribute = |code: &str| {
        blueprint
            .attributes
            .iter()
            .find(|attribute| attribute.code == code)
            .unwrap()
            .id
    };
    let mut created = Vec::new();
    for external_id in ["EXT-9", "EXT-10"] {
        created.push(
            repository
                .create_record_with_values(
                    blueprint.blueprint.id,
                    blueprint.blueprint.version,
                    vec![
                        NewAttributeValue::Scalar {
                            attribute_id: None,
                            attribute_code: Some("external_id".into()),
                            context_id: None,
                            value: json!(external_id),
                        },
                        NewAttributeValue::Scalar {
                            attribute_id: None,
                            attribute_code: Some("title".into()),
                            context_id: None,
                            value: json!("shared title"),
                        },
                    ],
                    vec![],
                    json!({}),
                )
                .await
                .unwrap(),
        );
    }
    let lookup = |attribute_id, value: &'static str| {
        repository.extension_attricat_lookup(
            blueprint.blueprint.id,
            blueprint.blueprint.version,
            attribute_id,
            value,
        )
    };
    // The declared key is case-insensitive, as the upsert resolves it.
    assert_eq!(
        lookup(attribute("external_id"), "ext-9")
            .await
            .unwrap()
            .unwrap()
            .id,
        created[0].id
    );
    // A value shared by several records names none of them.
    assert!(lookup(attribute("title"), "shared title").await.is_err());
}
