//! Tools for data health, rules, workflows, extension runs and connector jobs.

use super::*;

pub(super) async fn data_health_summary(
    repository: &AttricatRepository,
    arguments: Value,
) -> Result<Value, ToolError> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Input {
        stale_after_days: Option<u16>,
    }
    let input: Input = decode(arguments)?;
    let days = stale_after_days(input.stale_after_days)?;
    Ok(
        serde_json::to_value(repository.data_health_summary(i64::from(days)).await?)
            .expect("health summary serializes"),
    )
}

pub(super) async fn list_rule_findings(
    repository: &AttricatRepository,
    arguments: Value,
) -> Result<Value, ToolError> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Input {
        record_id: Option<Uuid>,
        limit: Option<i64>,
        offset: Option<i64>,
    }
    let input: Input = decode(arguments)?;
    let (limit, offset) = diagnostic_page_arguments(input.limit, input.offset)?;
    let (items, has_more) = repository
        .rule_findings_page(
            &RuleFindingFilter {
                record_id: input.record_id,
                ..Default::default()
            },
            limit,
            offset,
        )
        .await?;
    Ok(json!({"items":items.into_iter().map(|finding| json!({
        "id":finding.id,"rule_id":finding.rule_id,"record_id":finding.record_id,
        "context_id":finding.context_id,"severity":finding.severity,
        "state":finding.state,"message":finding.message.chars().take(MAX_RULE_FINDING_MESSAGE_CHARS).collect::<String>(),
        "updated_at":finding.updated_at
    })).collect::<Vec<_>>(),
        "next_offset":next_history_offset(has_more, offset, limit)}))
}

pub(super) async fn get_rule_definition(
    repository: &AttricatRepository,
    arguments: Value,
) -> Result<Value, ToolError> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Input {
        rule_id: Uuid,
        version: Option<i64>,
    }
    let input: Input = decode(arguments)?;
    let rule = repository
        .get_rule(input.rule_id)
        .await?
        .ok_or(RepositoryError::NotFound("rule"))?;
    let (version, definition) = match input.version {
        None => (rule.version, rule.definition),
        Some(version) if version > 0 => {
            let revision = repository
                .get_rule_revision(input.rule_id, version)
                .await?
                .ok_or(RepositoryError::NotFound("rule revision"))?;
            (revision.version, revision.definition)
        }
        _ => {
            return Err(ToolError::InvalidArguments(
                "version must be positive".into(),
            ));
        }
    };
    Ok(
        json!({"id":rule.id,"code":rule.code,"name":rule.name,"version":version,
        "current_version":rule.version,"enabled":rule.enabled,
        "blueprint_id":rule.blueprint_id,"definition":definition}),
    )
}

pub(super) async fn get_workflow_definition(
    repository: &AttricatRepository,
    arguments: Value,
) -> Result<Value, ToolError> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Input {
        workflow_id: Uuid,
        version: Option<i64>,
    }
    let input: Input = decode(arguments)?;
    let workflow = match input.version {
        Some(version) if version > 0 => {
            repository
                .get_workflow_revision(input.workflow_id, version)
                .await?
        }
        None => repository.get_workflow(input.workflow_id).await?,
        _ => {
            return Err(ToolError::InvalidArguments(
                "version must be positive".into(),
            ));
        }
    }
    .ok_or(RepositoryError::NotFound("workflow revision"))?;
    Ok(
        json!({"id":workflow.id,"code":workflow.code,"name":workflow.name,
        "version":workflow.version,"status":workflow.status,
        "enabled_version":workflow.enabled_version,"definition":workflow.definition}),
    )
}

