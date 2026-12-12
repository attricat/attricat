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
        "blueprint_authoring_guide" => catalog::blueprint_authoring_guide(arguments).await?,
        "list_blueprints" => catalog::list_blueprints(repository).await?,
        "get_blueprint" => catalog::get_blueprint(repository, arguments).await?,
        "get_blueprint_revision" => catalog::get_blueprint_revision(repository, arguments).await?,
        "list_contexts" => catalog::list_contexts(repository, actor, workspace).await?,
        "get_workspace_directory" => catalog::get_workspace_directory(repository).await?,
        "get_context" => catalog::get_context(repository, arguments).await?,
        "list_saved_searches" => search::list_saved_searches(repository, actor).await?,
        "get_saved_search" => search::get_saved_search(repository, actor, arguments).await?,
        "preview_record_migration" => {
            catalog::preview_record_migration(repository, arguments).await?
        }
        "get_record_controls" => records::get_record_controls(repository, actor, arguments).await?,
        "get_record_publications" => {
            records::get_record_publications(repository, arguments).await?
        }
        "get_record_publication_readiness" => {
            records::get_record_publication_readiness(repository, arguments).await?
        }
        "get_record_changes" | "get_value_history" => {
            records::get_record_changes(repository, name, arguments).await?
        }
        "data_health_summary" => automation::data_health_summary(repository, arguments).await?,
        "list_rule_findings" => automation::list_rule_findings(repository, arguments).await?,
        "get_rule_definition" => automation::get_rule_definition(repository, arguments).await?,
        "get_workflow_definition" => {
            automation::get_workflow_definition(repository, arguments).await?
        }
        "list_rule_runs" => automation::list_rule_runs(repository, arguments).await?,
        "get_workflow_run" => automation::get_workflow_run(repository, arguments).await?,
        "list_workflow_runs" => automation::list_workflow_runs(repository, arguments).await?,
        "list_extension_operation_runs" => {
            automation::list_extension_operation_runs(repository, arguments).await?
        }
        "get_extension_operation_run" => {
            automation::get_extension_operation_run(repository, arguments).await?
        }
        "list_extension_run_failures" => {
            automation::list_extension_run_failures(repository, arguments).await?
        }
        "list_extension_delivery_failures" => {
            automation::list_extension_delivery_failures(repository, arguments).await?
        }
        "list_blueprint_connector_jobs" => {
            automation::list_blueprint_connector_jobs(repository, arguments).await?
        }
        crate::extension_actions::LIST_TOOL => {
            crate::extension_actions::list(repository, actor, workspace, arguments).await?
        }
        crate::extension_actions::RUN_STATUS_TOOL => {
            crate::extension_actions::run_status(repository, actor, arguments).await?
        }
        "get_record_preview_link" => {
            records::get_record_preview_link(repository, arguments).await?
        }
        "get_record_labels" => {
            records::get_record_labels(repository, actor, workspace, arguments).await?
        }
        "get_incoming_relationships" => {
            records::get_incoming_relationships(repository, arguments).await?
        }
        "get_record_hierarchy" => records::get_record_hierarchy(repository, arguments).await?,
        "list_reusable_attributes" => {
            catalog::list_reusable_attributes(repository, arguments).await?
        }
        "list_record_comments" => records::list_record_comments(repository, arguments).await?,
        "list_notifications" => {
            notifications::list_notifications(repository, actor, arguments).await?
        }
        "get_notification" => notifications::get_notification(repository, actor, arguments).await?,
        "validate_rule_definition" | "validate_workflow_definition" => {
            automation::validate_rule_definition(name, arguments).await?
        }
        "preview_blueprint_migration_impact" => {
            catalog::preview_blueprint_migration_impact(repository, arguments).await?
        }
        "data_health_details" => automation::data_health_details(repository, arguments).await?,
        "get_app_link" => links::get_app_link(repository, arguments).await?,
        "get_record_context_preview" => {
            records::get_record_context_preview(repository, arguments).await?
        }
        "get_record" => records::get_record(repository, arguments).await?,
        "view_image" => records::view_image(repository, arguments).await?,
        "read_file" => records::read_file(repository, arguments).await?,
        "count_records" => search::count_records(repository, actor, workspace, arguments).await?,
        "find_records" => search::find_records(repository, actor, workspace, arguments).await?,
        "search_records" => search::search_records(repository, actor, arguments).await?,
        _ => return Err(ToolError::UnknownTool(name.to_owned())),
    };
    bounded(result)
}
