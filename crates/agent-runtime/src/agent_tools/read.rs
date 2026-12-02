//! Running read tools.

use super::*;

pub async fn execute_read(
    repository: &AttricatRepository,
    actor: Uuid,
    workspace: Uuid,
    name: &str,
    arguments: Value,
) -> Result<Value, ToolError> {
    let principal = tool_actor(repository, actor);
    if principal.user_id != actor {
        return Err(ToolError::Forbidden);
    }
    let scoped = repository.clone().with_authorization_actor(principal);
    let repository = &scoped;
    if !read_authorized(repository, actor, workspace, name, &arguments).await? {
        return Err(ToolError::Forbidden);
    }
    let result = match name {
        "blueprint_authoring_guide" => {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Input { topic: Option<String> }
            let topic = decode::<Input>(arguments)?.topic.unwrap_or_else(|| "blueprints".into());
            let (topic, markdown) = AUTHORING_GUIDE_TOPICS.iter()
                .find(|(code, _)| *code == topic)
                .ok_or_else(|| ToolError::InvalidArguments(format!(
                    "topic must be one of {}",
                    AUTHORING_GUIDE_TOPICS.map(|(code, _)| code).join(", ")
                )))?;
            json!({
                "topic": topic,
                "markdown": markdown,
                "other_topics": AUTHORING_GUIDE_TOPICS.iter()
                    .map(|(code, _)| *code).filter(|code| code != topic).collect::<Vec<_>>(),
            })
        }
        "list_blueprints" => json!(repository.list_blueprints().await?.into_iter()
            .map(|blueprint| json!({"id":blueprint.id,"code":blueprint.code,"name":blueprint.name,
                "kind":blueprint.kind,"version":blueprint.version,"status":blueprint.status,
                "listed":explorer_listed(&blueprint.views),
                "published_at":blueprint.published_at,"updated_at":blueprint.updated_at}))
            .collect::<Vec<_>>()),
        "get_blueprint" => {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Input { code: String, version: Option<i64> }
            let input: Input = decode(arguments)?;
            let blueprint = match input.version {
                Some(version) if version > 0 => repository.get_blueprint_by_code_and_version(&input.code, version).await?,
                Some(_) => return Err(ToolError::InvalidArguments("version must be positive".into())),
                None => match repository.get_blueprint_by_code(&input.code).await? {
                    Some(published) => Some(published),
                    None => repository.get_blueprint_by_code_including_drafts(&input.code).await?,
                },
            };
            let Some(blueprint) = blueprint else {
                return Err(match input.version {
                    // The blueprint exists; that revision does not.
                    Some(_) if repository.get_blueprint_by_code_including_drafts(&input.code).await?.is_some() => {
                        RepositoryError::NotFound("blueprint").into()
                    }
                    _ => unknown_blueprint(repository, &input.code).await,
                });
            };
            serde_json::to_value(blueprint).expect("blueprint serializes")
        }
        "get_blueprint_revision" => {
            let blueprint_id = parse_uuid(&arguments, "blueprint_id")?;
            let version = arguments.get("version").and_then(Value::as_i64)
                .filter(|version| *version > 0)
                .ok_or_else(|| ToolError::InvalidArguments("version must be positive".into()))?;
            serde_json::to_value(repository.get_blueprint_revision(blueprint_id, version).await?
                .ok_or(RepositoryError::NotFound("blueprint revision"))?)
                .expect("blueprint serializes")
        }
        "list_contexts" => serde_json::to_value(
            repository
                .list_authorized_contexts(actor, workspace)
                .await?,
        )
        .expect("models serialize"),
        "get_workspace_directory" => {
            serde_json::to_value(repository.workspace_directory().await?)
                .expect("directory serializes")
        }
        "get_context" => serde_json::to_value(repository.get_context_by_id(parse_uuid(&arguments, "context_id")?).await?
            .ok_or(RepositoryError::NotFound("context"))?).expect("context serializes"),
        "list_saved_searches" => json!(repository.list_saved_views(actor, "").await?
            .into_iter().filter(|view| view.owner_user_id == actor && view.kind == EXPLORER_SEARCH_KIND)
            .map(|view| json!({"id":view.id,"name":view.name,"description":view.description,"visibility":view.visibility,"blueprint":view.state.get("blueprint"),"updated_at":view.updated_at}))
            .collect::<Vec<_>>()),
        "get_saved_search" => {
            let id = parse_uuid(&arguments, "saved_view_id")?;
            let view = repository.get_saved_view(actor, id, false).await?
                .filter(|view| view.owner_user_id == actor && view.kind == EXPLORER_SEARCH_KIND)
                .ok_or(RepositoryError::NotFound("saved search"))?;
            serde_json::to_value(view).expect("saved view serializes")
        }
        "preview_record_migration" => {
            let preview = repository.preview_record_migration(parse_uuid(&arguments, "record_id")?).await?;
            json!({"migration_id":preview.migration_id,"source_version":preview.source_version,
                "target_version":preview.target.blueprint.version,"status":preview.status,"issues":preview.issues})
        }
        "get_record_controls" => {
            #[derive(Deserialize)]
            struct Input { record_id: Uuid, context_id: Option<Uuid> }
            let Input { record_id, context_id } = decode(arguments)?;
            let transitions = repository
                .status_transition_access(
                    record_id,
                    context_id,
                    tool_actor(repository, actor),
                )
                .await?;
            json!({
                "transitions": transitions,
                "approvals": repository.record_approvals(record_id, None, MAX_RECORD_CONTROL_ITEMS).await?,
                "retention_holds": repository
                    .record_retention_holds(record_id, None, MAX_RECORD_CONTROL_ITEMS)
                    .await?,
            })
        }
        "get_record_publications" => serde_json::to_value(
            repository
                .publication_statuses(parse_uuid(&arguments, "record_id")?)
                .await?,
        )
        .expect("publication status serializes"),
        "get_record_publication_readiness" => serde_json::to_value(
            repository
                .publication_readiness(parse_uuid(&arguments, "record_id")?)
                .await?,
        )
        .expect("publication readiness serializes"),
        "get_record_changes" | "get_value_history" => {
            let (record_id, limit, offset) = history_page_arguments(arguments)?;
            // Keep the same deleted/not-found behavior as the HTTP endpoints.
            repository.get_record(record_id).await?.ok_or(RepositoryError::NotFound("record"))?;
            if name == "get_record_changes" {
                let (items, has_more) = repository.record_audit_changes_page(record_id, limit, offset).await?;
                json!({"items":items,"next_offset":next_history_offset(has_more, offset, limit)})
            } else {
                let (items, has_more) = repository.value_history_page(record_id, limit, offset).await?;
                json!({"items":items,"next_offset":next_history_offset(has_more, offset, limit)})
            }
        }
        "data_health_summary" => {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Input { stale_after_days: Option<u16> }
            let input: Input = decode(arguments)?;
            let days = stale_after_days(input.stale_after_days)?;
            serde_json::to_value(repository.data_health_summary(i64::from(days)).await?)
                .expect("health summary serializes")
        }
        "list_rule_findings" => {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Input { record_id: Option<Uuid>, limit: Option<i64>, offset: Option<i64> }
            let input: Input = decode(arguments)?;
            let (limit, offset) = diagnostic_page_arguments(input.limit, input.offset)?;
            let (items, has_more) = repository.rule_findings_page(&RuleFindingFilter { record_id: input.record_id, ..Default::default() }, limit, offset).await?;
            json!({"items":items.into_iter().map(|finding| json!({
                "id":finding.id,"rule_id":finding.rule_id,"record_id":finding.record_id,
                "context_id":finding.context_id,"severity":finding.severity,
                "state":finding.state,"message":finding.message.chars().take(MAX_RULE_FINDING_MESSAGE_CHARS).collect::<String>(),
                "updated_at":finding.updated_at
            })).collect::<Vec<_>>(),
                "next_offset":next_history_offset(has_more, offset, limit)})
        }
        "get_rule_definition" => {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Input { rule_id: Uuid, version: Option<i64> }
            let input: Input = decode(arguments)?;
            let rule = repository.get_rule(input.rule_id).await?.ok_or(RepositoryError::NotFound("rule"))?;
            let (version, definition) = match input.version {
                None => (rule.version, rule.definition),
                Some(version) if version > 0 => {
                    let revision = repository.get_rule_revision(input.rule_id, version).await?
                        .ok_or(RepositoryError::NotFound("rule revision"))?;
                    (revision.version, revision.definition)
                }
                _ => return Err(ToolError::InvalidArguments("version must be positive".into())),
            };
            json!({"id":rule.id,"code":rule.code,"name":rule.name,"version":version,
                "current_version":rule.version,"enabled":rule.enabled,
                "blueprint_id":rule.blueprint_id,"definition":definition})
        }
        "get_workflow_definition" => {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Input { workflow_id: Uuid, version: Option<i64> }
            let input: Input = decode(arguments)?;
            let workflow = match input.version {
                Some(version) if version > 0 => repository.get_workflow_revision(input.workflow_id, version).await?,
                None => repository.get_workflow(input.workflow_id).await?,
                _ => return Err(ToolError::InvalidArguments("version must be positive".into())),
            }.ok_or(RepositoryError::NotFound("workflow revision"))?;
            json!({"id":workflow.id,"code":workflow.code,"name":workflow.name,
                "version":workflow.version,"status":workflow.status,
                "enabled_version":workflow.enabled_version,"definition":workflow.definition})
        }
        "list_rule_runs" => {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Input { rule_id: Option<Uuid>, limit: Option<i64>, offset: Option<i64> }
            let input: Input = decode(arguments)?;
            let (limit, offset) = diagnostic_page_arguments(input.limit, input.offset)?;
            let (items, has_more) = repository.rule_runs_page(&RuleRunFilter { rule_id: input.rule_id, ..Default::default() }, limit, offset).await?;
            json!({"items":items.into_iter().map(|run| json!({
                "id":run.id,"rule_id":run.rule_id,"rule_version":run.rule_version,
                "scope_record_id":run.scope_record_id,"source":run.source,
                "status":run.status,"dry_run":run.dry_run,"attempts":run.attempts,
                "candidates_evaluated":run.candidates_evaluated,"findings_created":run.findings_created,
                "findings_resolved":run.findings_resolved,"has_error":run.last_error.is_some(),
                "created_at":run.created_at,"completed_at":run.completed_at
            })).collect::<Vec<_>>(),
                "next_offset":next_history_offset(has_more, offset, limit)})
        }
        "get_workflow_run" => {
            let run_id = parse_uuid(&arguments, "run_id")?;
            safe_workflow_run(repository.get_workflow_run(run_id).await?
                .ok_or(RepositoryError::NotFound("workflow run"))?)
        }
        "list_workflow_runs" => {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Input { limit: Option<i64>, offset: Option<i64> }
            let input: Input = decode(arguments)?;
            let (limit, offset) = diagnostic_page_arguments(input.limit, input.offset)?;
            let (items, has_more) = repository.workflow_runs_page(None, limit, offset).await?;
            json!({"items":items.into_iter().map(safe_workflow_run).collect::<Vec<_>>(),
                "next_offset":next_history_offset(has_more, offset, limit)})
        }
        "list_extension_operation_runs" => {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Input { extension_id: Option<String>, connector_job_id: Option<Uuid>, limit: Option<i64>, offset: Option<i64> }
            let input: Input = decode(arguments)?;
            let (limit, offset) = diagnostic_page_arguments(input.limit, input.offset)?;
            if input.extension_id.as_ref().is_some_and(|id| id.is_empty() || id.len() > MAX_EXTENSION_ID_BYTES) {
                return Err(ToolError::InvalidArguments(format!("extension_id must be 1-{MAX_EXTENSION_ID_BYTES} characters")));
            }
            let (items, has_more) = repository.extension_operation_runs_page(input.extension_id.as_deref(), input.connector_job_id, limit, offset).await?;
            json!({"items":items.into_iter().map(safe_extension_operation_run).collect::<Vec<_>>(),
                "next_offset":next_history_offset(has_more, offset, limit)})
        }
        "get_extension_operation_run" => {
            safe_extension_operation_run(repository.extension_operation_run(parse_uuid(&arguments, "run_id")?).await?
                .ok_or(RepositoryError::NotFound("extension operation run"))?)
        }
        "list_extension_run_failures" => {
            let input: ExtensionFailureInput = decode(arguments)?;
            let limit = input.limit()?;
            let failures = repository.extension_run_failures(input.extension_id.as_deref(), None, limit).await?;
            json!({"items":failures.into_iter().map(|run| {
                let (error_code, error_message) = run.error();
                json!({"id":run.id,"extension_id":run.extension_id,"operation_id":run.operation_id,
                    "state":run.state(),"scheduled":run.schedule_id.is_some(),"attempts":run.attempts,
                    "error_code":error_code,"error_message":error_message,
                    "failed_records":run.failed_records,"updated_at":run.updated_at})
            }).collect::<Vec<_>>()})
        }
        "list_extension_delivery_failures" => {
            let input: ExtensionFailureInput = decode(arguments)?;
            let limit = input.limit()?;
            let failures = repository.extension_handler_failure_page(input.extension_id.as_deref(), None, limit).await?;
            json!({"items":failures})
        }
        "list_blueprint_connector_jobs" => {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Input { blueprint_id: Uuid, limit: Option<i64>, offset: Option<i64> }
            let input: Input = decode(arguments)?;
            let (limit, offset) = diagnostic_page_arguments(input.limit, input.offset)?;
            let (items, has_more) = repository.blueprint_connector_jobs_page(input.blueprint_id, limit, offset).await?;
            json!({"items":items.into_iter().map(|job| json!({
                "id":job.id,"blueprint_id":job.blueprint_id,"blueprint_version":job.blueprint_version,
                "code":job.code,"direction":job.direction,"extension_id":job.extension_id,
                "operation_id":job.operation_id,"context_id":job.context_id,
                "interval_seconds":job.interval_seconds,"next_at":job.next_at,"enabled":job.enabled
            })).collect::<Vec<_>>(),
                "next_offset":next_history_offset(has_more, offset, limit)})
        }
        "get_record_preview_link" => {
            let id = parse_uuid(&arguments, "record_id")?;
            repository
                .get_record(id)
                .await?
                .ok_or(RepositoryError::NotFound("record"))?;
            json!({"record_id": id, "url": format!("/records/{id}"), "label": "Record preview"})
        }
        "get_record_labels" => {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Input { record_ids: Vec<Uuid> }
            let mut record_ids = decode::<Input>(arguments)?.record_ids;
            record_ids.sort_unstable();
            record_ids.dedup();
            if record_ids.is_empty() || record_ids.len() > MAX_RECORD_LABEL_IDS {
                return Err(ToolError::InvalidArguments(format!(
                    "record_ids must contain between 1 and {MAX_RECORD_LABEL_IDS} distinct IDs"
                )));
            }
            let readable = repository
                .authorized_record_ids(actor, workspace, Permission::RecordsRead, &record_ids)
                .await?;
            record_ids.retain(|id| readable.contains(id));
            json!({"items": repository.record_labels(&record_ids).await?})
        }
        "get_incoming_relationships" => {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Input {
                record_id: Uuid,
                relationships: Option<Vec<crate::model::IncomingRelationshipSelector>>,
                #[serde(default)]
                page: crate::model::SearchPage,
            }
            let input: Input = decode(arguments)?;
            let limit = input.page.size.unwrap_or(DEFAULT_PAGE_SIZE);
            if limit == 0 || limit > DEFAULT_INCOMING_RELATIONSHIP_PAGE_SIZE {
                return Err(ToolError::InvalidArguments(format!(
                    "page.size must be between 1 and {DEFAULT_INCOMING_RELATIONSHIP_PAGE_SIZE}"
                )));
            }
            let cursor = input.page.cursor.as_deref().map(|cursor| {
                super::super::repository::decode_search_cursor(cursor).ok_or_else(|| {
                    ToolError::InvalidArguments("page.cursor is invalid".to_owned())
                })
            }).transpose()?;
            let fields = repository.incoming_relationship_fields(input.record_id).await?;
            let selectors = match input.relationships {
                Some(selectors) if selectors.is_empty() || selectors.len() > MAX_SEARCH_FILTERS => {
                    return Err(ToolError::InvalidArguments(format!(
                        "relationships must contain 1 to {MAX_SEARCH_FILTERS} selectors"
                    )));
                }
                Some(selectors) => selectors,
                None => fields.iter().map(|field| crate::model::IncomingRelationshipSelector {
                    source_blueprint: field.source_blueprint.clone(),
                    field: field.field.clone(),
                }).collect(),
            };
            let page = if selectors.is_empty() {
                crate::model::IncomingRelationshipsPage { items: Vec::new(), next_cursor: None }
            } else {
                repository
                    .incoming_relationships(input.record_id, selectors, limit.into(), cursor)
                    .await?
            };
            json!({"fields": fields, "items": page.items, "next_cursor": page.next_cursor})
        }
        "get_record_hierarchy" => {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Input { record_id: Uuid, field: String, context_id: Option<Uuid> }
            let input: Input = decode(arguments)?;
            let context_id = match input.context_id {
                Some(context_id) => context_id,
                None => repository.get_context_by_code(DEFAULT_CONTEXT_CODE).await?
                    .ok_or(RepositoryError::NotFound("context"))?.id,
            };
            serde_json::to_value(repository
                .hierarchy(input.record_id, context_id, &input.field, DEFAULT_PREVIEW_RELATIONSHIP_DEPTH)
                .await?
                .ok_or(RepositoryError::NotFound("record"))?)
                .expect("hierarchy serializes")
        }
        "list_reusable_attributes" => {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Input { code: Option<String>, #[serde(default)] include_drafts: bool }
            let input: Input = decode(arguments)?;
            let attributes = repository.list_reusable_attributes(input.include_drafts).await?;
            match input.code.as_deref().map(str::trim) {
                Some(code) => {
                    let (namespace, code) = match code.split_once(':') {
                        Some((namespace, code)) => (Some(namespace), code),
                        None => (None, code),
                    };
                    let revisions: Vec<_> = attributes.into_iter()
                        .filter(|attribute| attribute.code == code
                            && namespace.is_none_or(|namespace| attribute.namespace == namespace))
                        .collect();
                    if revisions.is_empty() {
                        return Err(RepositoryError::NotFound("reusable attribute").into());
                    }
                    json!({"revisions": revisions})
                }
                None => json!({
                    "attributes": attributes.into_iter().map(|attribute| json!({
                        "id": attribute.id, "definition_id": attribute.definition_id,
                        "namespace": attribute.namespace, "code": attribute.code,
                        "name": attribute.name, "version": attribute.version,
                        "status": attribute.status, "value_type": attribute.value_type,
                        "target_blueprint_code": attribute.target_blueprint_code,
                        "cardinality": attribute.cardinality,
                    })).collect::<Vec<_>>(),
                    "groups": repository.list_reusable_attribute_groups().await?,
                }),
            }
        }
        "list_record_comments" => {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Before { created_at: DateTime<Utc>, id: Uuid }
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Input { record_id: Uuid, limit: Option<usize>, before: Option<Before> }
            let input: Input = decode(arguments)?;
            let limit = input.limit.unwrap_or(DEFAULT_COMMENT_PAGE);
            if !(1..=MAX_COMMENT_PAGE).contains(&limit) {
                return Err(ToolError::InvalidArguments(format!("limit must be 1-{MAX_COMMENT_PAGE}")));
            }
            let mut comments = repository
                .list_record_comments(input.record_id, input.before.map(|before| (before.created_at, before.id)))
                .await?;
            let has_more = comments.len() > limit;
            comments.truncate(limit);
            let next_before = has_more
                .then(|| comments.last().map(|comment| json!({"created_at": comment.created_at, "id": comment.id})))
                .flatten();
            json!({
                "items": comments.into_iter().map(|comment| {
                    let truncated = comment.body.chars().count() > MAX_COMMENT_BODY_CHARS;
                    json!({
                        "id": comment.id, "author_user_id": comment.author_user_id,
                        "author_display_name": comment.author_display_name,
                        "author_kind": comment.author_kind,
                        "body": comment.body.chars().take(MAX_COMMENT_BODY_CHARS).collect::<String>(),
                        "body_truncated": truncated, "revision": comment.revision,
                        "created_at": comment.created_at, "updated_at": comment.updated_at,
                    })
                }).collect::<Vec<_>>(),
                "next_before": next_before,
            })
        }
        "list_notifications" => {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Before { created_at: DateTime<Utc>, id: Uuid }
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Input { #[serde(default)] unread_only: bool, limit: Option<usize>, before: Option<Before> }
            let input: Input = decode(arguments)?;
            let limit = input.limit.unwrap_or(DEFAULT_NOTIFICATION_PAGE);
            if !(1..=MAX_NOTIFICATION_PAGE).contains(&limit) {
                return Err(ToolError::InvalidArguments(format!("limit must be 1-{MAX_NOTIFICATION_PAGE}")));
            }
            let mut notifications = repository
                .list_notifications(actor, input.unread_only, input.before.map(|before| (before.created_at, before.id)), limit as i64)
                .await?;
            let has_more = notifications.len() > limit;
            notifications.truncate(limit);
            let next_before = has_more
                .then(|| notifications.last().map(|notification| json!({"created_at": notification.created_at, "id": notification.id})))
                .flatten();
            json!({
                "items": notifications.into_iter().map(|notification| {
                    let body = notification.body.as_deref().unwrap_or_default();
                    json!({
                        "id": notification.id, "kind": notification.kind, "title": notification.title,
                        "body": notification.body.as_ref().map(|body| body.chars().take(MAX_NOTIFICATION_BODY_CHARS).collect::<String>()),
                        "body_truncated": body.chars().count() > MAX_NOTIFICATION_BODY_CHARS,
                        "actor_user_id": notification.actor_user_id,
                        "actor_display_name": notification.actor_display_name,
                        "subject": notification.subject, "read": notification.read,
                        "created_at": notification.created_at,
                    })
                }).collect::<Vec<_>>(),
                "unread_count": repository.count_unread_notifications(actor).await?,
                "next_before": next_before,
            })
        }
        "get_notification" => {
            let notification = repository
                .get_notification(actor, parse_uuid(&arguments, "notification_id")?)
                .await?;
            json!({
                "id": notification.id, "kind": notification.kind, "title": notification.title,
                "body": notification.body, "actor_user_id": notification.actor_user_id,
                "actor_display_name": notification.actor_display_name,
                "subject": notification.subject, "data": notification.data,
                "read": notification.read, "created_at": notification.created_at,
            })
        }
        "validate_rule_definition" | "validate_workflow_definition" => {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Input { definition: String }
            let definition = decode::<Input>(arguments)?.definition;
            if name == "validate_rule_definition" {
                attricat_rules::compile(&definition)
                    .map_err(|error| RepositoryError::InvalidRuleDefinition(error.to_string()))?;
            } else {
                attricat_workflow::compile(&definition)
                    .map_err(|error| RepositoryError::InvalidWorkflowDefinition(error.to_string()))?;
            }
            json!({"valid": true})
        }
        "preview_blueprint_migration_impact" => {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Input { blueprint_id: Uuid, version: i64 }
            let input: Input = decode(arguments)?;
            serde_json::to_value(
                repository.safe_blueprint_migration_impact(input.blueprint_id, input.version).await?,
            )
            .expect("migration impact serializes")
        }
        "data_health_details" => {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Input { section: String, blueprint: Option<String>, stale_after_days: Option<u16> }
            let input: Input = decode(arguments)?;
            let days = stale_after_days(input.stale_after_days)?;
            let keep = |code: &str| input.blueprint.as_deref().is_none_or(|blueprint| blueprint == code);
            let items = match input.section.as_str() {
                "blueprints" => json!(repository.data_health_blueprints(days.into()).await?
                    .into_iter().filter(|row| keep(&row.code)).collect::<Vec<_>>()),
                "completeness" => json!(repository.data_health_completeness().await?
                    .into_iter().filter(|row| keep(&row.code)).collect::<Vec<_>>()),
                "relationships" => json!(repository.data_health_relationships().await?
                    .into_iter().filter(|row| keep(&row.source_blueprint)).collect::<Vec<_>>()),
                "freshness" => json!(repository.data_health_freshness().await?),
                "contexts" => json!(repository.data_health_contexts().await?),
                _ => return Err(ToolError::InvalidArguments(format!(
                    "section must be one of {}", DATA_HEALTH_SECTIONS.join(", ")
                ))),
            };
            json!({"section": input.section, "items": items})
        }
        "get_record_context_preview" => {
            let record_id = parse_uuid(&arguments, "record_id")?;
            let context_id = parse_uuid(&arguments, "context_id")?;
            let preview = repository
                .resolved_preview(record_id, context_id, 1)
                .await?
                .ok_or(RepositoryError::NotFound("record"))?;
            serde_json::to_value(preview).expect("preview serializes")
        }
        "get_record" => {
            let id = parse_uuid(&arguments, "record_id")?;
            let (record, values) = AttricatReadService::new(repository)
                .record_with_values(id)
                .await?;
            let mut output = serde_json::to_value(record).expect("models serialize");
            output
                .as_object_mut()
                .expect("record serializes as an object")
                .insert(
                    "values".to_owned(),
                    serde_json::to_value(values).expect("models serialize"),
                );
            output
        }
        "view_image" => {
            let file_id = parse_uuid(&arguments, "file_id")?;
            let metadata = repository.file_metadata(file_id).await?;
            if !metadata.mime_type.starts_with("image/") {
                return Err(ToolError::InvalidArguments(
                    "file_id must identify an image".to_owned(),
                ));
            }
            json!({
                "file_id": file_id,
                "filename": metadata.filename,
                "mime_type": metadata.mime_type,
                "message": "The image is attached to this tool result for visual inspection.",
            })
        }
        "read_file" => {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Input {
                file_id: Uuid,
                #[serde(default)]
                section: Option<String>,
                #[serde(default)]
                offset: usize,
                #[serde(default)]
                limit: Option<usize>,
            }
            let input: Input = decode(arguments)?;
            let limit = input.limit.unwrap_or(DEFAULT_READ_FILE_CHARS);
            if !(1..=MAX_READ_FILE_CHARS).contains(&limit) {
                return Err(ToolError::InvalidArguments(format!(
                    "limit must be between 1 and {MAX_READ_FILE_CHARS}"
                )));
            }
            if input
                .section
                .as_ref()
                .is_some_and(|section| section.trim().is_empty() || section.len() > MAX_READ_FILE_SECTION_BYTES)
            {
                return Err(ToolError::InvalidArguments(format!(
                    "section must be 1-{MAX_READ_FILE_SECTION_BYTES} bytes"
                )));
            }
            let metadata = repository.file_metadata(input.file_id).await?;
            let document = is_text_extraction_mime(&metadata.mime_type);
            if !document && !is_readable_text_mime(&metadata.mime_type) {
                return Err(ToolError::InvalidArguments(
                    "file_id must identify a UTF-8 text, PDF, Word or Excel file".to_owned(),
                ));
            }
            if !document && input.section.is_some() {
                return Err(ToolError::InvalidArguments(
                    "section applies only to PDF, Word and Excel files".to_owned(),
                ));
            }
            if document
                && let Some(extraction) = repository.file_text_extraction(input.file_id).await?
                && extraction.extractor_version >= EXTRACTOR_VERSION
                && let FileTextOutcome::Failed(failure) = extraction.outcome
            {
                return Err(ToolError::Coded {
                    code: DOCUMENT_TEXT_UNAVAILABLE,
                    message: format!(
                        "{} has no readable text ({}).",
                        metadata.filename,
                        failure.as_str()
                    ),
                });
            }
            json!({
                "file_id": input.file_id,
                "filename": metadata.filename,
                "mime_type": metadata.mime_type,
                "section": input.section,
                "offset": input.offset,
                "limit": limit,
                "message": "The requested text is attached to this tool result.",
            })
        }
        "count_records" => {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Input {
                blueprint: crate::model::SearchBlueprint,
                #[serde(default)]
                query: Option<String>,
                #[serde(default)]
                filters: Vec<crate::model::SearchFilter>,
                #[serde(default)]
                relationship_filters: Vec<crate::model::RelationshipFilter>,
                #[serde(default)]
                context_code: Option<String>,
                #[serde(default)]
                group_by: Option<String>,
                #[serde(default)]
                group_limit: Option<usize>,
            }
            let input: Input = decode(arguments)?;
            let group_limit = input.group_limit.unwrap_or(DEFAULT_COUNT_GROUP_LIMIT);
            if !(1..=MAX_COUNT_GROUP_LIMIT).contains(&group_limit) {
                return Err(ToolError::InvalidArguments(format!(
                    "group_limit must be between 1 and {MAX_COUNT_GROUP_LIMIT}"
                )));
            }
            let scope = agent_search_scope(
                repository,
                actor,
                &input.blueprint,
                input.query.as_deref(),
                &input.filters,
                &input.relationship_filters,
                input.context_code.as_deref(),
            )
            .await?;
            let SearchScope {
                current,
                selected,
                search_blueprint,
                context,
                ..
            } = &scope;
            let Some(field) = input.group_by else {
                // Like the Explorer, count only so far.
                let count = repository
                    .count_matching_records(
                        current.blueprint.id,
                        *selected,
                        scope.matching(),
                        SEARCH_TOTAL_COUNT_CAP + 1,
                    )
                    .await?;
                return Ok(json!({
                    "blueprint": current.blueprint.code,
                    "total_count": count.min(SEARCH_TOTAL_COUNT_CAP),
                    "total_count_capped": count > SEARCH_TOTAL_COUNT_CAP,
                }));
            };
            let relationship_fields = search_blueprint
                .attributes
                .iter()
                .filter(|attribute| attribute.value_type == ValueType::Relationship)
                .collect::<Vec<_>>();
            let Some(attribute) = relationship_fields
                .iter()
                .find(|attribute| attribute.code == field)
            else {
                let available = relationship_fields
                    .iter()
                    .map(|attribute| attribute.code.as_str())
                    .collect::<Vec<_>>();
                return Err(ToolError::InvalidArguments(format!(
                    "group_by must be a relationship field of {}; it has: {}",
                    current.blueprint.code,
                    if available.is_empty() {
                        "none".to_owned()
                    } else {
                        available.join(", ")
                    }
                )));
            };
            let target_codes = if attribute.target_blueprint_codes.is_empty() {
                // Without declared targets, the field may link to any record blueprint.
                repository
                    .list_blueprints()
                    .await?
                    .into_iter()
                    .filter(|blueprint| blueprint.kind == "record")
                    .map(|blueprint| blueprint.code)
                    .collect()
            } else {
                attribute.target_blueprint_codes.clone()
            };
            let mut target_blueprint_ids = Vec::new();
            for code in &target_codes {
                if let Some(target) = repository.get_blueprint_by_code(code).await? {
                    target_blueprint_ids.push(target.blueprint.id);
                }
            }
            let RelationshipTargetGroups {
                total,
                linked,
                groups,
                truncated,
            } = repository
                .relationship_target_groups(
                    current.blueprint.id,
                    *selected,
                    scope.matching(),
                    &field,
                    &target_blueprint_ids,
                    context.requested_id(),
                    actor,
                    workspace,
                    group_limit as i64,
                )
                .await?;
            let labels = repository
                .record_labels(&groups.iter().map(|(id, _)| *id).collect::<Vec<_>>())
                .await?
                .into_iter()
                .map(|label| (label.id, label))
                .collect::<HashMap<_, _>>();
            json!({
                "blueprint": current.blueprint.code,
                "total_count": total,
                "total_count_capped": false,
                "group_by": field,
                "groups": groups
                    .into_iter()
                    .map(|(id, count)| {
                        let label = labels.get(&id);
                        json!({
                            "target_id": id,
                            "blueprint_code": label.map(|label| label.blueprint_code.as_str()),
                            "display": label.map(|label| &label.display),
                            "count": count,
                        })
                    })
                    .collect::<Vec<_>>(),
                "groups_truncated": truncated,
                "ungrouped_count": total - linked,
            })
        }
        "find_records" => {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Input {
                text: String,
                #[serde(default)]
                limit: Option<usize>,
            }
            let input: Input = decode(arguments)?;
            // `:` and `*` are search syntax; a name is matched as plain words.
            let query = input
                .text
                .split(|character: char| character.is_whitespace() || matches!(character, ':' | '*'))
                .filter(|word| !word.is_empty())
                .collect::<Vec<_>>()
                .join(" ");
            if query.is_empty() {
                return Err(ToolError::InvalidArguments(
                    "text must contain at least one word".to_owned(),
                ));
            }
            let limit = input.limit.unwrap_or(DEFAULT_FIND_RECORDS_LIMIT);
            if !(1..=MAX_FIND_RECORDS_LIMIT).contains(&limit) {
                return Err(ToolError::InvalidArguments(format!(
                    "limit must be between 1 and {MAX_FIND_RECORDS_LIMIT}"
                )));
            }
            let mut candidates = Vec::new();
            let mut truncated = false;
            for summary in repository.list_blueprints().await? {
                if summary.kind != "record" {
                    continue;
                }
                // Searches run on a blueprint's latest published revision.
                let Some(blueprint) = repository.get_blueprint_by_code(&summary.code).await? else {
                    continue;
                };
                // One past what's left is enough to tell the list was truncated.
                let room = MAX_FIND_RECORDS_CANDIDATES - candidates.len() + 1;
                let ids = repository
                    .text_query_record_ids(&blueprint, None, &query, room as i64)
                    .await
                    .map_err(|error| ToolError::InvalidArguments(error.to_string()))?;
                for id in ids {
                    if candidates.len() == MAX_FIND_RECORDS_CANDIDATES {
                        truncated = true;
                        break;
                    }
                    candidates.push((id, blueprint.blueprint.code.clone(), blueprint.blueprint.name.clone()));
                }
            }
            let ids = candidates.iter().map(|(id, _, _)| *id).collect::<Vec<_>>();
            let readable = repository
                .authorized_record_ids(actor, workspace, Permission::RecordsRead, &ids)
                .await?;
            let labels = repository
                .record_labels(&ids.into_iter().filter(|id| readable.contains(id)).collect::<Vec<_>>())
                .await?
                .into_iter()
                .map(|label| (label.id, label.display))
                .collect::<HashMap<_, _>>();
            let wanted = query.to_lowercase();
            let mut items = candidates
                .into_iter()
                .filter_map(|(id, blueprint_code, blueprint_name)| {
                    let display = labels.get(&id)?;
                    let label = display
                        .get(DEFAULT_CONTEXT_CODE)
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_lowercase();
                    // Exact label matches first, then labels that start with the text.
                    let rank = if label == wanted {
                        0
                    } else if label.starts_with(&wanted) {
                        1
                    } else {
                        2
                    };
                    Some((rank, json!({"id": id, "blueprint_code": blueprint_code, "blueprint_name": blueprint_name, "display": display})))
                })
                .collect::<Vec<_>>();
            items.sort_by_key(|(rank, _)| *rank);
            let total_matches = items.len();
            truncated |= total_matches > limit;
            json!({
                "items": items.into_iter().take(limit).map(|(_, item)| item).collect::<Vec<_>>(),
                "total_matches": total_matches,
                "truncated": truncated,
            })
        }
        "search_records" => {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Input {
                blueprint: crate::model::SearchBlueprint,
                #[serde(default)]
                query: Option<String>,
                #[serde(default)]
                filters: Vec<crate::model::SearchFilter>,
                #[serde(default)]
                relationship_filters: Vec<crate::model::RelationshipFilter>,
                #[serde(default)]
                system_tags: Vec<String>,
                #[serde(default)]
                outdated: bool,
                #[serde(default)]
                sort: Option<crate::model::SearchSort>,
                #[serde(default)]
                context_code: Option<String>,
                #[serde(default)]
                page: crate::model::SearchPage,
            }

            let input: Input = decode(arguments)?;
            let limit = input.page.size.unwrap_or(DEFAULT_PAGE_SIZE);
            if limit == 0 || limit > DEFAULT_RECORD_PAGE_SIZE {
                return Err(ToolError::InvalidArguments(format!(
                    "page.size must be between 1 and {DEFAULT_RECORD_PAGE_SIZE}"
                )));
            }
            let scope = agent_search_scope(
                repository,
                actor,
                &input.blueprint,
                input.query.as_deref(),
                &input.filters,
                &input.relationship_filters,
                input.context_code.as_deref(),
            )
            .await?;
            // Like the Explorer, count only for a first page, and only so far.
            let response = repository
                .search_page(
                    &scope,
                    SearchPageRequest {
                        code: &input.blueprint.code,
                        system_tags: &input.system_tags,
                        outdated: input.outdated,
                        export_status: None,
                        data_quality: None,
                        sort: input.sort.as_ref(),
                        cursor: input.page.cursor.as_deref(),
                        limit: limit.into(),
                        loaded_filter_matches: MAX_LOADED_FILTER_MATCHES,
                        include_total: true,
                        include_previews: true,
                    },
                    &|_| {},
                )
                .await?;
            serde_json::to_value(response)
            .expect("models serialize")
        }
        _ => return Err(ToolError::UnknownTool(name.to_owned())),
    };
    bounded(result)
}
