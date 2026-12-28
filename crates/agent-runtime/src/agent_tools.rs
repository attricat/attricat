//! Typed, repository-backed catalogue tools for agent runs.
//!
//! Tools never call the Attricat HTTP API: this keeps authorization and audit
//! context in the repository boundary and avoids granting the model a network
//! capability.

use attricat_domain::constants::DEFAULT_CONTEXT_CODE;
use attricat_domain::states::{RecordMigrationStatus, SavedViewVisibility};
use attricat_domain::value_type::ValueType;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use uuid::Uuid;

use attricat_document_text::EXTRACTOR_VERSION;
use attricat_validation::files::is_text_extraction_mime;
use attricat_validation::predicate::MAX_SYSTEM_TAGS;
use attricat_validation::saved_search::{
    EXPLORER_SEARCH_KIND, MAX_BLUEPRINT_BYTES, MAX_SELECTED_IDS, MAX_STATE_BYTES,
    MAX_SYSTEM_TAG_FILTERS,
};
use attricat_validation::system_tags::{CORE_SYSTEM_TAGS, is_core_system_tag};

use crate::{
    agents::MAX_TOOL_RESULT_BYTES,
    attricat_read_service::AttricatReadService,
    attricat_service::AttricatMutationService,
    constants::{
        DEFAULT_INCOMING_RELATIONSHIP_PAGE_SIZE, DEFAULT_PAGE_SIZE,
        DEFAULT_PREVIEW_RELATIONSHIP_DEPTH, DEFAULT_RECORD_PAGE_SIZE, DEFAULT_STALE_AFTER_DAYS,
        MAX_STALE_AFTER_DAYS,
    },
    file_access::{AllowFileAccess, FileAccessOperation, authorize_file_read},
    repository::{
        AttricatRepository, AuthorizationActor, FileTextOutcome, MAX_LOADED_FILTER_MATCHES,
        MAX_SEARCH_FILTERS, RelationshipTargetGroups, RepositoryError, RuleFindingFilter,
        RuleRunFilter, SEARCH_TOTAL_COUNT_CAP, SearchPageRequest, SearchScope, SearchScopeError,
        SearchScopeRequest,
    },
    search_filters::{check_selected_ids, resolve_agent_relationship_filter},
};
use attricat_domain::permissions::Permission;

use authorization::*;
pub(crate) use authorization::{agent_may_read_file, agent_search_scope, tool_actor};
pub use change_summary::{change_names, change_summary, change_summary_named, pin_record_versions};
pub use definitions::{definitions, kind};
pub use mutation::execute_mutation;
use mutation::*;
pub use read::execute_read;
const BLUEPRINT_AUTHORING_GUIDE: &str = include_str!("../../../docs/blueprints.md");
const RELATIONSHIPS_GUIDE: &str = include_str!("../../../docs/blueprint-relationships.md");
const VIEW_CONFIGURATION_GUIDE: &str = include_str!("../../../docs/views.md");
const JSON_SCHEMA_GUIDE: &str = include_str!("../../../docs/json-schema-validation.md");
const STATUS_CONTROL_GUIDE: &str = include_str!("../../../docs/status-control.md");
const RULES_GUIDE: &str = include_str!("../../../docs/rules.md");
const WORKFLOWS_GUIDE: &str = include_str!("../../../docs/workflows.md");
const MOVEMENTS_GUIDE: &str = include_str!("../../../docs/movements.md");
/// Authoring documentation served one topic per call, so each result stays
/// within the tool result bound as the documents grow.
const AUTHORING_GUIDE_TOPICS: [(&str, &str); 8] = [
    ("blueprints", BLUEPRINT_AUTHORING_GUIDE),
    ("relationships", RELATIONSHIPS_GUIDE),
    ("views", VIEW_CONFIGURATION_GUIDE),
    ("json_schema", JSON_SCHEMA_GUIDE),
    ("status_control", STATUS_CONTROL_GUIDE),
    ("rules", RULES_GUIDE),
    ("workflows", WORKFLOWS_GUIDE),
    ("movements", MOVEMENTS_GUIDE),
];
/// Characters `read_file` returns when the call sets no limit.
pub(crate) const DEFAULT_READ_FILE_CHARS: usize = 20_000;
/// Most characters one `read_file` call returns.
pub(crate) const MAX_READ_FILE_CHARS: usize = 40_000;
/// Longest `read_file` section selector, in bytes.
const MAX_READ_FILE_SECTION_BYTES: usize = 200;
/// Tool error code of a document whose text could not be extracted.
const DOCUMENT_TEXT_UNAVAILABLE: &str = "document_text_unavailable";
/// Newest approvals and retention holds `get_record_controls` reports.
const MAX_RECORD_CONTROL_ITEMS: i64 = 200;
/// Comments per page and characters per comment body the agent reads, so a
/// page of maximum-length comments stays within the tool result bound.
const MAX_COMMENT_PAGE: usize = 30;
const MAX_COMMENT_BODY_CHARS: usize = 1_000;
const DEFAULT_COMMENT_PAGE: usize = 10;
/// Matches the repository's bound on a comment body.
const MAX_COMMENT_LENGTH: usize = 10_000;
/// Characters of a proposed comment quoted in its approval summary.
const COMMENT_SUMMARY_EXCERPT_CHARS: usize = 200;
/// Notifications per page and per change the agent handles, and characters
/// of each notification body it reads, bounded like comments.
const MAX_NOTIFICATION_PAGE: usize = 30;
const MAX_NOTIFICATION_IDS: usize = 100;
const MAX_NOTIFICATION_BODY_CHARS: usize = 500;
const DEFAULT_NOTIFICATION_PAGE: usize = 10;
const DATA_HEALTH_SECTIONS: [&str; 5] = [
    "blueprints",
    "freshness",
    "completeness",
    "contexts",
    "relationships",
];
/// Matches the HTTP record label route.
const MAX_RECORD_LABEL_IDS: usize = 100;
const DEFAULT_FIND_RECORDS_LIMIT: usize = 10;
const MAX_FIND_RECORDS_LIMIT: usize = 25;
/// Matches considered before ranking, so a common word stays cheap to name.
const MAX_FIND_RECORDS_CANDIDATES: usize = 100;
const DEFAULT_COUNT_GROUP_LIMIT: usize = 20;
const MAX_COUNT_GROUP_LIMIT: usize = 50;
/// Page bounds of the run, finding and connector-job diagnostics.
const DEFAULT_DIAGNOSTIC_PAGE_LIMIT: i64 = 10;
const MAX_DIAGNOSTIC_PAGE_LIMIT: i64 = 25;
const DEFAULT_HISTORY_PAGE_LIMIT: i64 = 20;
const MAX_HISTORY_PAGE_LIMIT: i64 = 50;
/// Deepest offset the offset-paginated tools read; no next page lies beyond it.
const MAX_PAGE_OFFSET: i64 = 10_000;
/// Characters of a rule finding message returned to the agent.
const MAX_RULE_FINDING_MESSAGE_CHARS: usize = 512;
const MAX_EXTENSION_ID_BYTES: usize = 128;
/// Attribute/context selectors one `remove_record_values` call removes.
pub(crate) const MAX_REMOVE_VALUES: usize = 20;
/// Relationship sets per relationship mutation, and targets per set.
const MAX_RELATIONSHIP_SETS: usize = 20;
const MAX_RELATIONSHIP_TARGETS: usize = 100;
const MAX_SAVED_SEARCH_QUERY_BYTES: usize = 4_096;
const SAVED_SEARCH_VISIBILITIES: [&str; 2] = [
    SavedViewVisibility::NAMED[0].as_str(),
    SavedViewVisibility::NAMED[1].as_str(),
];
const DEFAULT_SAVED_SEARCH_VISIBILITY: &str = SavedViewVisibility::Private.as_str();
/// Single-record mutations whose approved write must apply to the record
/// state the proposal was made against; see [`pin_record_versions`].
const VERSION_PINNED_TOOLS: [&str; 9] = [
    "set_record_values",
    "remove_record_values",
    "restore_record_value",
    "update_record_annotations",
    "delete_record",
    "replace_record_relationships",
    "remove_record_relationships",
    "link_file",
    "migrate_record",
];