pub(super) async fn list_rule_runs(
    repository: &AttricatRepository,
    arguments: Value,
) -> Result<Value, ToolError> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Input {
        rule_id: Option<Uuid>,
        limit: Option<i64>,
        offset: Option<i64>,
    }
    let input: Input = decode(arguments)?;
    let (limit, offset) = diagnostic_page_arguments(input.limit, input.offset)?;
    let (items, has_more) = repository
        .rule_runs_page(
            &RuleRunFilter {
                rule_id: input.rule_id,
                ..Default::default()
            },
            limit,
            offset,
        )
        .await?;
    Ok(json!({"items":items.into_iter().map(|run| json!({
        "id":run.id,"rule_id":run.rule_id,"rule_version":run.rule_version,
        "scope_record_id":run.scope_record_id,"source":run.source,
        "status":run.status,"dry_run":run.dry_run,"attempts":run.attempts,
        "candidates_evaluated":run.candidates_evaluated,"findings_created":run.findings_created,
        "findings_resolved":run.findings_resolved,"has_error":run.last_error.is_some(),
        "created_at":run.created_at,"completed_at":run.completed_at
    })).collect::<Vec<_>>(),
        "next_offset":next_history_offset(has_more, offset, limit)}))
}

pub(super) async fn get_workflow_run(
    repository: &AttricatRepository,
    arguments: Value,
) -> Result<Value, ToolError> {
    let run_id = parse_uuid(&arguments, "run_id")?;
    Ok(safe_workflow_run(
        repository
            .get_workflow_run(run_id)
            .await?
            .ok_or(RepositoryError::NotFound("workflow run"))?,
    ))
}

pub(super) async fn list_workflow_runs(
    repository: &AttricatRepository,
    arguments: Value,
) -> Result<Value, ToolError> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Input {
        limit: Option<i64>,
        offset: Option<i64>,
    }
    let input: Input = decode(arguments)?;
    let (limit, offset) = diagnostic_page_arguments(input.limit, input.offset)?;
    let (items, has_more) = repository.workflow_runs_page(None, limit, offset).await?;
    Ok(
        json!({"items":items.into_iter().map(safe_workflow_run).collect::<Vec<_>>(),
        "next_offset":next_history_offset(has_more, offset, limit)}),
    )
}

pub(super) async fn list_extension_operation_runs(
    repository: &AttricatRepository,
    arguments: Value,
) -> Result<Value, ToolError> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Input {
        extension_id: Option<String>,
        connector_job_id: Option<Uuid>,
        limit: Option<i64>,
        offset: Option<i64>,
    }
    let input: Input = decode(arguments)?;
    let (limit, offset) = diagnostic_page_arguments(input.limit, input.offset)?;
    if input
        .extension_id
        .as_ref()
        .is_some_and(|id| id.is_empty() || id.len() > MAX_EXTENSION_ID_BYTES)
    {
        return Err(ToolError::InvalidArguments(format!(
            "extension_id must be 1-{MAX_EXTENSION_ID_BYTES} characters"
        )));
    }
    let (items, has_more) = repository
        .extension_operation_runs_page(
            input.extension_id.as_deref(),
            input.connector_job_id,
            limit,
            offset,
        )
        .await?;
    Ok(
        json!({"items":items.into_iter().map(safe_extension_operation_run).collect::<Vec<_>>(),
        "next_offset":next_history_offset(has_more, offset, limit)}),
    )
}

pub(super) async fn get_extension_operation_run(
    repository: &AttricatRepository,
    arguments: Value,
) -> Result<Value, ToolError> {
    Ok(safe_extension_operation_run(
        repository
            .extension_operation_run(parse_uuid(&arguments, "run_id")?)
            .await?
            .ok_or(RepositoryError::NotFound("extension operation run"))?,
    ))
}

pub(super) async fn list_extension_run_failures(
    repository: &AttricatRepository,
    arguments: Value,
) -> Result<Value, ToolError> {
    let input: ExtensionFailureInput = decode(arguments)?;
    let limit = input.limit()?;
    let failures = repository
        .extension_run_failures(input.extension_id.as_deref(), None, limit)
        .await?;
    Ok(json!({"items":failures.into_iter().map(|run| {
        let (error_code, error_message) = run.error();
        json!({"id":run.id,"extension_id":run.extension_id,"operation_id":run.operation_id,
            "state":run.state(),"scheduled":run.schedule_id.is_some(),"attempts":run.attempts,
            "error_code":error_code,"error_message":error_message,
            "failed_records":run.failed_records,"updated_at":run.updated_at})
    }).collect::<Vec<_>>()}))
}

