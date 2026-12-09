//! Running mutation tools.

use super::*;

pub async fn execute_mutation(
    repository: &AttricatRepository,
    actor: Uuid,
    name: &str,
    arguments: Value,
) -> Result<Value, ToolError> {
    let result = match name {
        "create_blueprint_revision" => {
            catalog::create_blueprint_revision(repository, arguments).await?
        }
        "publish_blueprint" => catalog::publish_blueprint(repository, arguments).await?,
        "archive_blueprint" => catalog::set_blueprint_archived(repository, arguments, true).await?,
        "restore_blueprint" => {
            catalog::set_blueprint_archived(repository, arguments, false).await?
        }
        "create_blueprint" => catalog::create_blueprint(repository, arguments).await?,
        "start_blueprint_migration" => {
            catalog::start_blueprint_migration(repository, arguments).await?
        }
        "create_record" => records::create_record(repository, arguments).await?,
        "delete_record" => records::delete_record(repository, arguments).await?,
        "apply_record_batch" => records::apply_record_batch(repository, arguments).await?,
        "set_record_values" => records::set_record_values(repository, arguments).await?,
        "remove_record_values" => records::remove_record_values(repository, arguments).await?,
        "restore_record_value" => records::restore_record_value(repository, arguments).await?,
        "replace_record_relationships" | "remove_record_relationships" => {
            records::replace_record_relationships(repository, name, arguments).await?
        }
        "migrate_record" => records::migrate_record(repository, arguments).await?,
        "publish_record" => records::publish_record(repository, arguments).await?,
        "unpublish_record" => records::unpublish_record(repository, arguments).await?,
        "publish_record_to_all_channels" => {
            records::publish_record_to_all_channels(repository, arguments).await?
        }
        "link_file" => records::link_file(repository, arguments).await?,
        "create_saved_search" => search::create_saved_search(repository, actor, arguments).await?,
        "update_saved_search" => search::update_saved_search(repository, actor, arguments).await?,
        "update_record_annotations" => {
            records::update_record_annotations(repository, arguments).await?
        }
        "update_context" => catalog::update_context(repository, arguments).await?,
        "delete_context" => catalog::delete_context(repository, arguments).await?,
        "duplicate_record" => records::duplicate_record(repository, arguments).await?,
        "add_record_comment" => records::add_record_comment(repository, actor, arguments).await?,
        "mark_notifications_read" => {
            notifications::mark_notifications_read(repository, actor, arguments).await?
        }
        "mark_all_notifications_read" => {
            notifications::mark_all_notifications_read(repository, actor, arguments).await?
        }
        "delete_notifications" => {
            notifications::delete_notifications(repository, actor, arguments).await?
        }
        "acknowledge_rule_finding" => {
            automation::acknowledge_rule_finding(repository, arguments).await?
        }
        "create_context" => catalog::create_context(repository, arguments).await?,
        _ => return Err(ToolError::UnknownTool(name.to_owned())),
    };
    Ok(committed_result(result))
}

/// The result of a mutation that has already committed. Reporting one too large
/// to show as a failure would tell the model nothing changed, inviting it to
/// apply the same change again.
pub(super) fn committed_result(result: Value) -> Value {
    bounded(result).unwrap_or_else(|_| {
        json!({
            "applied": true,
            "result_omitted": "The change was saved, but its result is too large to show. Read the affected records if you need their current values."
        })
    })
}

pub(super) fn decode_relationship_mutation(
    arguments: Value,
    removing: bool,
) -> Result<RelationshipMutationInput, ToolError> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Input {
        record_id: Uuid,
        expected_updated_at: Option<DateTime<Utc>>,
        relationships: Vec<crate::model::RelationshipTargets>,
    }
    let input: Input = decode(arguments)?;
    if input.relationships.is_empty() || input.relationships.len() > MAX_RELATIONSHIP_SETS {
        return Err(ToolError::InvalidArguments(format!(
            "relationships must contain 1 to {MAX_RELATIONSHIP_SETS} sets"
        )));
    }
    let mut seen = std::collections::HashSet::new();
    for relationship in &input.relationships {
        let Some(code) = relationship
            .attribute_code
            .as_deref()
            .filter(|code| !code.is_empty())
        else {
            return Err(ToolError::InvalidArguments(
                "attribute_code is required".into(),
            ));
        };
        if relationship.attribute_id.is_some()
            || relationship.target_record_ids.len() > MAX_RELATIONSHIP_TARGETS
            || (removing && relationship.target_record_ids.is_empty())
            || !seen.insert((code.to_owned(), relationship.context_id))
            || relationship
                .target_record_ids
                .iter()
                .collect::<std::collections::HashSet<_>>()
                .len()
                != relationship.target_record_ids.len()
        {
            return Err(ToolError::InvalidArguments(format!(
                "relationship sets require unique attribute/context and at most {MAX_RELATIONSHIP_TARGETS} unique targets (nonempty when removing)"
            )));
        }
    }
    Ok((
        input.record_id,
        input.relationships,
        input.expected_updated_at,
    ))
}

/// An unknown blueprint code names the record blueprints that do exist, so
/// the model can correct the call without listing blueprints first.
pub(super) async fn unknown_blueprint(repository: &AttricatRepository, code: &str) -> ToolError {
    // Archived blueprints take no new records, so they are not suggested.
    let blueprints = match repository.list_record_blueprint_listings(true, false).await {
        Ok(listings) => listings.into_iter().map(|listing| listing.blueprint),
        Err(error) => return error.into(),
    };
    let known = blueprints
        .map(|blueprint| format!("{} ({})", blueprint.code, blueprint.name))
        .collect::<Vec<_>>();
    let more = known.len().saturating_sub(MAX_NAMED_BLUEPRINTS);
    let mut listed = known
        .into_iter()
        .take(MAX_NAMED_BLUEPRINTS)
        .collect::<Vec<_>>()
        .join(", ");
    if listed.is_empty() {
        listed = "none".to_owned();
    } else if more > 0 {
        listed.push_str(&format!(", and {more} more (use list_blueprints)"));
    }
    ToolError::InvalidArguments(format!(
        "blueprint '{code}' does not exist; record blueprints: {listed}"
    ))
}