/// How a version-pinned tool's `expected_updated_at` behaves.
macro_rules! pinned_note {
    () => {
        " Pass expected_updated_at from get_record; when it is omitted, the record's state when the change is proposed is used. Either way, a change someone else saves before approval makes the write fail with stale_record."
    };
}

// Declared after the macros above so the child modules can use them.
mod authorization;
mod automation;
mod catalog;
mod change_summary;
mod definitions;
mod links;
mod mutation;
mod notifications;
mod read;
mod records;
mod search;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SavedSearchRelationshipFacet {
    field: String,
    #[serde(rename = "selectedIds")]
    selected_ids: Vec<Uuid>,
    /// A [`attricat_domain::states::RelationshipMatch`] code; any when absent.
    #[serde(default, rename = "match")]
    match_mode: Option<String>,
}

impl SavedSearchRelationshipFacet {
    /// The facet as saved search state stores it.
    fn state(&self) -> Value {
        let mut facet = json!({"field": self.field, "selectedIds": self.selected_ids});
        if let Some(mode) = &self.match_mode {
            facet["match"] = json!(mode);
        }
        facet
    }
}

fn valid_saved_filter(filter: &crate::model::SearchFilter) -> bool {
    !filter.field.is_empty()
        && attricat_validation::saved_search::FILTER_OPERATORS.contains(&filter.operator.as_str())
        && if filter.operator == attricat_validation::saved_search::FILTER_OPERATOR_IS_SET {
            filter.value.is_boolean()
        } else {
            filter.value.is_string() || filter.value.is_number() || filter.value.is_boolean()
        }
}

/// The bounded fields of a saved search being created or updated.
struct SavedSearchInput<'a> {
    name: &'a str,
    description: Option<&'a str>,
    visibility: &'a str,
    blueprint: &'a str,
    query: Option<&'a str>,
    attribute_filters: &'a [crate::model::SearchFilter],
    relationship_facets: &'a [SavedSearchRelationshipFacet],
}

fn valid_saved_search_input(input: SavedSearchInput<'_>) -> bool {
    !input.name.is_empty()
        && input.name.chars().count() <= attricat_validation::saved_search::MAX_NAME_CHARS
        && input.description.is_none_or(|description| {
            description.chars().count() <= attricat_validation::saved_search::MAX_DESCRIPTION_CHARS
        })
        && SAVED_SEARCH_VISIBILITIES.contains(&input.visibility)
        && !input.blueprint.is_empty()
        && input.blueprint.len() <= MAX_BLUEPRINT_BYTES
        && input
            .query
            .is_none_or(|query| query.len() <= MAX_SAVED_SEARCH_QUERY_BYTES)
        && input.attribute_filters.len() <= MAX_SEARCH_FILTERS
        && input.attribute_filters.iter().all(valid_saved_filter)
        && input.relationship_facets.len() <= MAX_SEARCH_FILTERS
        && input.relationship_facets.iter().all(|facet| {
            !facet.field.is_empty()
                && !facet.selected_ids.is_empty()
                && facet.selected_ids.len() <= MAX_SELECTED_IDS
        })
}

fn check_saved_search_state_size(state: &Value) -> Result<(), ToolError> {
    if serde_json::to_vec(state)
        .expect("search state serializes")
        .len()
        > MAX_STATE_BYTES
    {
        return Err(ToolError::InvalidArguments(
            "search state exceeds 32 KiB".to_owned(),
        ));
    }
    Ok(())
}

fn stale_after_days(days: Option<u16>) -> Result<u16, ToolError> {
    let days = days.unwrap_or(DEFAULT_STALE_AFTER_DAYS);
    if !(1..=MAX_STALE_AFTER_DAYS).contains(&days) {
        return Err(ToolError::InvalidArguments(format!(
            "stale_after_days must be 1-{MAX_STALE_AFTER_DAYS}"
        )));
    }
    Ok(days)
}