pub(super) async fn list_extension_delivery_failures(
    repository: &AttricatRepository,
    arguments: Value,
) -> Result<Value, ToolError> {
    let input: ExtensionFailureInput = decode(arguments)?;
    let limit = input.limit()?;
    let failures = repository
        .extension_handler_failure_page(input.extension_id.as_deref(), None, limit)
        .await?;
    Ok(json!({"items":failures}))
}

pub(super) async fn list_blueprint_connector_jobs(
    repository: &AttricatRepository,
    arguments: Value,
) -> Result<Value, ToolError> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Input {
        blueprint_id: Uuid,
        limit: Option<i64>,
        offset: Option<i64>,
    }
    let input: Input = decode(arguments)?;
    let (limit, offset) = diagnostic_page_arguments(input.limit, input.offset)?;
    let (items, has_more) = repository
        .blueprint_connector_jobs_page(input.blueprint_id, limit, offset)
        .await?;
    Ok(json!({"items":items.into_iter().map(|job| json!({
        "id":job.id,"blueprint_id":job.blueprint_id,"blueprint_version":job.blueprint_version,
        "code":job.code,"direction":job.direction,"extension_id":job.extension_id,
        "operation_id":job.operation_id,"context_id":job.context_id,
        "interval_seconds":job.interval_seconds,"next_at":job.next_at,"enabled":job.enabled
    })).collect::<Vec<_>>(),
        "next_offset":next_history_offset(has_more, offset, limit)}))
}

pub(super) async fn validate_rule_definition(
    name: &str,
    arguments: Value,
) -> Result<Value, ToolError> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Input {
        definition: String,
    }
    let definition = decode::<Input>(arguments)?.definition;
    if name == "validate_rule_definition" {
        attricat_rules::compile(&definition)
            .map_err(|error| RepositoryError::InvalidRuleDefinition(error.to_string()))?;
    } else {
        attricat_workflow::compile(&definition)
            .map_err(|error| RepositoryError::InvalidWorkflowDefinition(error.to_string()))?;
    }
    Ok(json!({"valid": true}))
}

pub(super) async fn data_health_details(
    repository: &AttricatRepository,
    arguments: Value,
) -> Result<Value, ToolError> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Input {
        section: String,
        blueprint: Option<String>,
        stale_after_days: Option<u16>,
    }
    let input: Input = decode(arguments)?;
    let days = stale_after_days(input.stale_after_days)?;
    let keep = |code: &str| {
        input
            .blueprint
            .as_deref()
            .is_none_or(|blueprint| blueprint == code)
    };
    let items = match input.section.as_str() {
        "blueprints" => json!(
            repository
                .data_health_blueprints(days.into())
                .await?
                .into_iter()
                .filter(|row| keep(&row.code))
                .collect::<Vec<_>>()
        ),
        "completeness" => json!(
            repository
                .data_health_completeness()
                .await?
                .into_iter()
                .filter(|row| keep(&row.code))
                .collect::<Vec<_>>()
        ),
        "relationships" => json!(
            repository
                .data_health_relationships()
                .await?
                .into_iter()
                .filter(|row| keep(&row.source_blueprint))
                .collect::<Vec<_>>()
        ),
        "freshness" => json!(repository.data_health_freshness().await?),
        "contexts" => json!(repository.data_health_contexts().await?),
        _ => {
            return Err(ToolError::InvalidArguments(format!(
                "section must be one of {}",
                DATA_HEALTH_SECTIONS.join(", ")
            )));
        }
    };
    Ok(json!({"section": input.section, "items": items}))
}

pub(super) async fn acknowledge_rule_finding(
    repository: &AttricatRepository,
    arguments: Value,
) -> Result<Value, ToolError> {
    Ok(serde_json::to_value(
        repository
            .acknowledge_rule_finding(parse_uuid(&arguments, "finding_id")?)
            .await?,
    )
    .expect("finding serializes"))
}