/// How `update_record_annotations` changes a record. A patch changes only
/// the tags and keys it names, applied to the record's state at approval; a
/// replacement sets the whole `system_tags` and/or `system_metadata` field.
#[derive(Debug, PartialEq)]
enum AnnotationEdit {
    Patch(crate::model::SystemAnnotationPatch),
    Replace {
        system_tags: Option<Vec<String>>,
        system_metadata: Option<Value>,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AnnotationFields {
    system_tags: Option<Vec<String>>,
    system_metadata: Option<Value>,
    #[serde(default)]
    add_tags: Vec<String>,
    #[serde(default)]
    remove_tags: Vec<String>,
    #[serde(default)]
    set_metadata: BTreeMap<String, Value>,
    #[serde(default)]
    remove_metadata: Vec<String>,
}

impl AnnotationEdit {
    /// Decodes the edit from `update_record_annotations` arguments, ignoring
    /// the record and version fields every record tool shares.
    fn from_arguments(arguments: &Value) -> Result<Self, ToolError> {
        let mut fields = arguments
            .as_object()
            .cloned()
            .ok_or_else(|| ToolError::InvalidArguments("arguments must be an object".into()))?;
        fields.remove("record_id");
        fields.remove("expected_updated_at");
        let fields: AnnotationFields = decode(Value::Object(fields))?;
        let patch = crate::model::SystemAnnotationPatch {
            add_tags: fields.add_tags,
            remove_tags: fields.remove_tags,
            set_metadata: fields.set_metadata,
            remove_metadata: fields.remove_metadata,
        };
        let replaces = fields.system_tags.is_some() || fields.system_metadata.is_some();
        let edit = match (replaces, patch.operations() > 0) {
            (true, true) => {
                return Err(ToolError::InvalidArguments(
                    "use either add_tags, remove_tags, set_metadata and remove_metadata, or system_tags and system_metadata, not both".into(),
                ));
            }
            (false, false) => {
                return Err(ToolError::InvalidArguments(
                    "provide tags and/or metadata".into(),
                ));
            }
            (true, false) => Self::Replace {
                system_tags: fields.system_tags,
                system_metadata: fields.system_metadata,
            },
            (false, true) => Self::Patch(patch),
        };
        edit.validate()?;
        Ok(edit)
    }

    fn validate(&self) -> Result<(), ToolError> {
        match self {
            Self::Replace {
                system_tags,
                system_metadata,
            } => {
                // Core tags the record already carries may be listed and do
                // not count toward the limit.
                if system_tags.as_ref().is_some_and(|tags| {
                    tags.iter().filter(|tag| !is_core_system_tag(tag)).count() > MAX_SYSTEM_TAGS
                }) || system_metadata
                    .as_ref()
                    .is_some_and(|metadata| !metadata.is_object())
                {
                    return Err(ToolError::InvalidArguments(format!(
                        "tags must have at most {MAX_SYSTEM_TAGS} entries besides Core tags and metadata must be an object"
                    )));
                }
            }
            Self::Patch(patch) => {
                if patch.add_tags.len() > MAX_SYSTEM_TAGS
                    || patch.remove_tags.len() > MAX_SYSTEM_TAGS
                {
                    return Err(ToolError::InvalidArguments(format!(
                        "add_tags and remove_tags may each name at most {MAX_SYSTEM_TAGS} tags"
                    )));
                }
                // The patch applies removals first, so a name in both lists
                // would silently mean "add"; the approver must see one intent.
                if patch
                    .add_tags
                    .iter()
                    .any(|tag| patch.remove_tags.contains(tag))
                    || patch
                        .remove_metadata
                        .iter()
                        .any(|key| patch.set_metadata.contains_key(key))
                {
                    return Err(ToolError::InvalidArguments(
                        "a tag or metadata key cannot be both added and removed".into(),
                    ));
                }
            }
        }
        Ok(())
    }

    /// The approver-facing description of the change.
    fn summary(&self) -> String {
        match self {
            Self::Replace {
                system_tags,
                system_metadata,
            } => format!(
                "Replace {}",
                match (system_tags.is_some(), system_metadata.is_some()) {
                    (true, true) => "system tags and metadata",
                    (true, false) => "system tags",
                    _ => "system metadata",
                }
            ),
            Self::Patch(patch) => {
                let list = |items: &[String]| items.join(", ");
                let set_keys: Vec<String> = patch.set_metadata.keys().cloned().collect();
                [
                    ("add tags", list(&patch.add_tags)),
                    ("remove tags", list(&patch.remove_tags)),
                    ("set metadata", list(&set_keys)),
                    ("remove metadata", list(&patch.remove_metadata)),
                ]
                .into_iter()
                .filter(|(_, items)| !items.is_empty())
                .map(|(verb, items)| format!("{verb} {items}"))
                .collect::<Vec<_>>()
                .join("; ")
            }
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct ToolDefinition {
    #[serde(rename = "type")]
    pub kind: &'static str,
    pub function: ToolFunction,
}

#[derive(Clone, Debug, Serialize)]
pub struct ToolFunction {
    pub name: &'static str,
    pub description: &'static str,
    pub parameters: Value,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ToolKind {
    Read,
    Mutation,
}

#[derive(Debug, thiserror::Error)]
pub enum ToolError {
    #[error("unknown tool '{0}'")]
    UnknownTool(String),
    #[error("tool arguments are invalid: {0}")]
    InvalidArguments(String),
    #[error("tool results exceed the configured bound")]
    ResultTooLarge,
    #[error("the initiating user is not authorized to read this catalog data")]
    Forbidden,
    /// A deliberate refusal with its own error code, such as a bulk edit
    /// over the workspace's record limit.
    #[error("{message}")]
    Coded { code: &'static str, message: String },
    #[error(transparent)]
    Repository(#[from] RepositoryError),
}

/// The provider-facing payload of a failed tool call. Repository errors use
/// the same code, message and `details` as the API's error body (see
/// [`RepositoryError::describe`]), so the agent can name failed checks,
/// conflicting records, cycle paths and failing batch operations. Other tool
/// failures use `forbidden` or `tool_error`.
pub fn tool_error_payload(error: &ToolError) -> Value {
    let ToolError::Repository(error) = error else {
        let code = match error {
            ToolError::Forbidden => "forbidden",
            ToolError::Coded { code, .. } => code,
            _ => "tool_error",
        };
        return json!({"code": code, "message": error.to_string()});
    };
    let description = error.describe();
    let mut payload = json!({"code": description.code, "message": description.message});
    if let Some(mut details) = description.details {
        // Check evidence can list many related record IDs; keep the payload
        // within the tool result bound by dropping it before anything else.
        if details.to_string().len() > MAX_TOOL_RESULT_BYTES / 2
            && let Some(violations) = details["violations"].as_array_mut()
        {
            for violation in violations.iter_mut().filter_map(Value::as_object_mut) {
                violation.remove("evidence");
            }
        }
        payload["details"] = details;
    }
    payload
}

fn safe_extension_operation_run(run: crate::repository::ExtensionOperationRun) -> Value {
    json!({"id":run.id,"extension_id":run.extension_id,"operation_id":run.operation_id,
        "installed_release_id":run.installed_release_id,"status":run.status,
        "schedule_id":run.schedule_id,"connector_job_id":run.connector_job_id,
        "connector_channel_id":run.connector_channel_id,"attempts":run.attempts,
        "last_error_code":run.last_error_code,"outputs_expired":run.outputs_expired,
        "created_at":run.created_at,"completed_at":run.completed_at})
}

/// Arguments of the extension failure lists: an optional extension and how
/// many of the newest failures to return.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ExtensionFailureInput {
    extension_id: Option<String>,
    limit: Option<i64>,
}

impl ExtensionFailureInput {
    fn limit(&self) -> Result<i64, ToolError> {
        check_extension_id(self.extension_id.as_deref())?;
        let (limit, _) = diagnostic_page_arguments(self.limit, None)?;
        Ok(limit)
    }
}

/// Bounds the optional extension filter of the extension diagnostics.
fn check_extension_id(extension_id: Option<&str>) -> Result<(), ToolError> {
    if extension_id.is_some_and(|id| id.is_empty() || id.len() > MAX_EXTENSION_ID_BYTES) {
        return Err(ToolError::InvalidArguments(format!(
            "extension_id must be 1-{MAX_EXTENSION_ID_BYTES} characters"
        )));
    }
    Ok(())
}

/// Whether the blueprint's `views.explorer.listed` leaves it in the
/// Explorer's blueprint list; only an explicit `false` removes it.
fn explorer_listed(views: &Value) -> bool {
    views
        .pointer("/explorer/listed")
        .and_then(Value::as_bool)
        .unwrap_or(true)
}

fn safe_workflow_run(run: crate::repository::WorkflowRun) -> Value {
    json!({"id":run.id,"workflow_id":run.workflow_id,"workflow_version":run.workflow_version,
        "source":run.source,"status":run.status,"attempts":run.attempts,
        "created_at":run.created_at,"completed_at":run.completed_at,
        "failed_at":run.failed_at,"has_error":run.last_error.is_some()})
}

/// The limit and offset of an offset-paginated tool, within its page bounds.
fn page_arguments(
    limit: Option<i64>,
    offset: Option<i64>,
    default_limit: i64,
    max_limit: i64,
) -> Result<(i64, i64), ToolError> {
    let limit = limit.unwrap_or(default_limit);
    let offset = offset.unwrap_or(0);
    if !(1..=max_limit).contains(&limit) || !(0..=MAX_PAGE_OFFSET).contains(&offset) {
        return Err(ToolError::InvalidArguments(format!(
            "limit must be 1-{max_limit} and offset must be 0-{MAX_PAGE_OFFSET}"
        )));
    }
    Ok((limit, offset))
}

fn diagnostic_page_arguments(
    limit: Option<i64>,
    offset: Option<i64>,
) -> Result<(i64, i64), ToolError> {
    page_arguments(
        limit,
        offset,
        DEFAULT_DIAGNOSTIC_PAGE_LIMIT,
        MAX_DIAGNOSTIC_PAGE_LIMIT,
    )
}

fn history_page_arguments(arguments: Value) -> Result<(Uuid, i64, i64), ToolError> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Input {
        record_id: Uuid,
        limit: Option<i64>,
        offset: Option<i64>,
    }
    let input: Input = decode(arguments)?;
    let (limit, offset) = page_arguments(
        input.limit,
        input.offset,
        DEFAULT_HISTORY_PAGE_LIMIT,
        MAX_HISTORY_PAGE_LIMIT,
    )?;
    Ok((input.record_id, limit, offset))
}

fn next_history_offset(has_more: bool, offset: i64, limit: i64) -> Option<i64> {
    has_more
        .then_some(offset + limit)
        .filter(|next| *next <= MAX_PAGE_OFFSET)
}

/// The record, relationship sets and optional `expected_updated_at` of a
/// relationship replacement or removal.
type RelationshipMutationInput = (
    Uuid,
    Vec<crate::model::RelationshipTargets>,
    Option<DateTime<Utc>>,
);

/// Blueprints named in an unknown-blueprint error, so it stays within bounds.
const MAX_NAMED_BLUEPRINTS: usize = 50;

fn is_readable_text_mime(mime_type: &str) -> bool {
    mime_type.starts_with("text/")
        || matches!(
            mime_type,
            "application/json"
                | "application/ld+json"
                | "application/xml"
                | "application/yaml"
                | "application/x-yaml"
                | "application/javascript"
        )
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EmptyInput {}

/// The validated, de-duplicated `notification_ids` of a notification change.
fn notification_ids(arguments: &Value) -> Result<Vec<Uuid>, ToolError> {
    #[derive(Deserialize)]
    struct Input {
        notification_ids: Vec<Uuid>,
    }
    let mut ids = serde_json::from_value::<Input>(arguments.clone())
        .map_err(|error| ToolError::InvalidArguments(error.to_string()))?
        .notification_ids;
    ids.sort_unstable();
    ids.dedup();
    if ids.is_empty() || ids.len() > MAX_NOTIFICATION_IDS {
        return Err(ToolError::InvalidArguments(format!(
            "notification_ids must contain 1-{MAX_NOTIFICATION_IDS} IDs"
        )));
    }
    Ok(ids)
}

/// Whether `mark_notifications_read` marks as read, its default, or unread.
fn marks_read(arguments: &Value) -> Result<bool, ToolError> {
    #[derive(Deserialize)]
    struct Input {
        read: Option<bool>,
    }
    Ok(decode::<Input>(arguments.clone())?.read.unwrap_or(true))
}

fn empty_object() -> Value {
    json!({})
}
fn decode<T: for<'de> Deserialize<'de>>(value: Value) -> Result<T, ToolError> {
    serde_json::from_value(value).map_err(|e| ToolError::InvalidArguments(e.to_string()))
}
fn parse_uuid(value: &Value, key: &str) -> Result<Uuid, ToolError> {
    required_string(value, key)?
        .parse()
        .map_err(|_| ToolError::InvalidArguments(format!("{key} must be a UUID")))
}
fn required_string<'a>(value: &'a Value, path: &str) -> Result<&'a str, ToolError> {
    let value = path
        .split('.')
        .try_fold(value, |current, key| current.get(key))
        .and_then(Value::as_str);
    value.ok_or_else(|| {
        ToolError::InvalidArguments(format!("{path} is required and must be a string"))
    })
}
fn bounded(value: Value) -> Result<Value, ToolError> {
    if serde_json::to_vec(&value)
        .map_err(|e| ToolError::InvalidArguments(e.to_string()))?
        .len()
        > MAX_TOOL_RESULT_BYTES
    {
        Err(ToolError::ResultTooLarge)
    } else {
        Ok(value)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{
        MAX_NOTIFICATION_IDS, ToolError, ToolKind, bounded, change_summary, definitions, kind,
    };
    use crate::agents::MAX_TOOL_RESULT_BYTES;
    use uuid::Uuid;

    #[test]
    fn record_batches_are_one_approval_with_a_step_by_step_summary() {
        assert_eq!(kind("apply_record_batch").unwrap(), ToolKind::Mutation);
        assert!(
            definitions()
                .iter()
                .any(|tool| tool.function.name == "apply_record_batch")
        );
        let previous = "123e4567-e89b-12d3-a456-426614174001";
        let next = "123e4567-e89b-12d3-a456-426614174002";
        assert_eq!(
            change_summary(
                "apply_record_batch",
                &json!({"operations": [
                    {"op": "create", "record_id": next, "blueprint": {"code": "document_revision"}},
                    {"op": "update", "record_id": previous, "expected_updated_at": "2026-10-01T00:00:00Z"},
                ]})
            )
            .unwrap(),
            format!(
                "Apply 2 changes together; all succeed or none do: 1. create document_revision record {next}; 2. update record {previous}."
            )
        );
        for invalid in [
            json!({"operations": []}),
            json!({"operations": [{"op": "rename", "record_id": previous}]}),
            json!({"operations": [{"op": "update"}]}),
        ] {
            assert!(change_summary("apply_record_batch", &invalid).is_err());
        }
    }

    #[test]
    fn notification_tools_read_freely_and_change_only_with_approval() {
        assert_eq!(kind("list_notifications").unwrap(), ToolKind::Read);
        assert_eq!(kind("get_notification").unwrap(), ToolKind::Read);
        for name in [
            "mark_notifications_read",
            "mark_all_notifications_read",
            "delete_notifications",
        ] {
            assert_eq!(kind(name).unwrap(), ToolKind::Mutation);
        }
        let id = Uuid::new_v4();
        assert_eq!(
            change_summary(
                "mark_notifications_read",
                &json!({"notification_ids":[id, id]})
            )
            .unwrap(),
            "Mark 1 notification in your inbox as read."
        );
        assert_eq!(
            change_summary(
                "mark_notifications_read",
                &json!({"notification_ids":[id, Uuid::new_v4()],"read":false})
            )
            .unwrap(),
            "Mark 2 notifications in your inbox as unread."
        );
        assert_eq!(
            change_summary("delete_notifications", &json!({"notification_ids":[id]})).unwrap(),
            "Permanently delete 1 notification from your inbox."
        );
        assert!(change_summary("delete_notifications", &json!({"notification_ids":[]})).is_err());
        // Taking "false" for the default would do the opposite of what it says.
        assert!(
            change_summary(
                "mark_notifications_read",
                &json!({"notification_ids":[id],"read":"false"})
            )
            .is_err()
        );
        let too_many: Vec<Uuid> = (0..=MAX_NOTIFICATION_IDS).map(|_| Uuid::new_v4()).collect();
        assert!(
            change_summary(
                "delete_notifications",
                &json!({"notification_ids":too_many})
            )
            .is_err()
        );
    }

    #[test]
    fn classifies_every_write_as_an_approval_required_mutation() {
        assert_eq!(kind("list_blueprints").unwrap(), ToolKind::Read);
        assert_eq!(kind("search_records").unwrap(), ToolKind::Read);
        assert_eq!(kind("list_saved_searches").unwrap(), ToolKind::Read);
        assert_eq!(kind("get_saved_search").unwrap(), ToolKind::Read);
        assert_eq!(kind("get_record_preview_link").unwrap(), ToolKind::Read);
        for name in [
            "create_saved_search",
            "update_saved_search",
            "create_record",
            "delete_record",
            "set_record_values",
            "migrate_record",
            "create_context",
        ] {
            assert_eq!(kind(name).unwrap(), ToolKind::Mutation);
        }
        assert!(matches!(kind("fetch_url"), Err(ToolError::UnknownTool(_))));
        assert_eq!(
            change_summary(
                "create_saved_search",
                &json!({"name":"Spring","blueprint":"product"})
            )
            .unwrap(),
            "Save private Explorer search 'Spring' for blueprint 'product' with 0 attribute filters and 0 relationship facets."
        );
    }

    #[test]
    fn targeted_reads_and_relationship_mutations_have_distinct_safety_contracts() {
        let definitions = definitions();
        for name in ["get_blueprint_revision", "preview_record_migration"] {
            assert_eq!(kind(name).unwrap(), ToolKind::Read);
            assert!(
                definitions
                    .iter()
                    .any(|definition| definition.function.name == name)
            );
        }
        for name in [
            "replace_record_relationships",
            "remove_record_relationships",
        ] {
            assert_eq!(kind(name).unwrap(), ToolKind::Mutation);
            let definition = definitions
                .iter()
                .find(|definition| definition.function.name == name)
                .unwrap();
            assert_eq!(
                definition.function.parameters["properties"]["relationships"]["maxItems"],
                super::MAX_RELATIONSHIP_SETS
            );
        }
        let id = uuid::Uuid::new_v4();
        let payload = json!({"record_id":id,"relationships":[{"attribute_code":"categories","target_record_ids":[id]}]});
        assert_eq!(
            super::decode_relationship_mutation(payload.clone(), false)
                .unwrap()
                .1
                .len(),
            1
        );
        assert!(super::decode_relationship_mutation(json!({"record_id":id,"relationships":[{"attribute_code":"categories","target_record_ids":[]}]}), false).is_ok());
        assert!(super::decode_relationship_mutation(json!({"record_id":id,"relationships":[{"attribute_code":"categories","target_record_ids":[]}]}), true).is_err());
        assert!(super::decode_relationship_mutation(json!({"record_id":id,"relationships":[{"attribute_code":"categories","target_record_ids":[id,id]}]}), false).is_err());
        assert!(super::decode_relationship_mutation(json!({"record_id":id,"relationships":[{"attribute_code":"categories","target_record_ids":[id]},{"attribute_code":"categories","target_record_ids":[]}]}), false).is_err());
        assert!(super::decode_relationship_mutation(json!({"record_id":id,"relationships":[{"attribute_code":"categories","attribute_id":id,"target_record_ids":[id]}]}), false).is_err());
        assert_eq!(
            change_summary("replace_record_relationships", &payload).unwrap(),
            format!("Replace relationship targets on record {id}: categories (1 targets).")
        );
    }

    #[test]
    fn extension_diagnostic_tools_are_read_only_and_omit_private_state() {
        for name in [
            "list_extension_operation_runs",
            "get_extension_operation_run",
            "list_blueprint_connector_jobs",
        ] {
            assert_eq!(kind(name).unwrap(), ToolKind::Read);
            assert!(definitions().iter().any(|tool| tool.function.name == name));
        }
        let run = crate::repository::ExtensionOperationRun {
            id: uuid::Uuid::new_v4(),
            schedule_id: None,
            connector_job_id: None,
            connector_channel_id: None,
            extension_id: "example".into(),
            installed_release_id: uuid::Uuid::new_v4(),
            abi_version: "1.4".into(),
            operation_id: "import".into(),
            status: "pending".into(),
            outputs_expired: false,
            progress: json!({"secret":"hidden"}),
            checkpoint: json!({"token":"hidden"}),
            attempts: 0,
            last_error_code: None,
            last_error_message: Some(r#"{"token":"hidden"}"#.into()),
            created_at: chrono::Utc::now(),
            completed_at: None,
        };
        let safe = super::safe_extension_operation_run(run);
        assert!(!safe.to_string().contains("hidden"));
        assert!(safe.get("progress").is_none());
        assert!(safe.get("checkpoint").is_none());
    }

    #[test]
    fn only_an_explicit_false_unlists_a_blueprint() {
        assert!(super::explorer_listed(&json!({})));
        assert!(super::explorer_listed(
            &json!({"explorer":{"type":"explorer"}})
        ));
        assert!(super::explorer_listed(&json!({"explorer":{"listed":true}})));
        assert!(!super::explorer_listed(
            &json!({"explorer":{"listed":false}})
        ));
    }

    #[test]
    fn annotation_and_context_edits_require_approval() {
        for name in [
            "update_record_annotations",
            "update_context",
            "delete_context",
        ] {
            assert_eq!(kind(name).unwrap(), ToolKind::Mutation);
            assert!(definitions().iter().any(|tool| tool.function.name == name));
        }
        assert_eq!(kind("get_context").unwrap(), ToolKind::Read);
        assert_eq!(kind("get_workspace_directory").unwrap(), ToolKind::Read);
        assert!(change_summary("update_record_annotations", &json!({"record_id":"id"})).is_err());
        assert_eq!(
            change_summary(
                "update_record_annotations",
                &json!({"record_id":"id","add_tags":["reviewed","eu"],"remove_tags":["draft"],"set_metadata":{"source":"agent"}})
            )
            .unwrap(),
            "add tags reviewed, eu; remove tags draft; set metadata source on record id."
        );
        assert_eq!(
            change_summary(
                "update_record_annotations",
                &json!({"record_id":"id","system_tags":[]})
            )
            .unwrap(),
            "Replace system tags on record id."
        );
    }

    #[test]
    fn annotation_edits_are_either_a_patch_or_a_replacement() {
        assert_eq!(
            super::AnnotationEdit::from_arguments(
                &json!({"record_id":"id","expected_updated_at":null,"remove_metadata":["old"]})
            )
            .unwrap(),
            super::AnnotationEdit::Patch(crate::model::SystemAnnotationPatch {
                remove_metadata: vec!["old".into()],
                ..Default::default()
            })
        );
        for invalid in [
            json!({"record_id":"id","system_tags":["a"],"add_tags":["b"]}),
            json!({"record_id":"id","add_tags":["a"],"remove_tags":["a"]}),
            json!({"record_id":"id","set_metadata":{"k":1},"remove_metadata":["k"]}),
            json!({"record_id":"id","add_tags":[]}),
            json!({"record_id":"id","system_metadata":[]}),
            json!({"record_id":"id","tags":["a"]}),
        ] {
            assert!(
                super::AnnotationEdit::from_arguments(&invalid).is_err(),
                "{invalid}"
            );
        }
        // A full replacement may list the record's Core tags on top of the
        // ordinary-tag limit.
        let mut tags = (0..super::MAX_SYSTEM_TAGS)
            .map(|index| format!("tag-{index}"))
            .collect::<Vec<_>>();
        tags.extend(super::CORE_SYSTEM_TAGS.map(str::to_owned));
        assert!(
            super::AnnotationEdit::from_arguments(&json!({"record_id":"id","system_tags":tags}))
                .is_ok()
        );
        tags.push("one-too-many".into());
        assert!(
            super::AnnotationEdit::from_arguments(&json!({"record_id":"id","system_tags":tags}))
                .is_err()
        );
        assert_eq!(
            change_summary("update_context", &json!({"context_id":"id"})).unwrap(),
            "Replace parent and data on context id."
        );
    }

    #[test]
    fn diagnostic_tools_are_read_only_and_bounded() {
        let definitions = definitions();
        for name in [
            "data_health_summary",
            "list_rule_findings",
            "list_workflow_runs",
            "get_rule_definition",
            "get_workflow_definition",
            "list_rule_runs",
            "get_workflow_run",
        ] {
            assert_eq!(kind(name).unwrap(), ToolKind::Read);
            assert!(definitions.iter().any(|tool| tool.function.name == name));
        }
        assert_eq!(
            super::diagnostic_page_arguments(None, None).unwrap(),
            (10, 0)
        );
        assert!(super::diagnostic_page_arguments(Some(26), None).is_err());
        assert!(super::diagnostic_page_arguments(None, Some(-1)).is_err());
        let schema = &definitions
            .iter()
            .find(|tool| tool.function.name == "list_rule_findings")
            .unwrap()
            .function
            .parameters;
        assert_eq!(schema["properties"]["limit"]["maximum"], 25);
        let run_schema = &definitions
            .iter()
            .find(|tool| tool.function.name == "list_rule_runs")
            .unwrap()
            .function
            .parameters;
        assert!(run_schema["properties"].get("rule_id").is_some());
        assert!(run_schema["properties"].get("record_id").is_none());
    }

    #[test]
    fn record_history_and_restore_tools_have_bounded_approval_contracts() {
        let definitions = definitions();
        for name in ["get_record_changes", "get_value_history"] {
            assert_eq!(kind(name).unwrap(), ToolKind::Read);
            let schema = &definitions
                .iter()
                .find(|tool| tool.function.name == name)
                .unwrap()
                .function
                .parameters;
            assert_eq!(schema["properties"]["limit"]["maximum"], 50);
        }
        for name in ["remove_record_values", "restore_record_value"] {
            assert_eq!(kind(name).unwrap(), ToolKind::Mutation);
        }
        let id = uuid::Uuid::new_v4();
        assert_eq!(
            super::history_page_arguments(json!({"record_id":id})).unwrap(),
            (id, 20, 0)
        );
        assert!(super::history_page_arguments(json!({"record_id":id,"limit":51})).is_err());
        assert!(super::history_page_arguments(json!({"record_id":id,"offset":10001})).is_err());
        assert_eq!(super::next_history_offset(true, 10000, 20), None);
        assert_eq!(
            change_summary(
                "restore_record_value",
                &json!({"record_id":id,"history_id":id})
            )
            .unwrap(),
            format!("Restore history entry {id} on record {id}.")
        );
    }

    #[test]
    fn search_records_definition_supports_outdated_filter() {
        let search = definitions()
            .into_iter()
            .find(|definition| definition.function.name == "search_records")
            .expect("search_records definition");
        assert_eq!(
            search.function.parameters["properties"]["filters"],
            super::definitions::attribute_filter_parameters()
        );
        assert_eq!(
            search.function.parameters["properties"]["relationship_filters"],
            super::definitions::relationship_filter_parameters()
        );
        let update = definitions()
            .into_iter()
            .find(|definition| definition.function.name == "update_saved_search")
            .unwrap();
        assert_eq!(
            update.function.parameters["properties"]["attributeFilters"],
            super::definitions::attribute_filter_parameters()
        );
        let saved = definitions()
            .into_iter()
            .find(|definition| definition.function.name == "create_saved_search")
            .unwrap();
        assert_eq!(
            saved.function.parameters["properties"]["attributeFilters"],
            super::definitions::attribute_filter_parameters()
        );
    }

    #[test]
    fn filter_inputs_reject_invalid_saved_values_and_intersect_results() {
        let valid: crate::model::SearchFilter = serde_json::from_value(json!({
            "field":"price", "operator":"gte", "value":100
        }))
        .unwrap();
        assert!(super::valid_saved_filter(&valid));
        let invalid: crate::model::SearchFilter = serde_json::from_value(json!({
            "field":"price", "operator":"unknown", "value":100
        }))
        .unwrap();
        assert!(!super::valid_saved_filter(&invalid));
    }

    #[test]
    fn presence_filters_advertise_and_require_boolean_operands() {
        assert!(
            super::definitions::attribute_filter_parameters()["items"]["properties"]["operator"]["enum"]
                .as_array()
                .unwrap()
                .contains(&json!("is_set"))
        );
        for value in [json!(false), json!(true), json!("false"), json!(0)] {
            let filter: crate::model::SearchFilter = serde_json::from_value(json!({
                "field":"responsible", "operator":"is_set", "value":value
            }))
            .unwrap();
            assert_eq!(super::valid_saved_filter(&filter), value.is_boolean());
        }
    }

    #[test]
    fn check_readiness_tools_are_record_scoped_reads() {
        let definitions = definitions();
        for name in ["get_record_publication_readiness", "get_record_controls"] {
            assert_eq!(kind(name).unwrap(), ToolKind::Read);
            let definition = definitions
                .iter()
                .find(|tool| tool.function.name == name)
                .unwrap();
            assert_eq!(
                definition.function.parameters["required"],
                json!(["record_id"])
            );
        }
    }

    #[test]
    fn check_failures_keep_the_api_error_code_and_violations() {
        use crate::repository::{CheckSource, CheckTransition, CheckViolation, RepositoryError};
        let violation = CheckViolation {
            source: CheckSource::TransitionCondition,
            code: "has-root-cause".into(),
            message: "Record the root cause".into(),
            contexts: vec!["default".into()],
            attributes: vec!["root_cause".into()],
            severity: None,
            transition: Some(CheckTransition {
                attribute_code: "status".into(),
                from: Some("open".into()),
                to: Some("closed".into()),
            }),
            evidence: json!({"attribute_code": "root_cause"}),
        };
        let payload = super::tool_error_payload(&ToolError::Repository(
            RepositoryError::TransitionConditionsUnmet(vec![violation.clone()]),
        ));
        assert_eq!(payload["code"], "transition_conditions_unmet");
        assert_eq!(
            payload["details"]["violations"][0]["attributes"],
            json!(["root_cause"])
        );
        assert_eq!(
            payload["details"]["violations"][0]["transition"]["to"],
            "closed"
        );

        let payload = super::tool_error_payload(&ToolError::Repository(
            RepositoryError::PublicationChecksFailed {
                context: "web".into(),
                violations: vec![violation.clone()],
            },
        ));
        assert_eq!(payload["code"], "publication_checks_failed");
        assert_eq!(payload["details"]["context"], "web");

        let payload = super::tool_error_payload(&ToolError::Repository(
            RepositoryError::RuleHasExistingViolations(3),
        ));
        assert_eq!(payload["details"]["existing_violations"], 3);

        // Large evidence is dropped so the result stays bounded.
        let mut large = violation;
        large.evidence = json!({"ids": "x".repeat(MAX_TOOL_RESULT_BYTES)});
        let payload = super::tool_error_payload(&ToolError::Repository(
            RepositoryError::RecordCheckFailed(vec![large]),
        ));
        assert!(
            payload["details"]["violations"][0]
                .get("evidence")
                .is_none()
        );

        let payload = super::tool_error_payload(&ToolError::Forbidden);
        assert_eq!(payload["code"], "forbidden");
        let payload =
            super::tool_error_payload(&ToolError::InvalidArguments("record_id is required".into()));
        assert_eq!(payload["code"], "tool_error");
    }

    #[test]
    fn structural_and_batch_errors_keep_their_api_code_and_details() {
        use crate::repository::{CheckSource, CheckViolation, RepositoryError};
        let conflicting = uuid::Uuid::new_v4();
        let payload =
            super::tool_error_payload(&ToolError::Repository(RepositoryError::UniqueKeyConflict {
                key: "sku".into(),
                context: "default".into(),
                values: Box::new(json!({"sku": "a-1"})),
                conflicting_record_id: conflicting,
            }));
        assert_eq!(payload["code"], "unique_key_conflict");
        assert_eq!(
            payload["details"]["conflicting_record_id"],
            json!(conflicting)
        );

        let path = vec![uuid::Uuid::new_v4(), uuid::Uuid::new_v4()];
        let payload =
            super::tool_error_payload(&ToolError::Repository(RepositoryError::RelationshipCycle {
                attribute: "parent".into(),
                path: path.clone(),
            }));
        assert_eq!(payload["code"], "relationship_cycle");
        assert_eq!(payload["details"]["path"], json!(path));

        // A failed batch operation keeps the wrapped error's code and
        // violations, plus the failing operation index.
        let violation = CheckViolation {
            source: CheckSource::RecordCheck,
            code: "has-owner".into(),
            message: "An owner is required".into(),
            contexts: vec!["default".into()],
            attributes: vec!["owner".into()],
            severity: None,
            transition: None,
            evidence: json!({}),
        };
        let payload = super::tool_error_payload(&ToolError::Repository(
            RepositoryError::RecordBatchOperationFailed {
                index: 1,
                record_id: None,
                source: Box::new(RepositoryError::RecordCheckFailed(vec![violation])),
            },
        ));
        assert_eq!(payload["code"], "record_check_failed");
        assert_eq!(payload["details"]["operation_index"], 1);
        assert_eq!(
            payload["details"]["violations"][0]["attributes"],
            json!(["owner"])
        );
    }

    #[test]
    fn each_authoring_guide_topic_fits_the_tool_result_bound_with_headroom() {
        let schema = &definitions()
            .into_iter()
            .find(|tool| tool.function.name == "blueprint_authoring_guide")
            .unwrap()
            .function
            .parameters;
        assert_eq!(
            schema["properties"]["topic"]["enum"],
            json!([
                "blueprints",
                "relationships",
                "views",
                "json_schema",
                "status_control",
                "rules",
                "workflows",
                "movements"
            ])
        );
        for (topic, markdown) in super::AUTHORING_GUIDE_TOPICS {
            // Leave room for each document to grow before it reaches the bound.
            let result = json!({"topic": topic, "markdown": markdown, "other_topics": ["views"]});
            assert!(
                serde_json::to_vec(&result).unwrap().len() < MAX_TOOL_RESULT_BYTES * 3 / 4,
                "the {topic} guide is close to the tool result bound; split it into topics"
            );
        }
        assert!(super::RELATIONSHIPS_GUIDE.contains("owned_records"));
        assert!(super::JSON_SCHEMA_GUIDE.contains("x-attricat-checks"));
        assert!(super::RULES_GUIDE.contains("enforcement:"));
        assert!(super::STATUS_CONTROL_GUIDE.contains("x-attricat-status"));
    }

    #[test]
    fn record_value_parameters_describe_each_value_shape() {
        let definitions = definitions();
        let parameters = |name: &str| {
            definitions
                .iter()
                .find(|tool| tool.function.name == name)
                .unwrap()
                .function
                .parameters
                .clone()
        };
        let values = super::definitions::attribute_value_parameters();
        assert_eq!(parameters("create_record")["properties"]["values"], values);
        assert_eq!(parameters("migrate_record")["properties"]["values"], values);
        let batch = &parameters("apply_record_batch")["properties"]["operations"]["items"];
        assert_eq!(batch["properties"]["values"], values);
        assert_eq!(
            batch["properties"]["relationships"],
            parameters("migrate_record")["properties"]["relationships"]
        );
        assert_eq!(
            values["items"]["properties"]["kind"]["enum"],
            json!(["scalar", "relationship"])
        );
        // Every documented value shape decodes into the repository model.
        let target = uuid::Uuid::new_v4();
        for value in [
            json!({"kind":"scalar","attribute_code":"name","context_id":null,"value":"Desk"}),
            json!({"kind":"relationship","attribute_code":"category","target_record_id":target}),
        ] {
            serde_json::from_value::<crate::model::NewAttributeValue>(value).unwrap();
        }
        assert_eq!(kind("get_blueprint").unwrap(), ToolKind::Read);
        assert_eq!(parameters("get_blueprint")["required"], json!(["code"]));
    }

    #[test]
    fn version_pinned_tools_accept_expected_updated_at_and_summaries_name_ids() {
        let definitions = definitions();
        for name in super::VERSION_PINNED_TOOLS {
            assert_eq!(kind(name).unwrap(), ToolKind::Mutation);
            let tool = definitions
                .iter()
                .find(|tool| tool.function.name == name)
                .unwrap();
            assert_eq!(
                tool.function.parameters["properties"]["expected_updated_at"]["format"],
                "date-time"
            );
            assert!(tool.function.description.contains("stale_record"));
        }
        let names = std::collections::HashMap::from([
            ("e1".to_owned(), "product 'Desk'".to_owned()),
            ("c1".to_owned(), "'web'".to_owned()),
        ]);
        assert_eq!(
            super::change_summary_named(
                "publish_record",
                &json!({"record_id":"e1","context_id":"c1"}),
                &names
            )
            .unwrap(),
            "Publish record product 'Desk' (e1) to channel 'web' (c1)."
        );
        assert_eq!(
            super::change_summary_named(
                "apply_record_batch",
                &json!({"operations":[{"op":"delete","record_id":"e1"},{"op":"update","record_id":"e2"}]}),
                &names
            )
            .unwrap(),
            "Apply 2 changes together; all succeed or none do: 1. delete record product 'Desk' (e1); 2. update record e2."
        );
    }

    #[test]
    fn every_defined_tool_has_a_kind_and_a_unique_name() {
        let definitions = definitions();
        let mut names = std::collections::HashSet::new();
        for tool in &definitions {
            assert!(kind(tool.function.name).is_ok(), "{}", tool.function.name);
            assert!(names.insert(tool.function.name), "{}", tool.function.name);
        }
        for name in [
            "get_record_labels",
            "get_incoming_relationships",
            "get_record_hierarchy",
            "list_reusable_attributes",
            "list_record_comments",
            "validate_rule_definition",
            "validate_workflow_definition",
            "preview_blueprint_migration_impact",
            "get_app_link",
            "data_health_details",
        ] {
            assert!(names.contains(name));
            assert_eq!(kind(name).unwrap(), ToolKind::Read);
        }
        for name in [
            "start_blueprint_migration",
            "duplicate_record",
            "add_record_comment",
            "acknowledge_rule_finding",
        ] {
            assert!(names.contains(name));
            assert_eq!(kind(name).unwrap(), ToolKind::Mutation);
        }
        let long = "y".repeat(300);
        let summary =
            change_summary("add_record_comment", &json!({"record_id":"e","body":long})).unwrap();
        assert!(
            summary.ends_with(&format!(
                "{}…\"",
                "y".repeat(super::COMMENT_SUMMARY_EXCERPT_CHARS)
            )),
            "{summary}"
        );
        assert_eq!(
            change_summary(
                "add_record_comment",
                &json!({"record_id":"e","body":"Short"})
            )
            .unwrap(),
            "Comment on record e as the user who started this conversation: \"Short\""
        );
    }

    #[test]
    fn validates_change_summaries_and_bounds_results() {
        assert_eq!(
            change_summary("delete_record", &json!({"record_id":"abc"})).unwrap(),
            "Delete record abc."
        );
        assert_eq!(
            change_summary("set_record_values", &json!({"record_id":"abc"})).unwrap(),
            "Set attribute values on record abc."
        );
        assert_eq!(
            change_summary(
                "start_blueprint_migration",
                &json!({"blueprint_id": "b1", "version": 3, "archive_removed_values": true})
            )
            .unwrap(),
            "Migrate every record of blueprint b1 on an older revision to version 3. Values of attributes the revision removes are archived."
        );
        assert_eq!(
            change_summary("migrate_record", &json!({"record_id":"abc"})).unwrap(),
            "Upgrade record abc to its latest published blueprint revision."
        );
        assert!(matches!(
            change_summary("create_context", &json!({})),
            Err(ToolError::InvalidArguments(_))
        ));
        assert!(matches!(
            bounded(json!({"result":"x".repeat(MAX_TOOL_RESULT_BYTES)})),
            Err(ToolError::ResultTooLarge)
        ));
    }
}
