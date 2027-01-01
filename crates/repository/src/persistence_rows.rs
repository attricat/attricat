//! Repository-local SQL row mapping for domain DTOs.
//!
//! Domain types deliberately do not depend on SQLx. `Db<T>` supplies the
//! persistence-only `FromRow` implementation while conversions at repository
//! boundaries return the dependency-free public DTO.

use attricat_domain::model::*;
use sqlx::{FromRow, Row, postgres::PgRow};
use std::ops::{Deref, DerefMut};

#[derive(Clone, Debug)]
pub(crate) struct Db<T>(T);

impl<T> Db<T> {
    pub(crate) fn into_inner(self) -> T {
        self.0
    }
}

pub(crate) trait IntoDomain {
    type Output;

    fn into_domain(self) -> Self::Output;
}

impl<T> IntoDomain for Db<T> {
    type Output = T;

    fn into_domain(self) -> Self::Output {
        self.into_inner()
    }
}

impl<T> IntoDomain for Option<Db<T>> {
    type Output = Option<T>;

    fn into_domain(self) -> Self::Output {
        self.map(Db::into_inner)
    }
}

impl<T> IntoDomain for Vec<Db<T>> {
    type Output = Vec<T>;

    fn into_domain(self) -> Self::Output {
        self.into_iter().map(Db::into_inner).collect()
    }
}

impl<T> Deref for Db<T> {
    type Target = T;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl<T> DerefMut for Db<T> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

trait DomainRow: Sized {
    fn from_pg_row(row: &PgRow) -> Result<Self, sqlx::Error>;
}

impl<'r, T: DomainRow> FromRow<'r, PgRow> for Db<T> {
    fn from_row(row: &'r PgRow) -> Result<Self, sqlx::Error> {
        T::from_pg_row(row).map(Self)
    }
}

/// Decodes a text column holding a stored code, such as a value type.
fn decode_code<T>(row: &PgRow, column: &str) -> Result<T, sqlx::Error>
where
    T: TryFrom<String>,
    T::Error: std::error::Error + Send + Sync + 'static,
{
    parse_code(column, row.try_get(column)?)
}

/// Decodes a nullable text column holding a stored code.
fn decode_optional_code<T>(row: &PgRow, column: &str) -> Result<Option<T>, sqlx::Error>
where
    T: TryFrom<String>,
    T::Error: std::error::Error + Send + Sync + 'static,
{
    let code: Option<String> = row.try_get(column)?;
    code.map(|code| parse_code(column, code)).transpose()
}

fn parse_code<T>(column: &str, code: String) -> Result<T, sqlx::Error>
where
    T: TryFrom<String>,
    T::Error: std::error::Error + Send + Sync + 'static,
{
    T::try_from(code).map_err(|error| sqlx::Error::ColumnDecode {
        index: column.to_owned(),
        source: Box::new(error),
    })
}

/// Implements [`DomainRow`] by reading each field from the column of the same
/// name; `field as code` decodes a stored code with [`decode_code`], and
/// `field as optional_code` a nullable one.
macro_rules! domain_row {
    (@get $row:ident, $field:ident) => {
        $row.try_get(stringify!($field))?
    };
    (@get $row:ident, $field:ident, code) => {
        decode_code($row, stringify!($field))?
    };
    (@get $row:ident, $field:ident, optional_code) => {
        decode_optional_code($row, stringify!($field))?
    };
    ($type:ty { $($field:ident $(as $decode:ident)?),+ $(,)? }) => {
        impl DomainRow for $type {
            fn from_pg_row(row: &PgRow) -> Result<Self, sqlx::Error> {
                Ok(Self {
                    $($field: domain_row!(@get row, $field $(, $decode)?),)+
                })
            }
        }
    };
}

domain_row!(attricat_events::DomainEvent {
    id,
    sequence,
    workspace_id,
    occurred_at,
    event_type,
    aggregate_kind,
    aggregate_id,
    correlation_id,
    causation_id,
    source_kind,
    source_name,
    metadata,
    payload,
});

domain_row!(Blueprint {
    id,
    color,
    code,
    name,
    kind,
    version,
    includes,
    views,
    record_schema,
    status as code,
    published_at,
    created_at,
    updated_at,
    deleted_at,
    definition,
    definition_hash,
    movements,
    duplicate,
});
impl DomainRow for Attribute {
    fn from_pg_row(row: &PgRow) -> Result<Self, sqlx::Error> {
        let target_blueprint_code: Option<String> = row.try_get("target_blueprint_code")?;
        // A multi-target list is stored only when there is more than one
        // target; clients always receive the complete allowed set.
        let mut target_blueprint_codes: Vec<String> = row.try_get("target_blueprint_codes")?;
        if target_blueprint_codes.is_empty()
            && let Some(code) = &target_blueprint_code
        {
            target_blueprint_codes.push(code.clone());
        }
        Ok(Self {
            id: row.try_get("id")?,
            blueprint_id: row.try_get("blueprint_id")?,
            blueprint_version: row.try_get("blueprint_version")?,
            code: row.try_get("code")?,
            name: row.try_get("name")?,
            description: None,
            value_type: decode_code(row, "value_type")?,
            value_schema: row.try_get("value_schema")?,
            extension_type: row.try_get("extension_type")?,
            default_value: row.try_get("default_value")?,
            default_from: row.try_get("default_from")?,
            file_policy: row.try_get("file_policy")?,
            target_blueprint_code,
            target_blueprint_codes,
            cardinality: decode_optional_code(row, "cardinality")?,
            target_cardinality: decode_optional_code(row, "target_cardinality")?,
            hierarchy: row.try_get("hierarchy")?,
            tags: row.try_get("tags")?,
            context_fallback: decode_code(row, "context_fallback")?,
            context_editable: decode_code(row, "context_editable")?,
            readonly: row.try_get("readonly")?,
            lock_when_referenced: row.try_get("lock_when_referenced")?,
            owned_blueprint_code: row.try_get("owned_blueprint_code")?,
            back_link: row.try_get("back_link")?,
            generated: row.try_get("generated")?,
            balance: row.try_get("balance")?,
            target_scope: row.try_get("target_scope")?,
            picker_filter: row.try_get("picker_filter")?,
            position: row.try_get("position")?,
            created_at: row.try_get("created_at")?,
            updated_at: row.try_get("updated_at")?,
            deleted_at: row.try_get("deleted_at")?,
        })
    }
}
domain_row!(ReusableAttribute {
    id,
    definition_id,
    namespace,
    code,
    name,
    version,
    value_type as code,
    value_schema,
    default_value,
    file_policy,
    target_blueprint_code,
    cardinality as optional_code,
    target_cardinality as optional_code,
    tags,
    context_fallback as code,
    context_editable as code,
    readonly,
    searchable,
    facetable,
    status as code,
    published_at,
    definition,
});
domain_row!(RecordReusableAttribute {
    attachment_id,
    attribute_id,
    definition_id,
    revision_id,
    namespace,
    code,
    name,
    version,
    value_type as code,
    value_schema,
    default_value,
    file_policy,
    target_blueprint_code,
    cardinality as optional_code,
    target_cardinality as optional_code,
    tags,
    context_fallback as code,
    context_editable as code,
    readonly,
    searchable,
    facetable,
    position,
});
impl DomainRow for Record {
    fn from_pg_row(row: &PgRow) -> Result<Self, sqlx::Error> {
        Ok(Self {
            id: row.try_get("id")?,
            blueprint_id: row.try_get("blueprint_id")?,
            blueprint_version: row.try_get("blueprint_version")?,
            projections: row.try_get("projections")?,
            system_tags: row.try_get("system_tags")?,
            system_metadata: row.try_get("system_metadata")?,
            is_sample: row.try_get("is_sample")?,
            created_at: row.try_get("created_at")?,
            updated_at: row.try_get("updated_at")?,
            deleted_at: row.try_get("deleted_at")?,
            // Only reads that need it select the revision.
            content_revision: match row.try_get("content_revision") {
                Ok(revision) => Some(revision),
                Err(sqlx::Error::ColumnNotFound(_)) => None,
                Err(error) => return Err(error),
            },
        })
    }
}
domain_row!(AttributeContext {
    id,
    code,
    data,
    parent_id
});
domain_row!(AttributeValue {
    id,
    record_id,
    attribute_id,
    value,
    relationship_target_record_id,
    active,
    context_id,
    created_at,
});
domain_row!(PublicationChannel {
    context_id,
    context_code,
    enabled,
    required_rule_codes,
    require_valid_record,
});
domain_row!(RecordPublicationStatus {
    context_id,
    context_code,
    status,
    published_at,
    published_by_user_id,
    published_by_name,
    withdrawn_reason,
});
domain_row!(RecordAuditChange {
    audit_event_id,
    occurred_at,
    actor_user_id,
    actor_display_name,
    actor_email,
    actor_avatar_file_id,
    executor_type,
    agent_run_id,
    approval_decision,
    approved_by_user_id,
    approved_by_display_name,
    approved_by_avatar_file_id,
    attribute_id,
    attribute_code,
    context_id,
    context_code,
    change_kind,
    before_value,
    after_value,
    origin,
    deleted_file_ids,
});
domain_row!(FileVariantMetadata {
    kind,
    mime_type,
    width,
    height,
    byte_size,
    sha256,
});
domain_row!(BlueprintMigrationBatch {
    id,
    blueprint_id,
    target_version,
    status,
    removal_policy,
    created_at,
    started_at,
    completed_at,
});
domain_row!(BlueprintMigrationBatchStatus {
    id,
    blueprint_id,
    target_version,
    status,
    removal_policy,
    created_at,
    started_at,
    completed_at,
    total_records,
    processed_records,
    migrated_records,
    needs_input_records,
    failed_records,
});
domain_row!(DataHealthSummary {
    active_records,
    record_blueprints,
    contexts,
    outdated_records,
    stale_records,
    deleted_relationship_targets,
});
domain_row!(BlueprintHealth {
    id,
    code,
    name,
    current_version,
    active_records,
    outdated_records,
    stale_records,
    oldest_updated_at,
    newest_updated_at,
});
domain_row!(FreshnessBand { label, records });
domain_row!(ContextHealth {
    code,
    direct_records,
    direct_values
});
domain_row!(RelationshipHealth {
    attribute_code,
    source_blueprint,
    active_edges,
    deleted_targets,
});
domain_row!(StorageHealth { table, bytes });
domain_row!(CompletenessHealth {
    id,
    code,
    name,
    current_version,
    active_records,
    outdated_records,
    default_complete_records,
});
domain_row!(Workflow {
    id,
    code,
    name,
    version,
    status as code,
    definition,
    definition_hash,
    compiled_plan,
    published_at,
    created_at,
    enabled_version,
    manual_enabled,
});
domain_row!(Rule {
    id,
    blueprint_id,
    context_id,
    code,
    name,
    version,
    definition,
    definition_hash,
    compiled_plan,
    enabled,
    created_at,
    updated_at,
});
domain_row!(RuleRevision {
    rule_id,
    version,
    name,
    definition,
    definition_hash,
    created_by_user_id,
    created_at,
});
domain_row!(RuleRun {
    id,
    rule_id,
    rule_version,
    definition_hash,
    source,
    dry_run,
    scope_record_id,
    status,
    candidate_cursor,
    candidates_evaluated,
    candidates_skipped,
    findings_created,
    findings_resolved,
    attempts,
    last_error,
    truncated,
    completed_at,
    created_at,
});
domain_row!(RuleDryRunFailure {
    record_id,
    message,
    evidence,
});
domain_row!(RuleFinding {
    id,
    rule_id,
    rule_version,
    record_id,
    context_id,
    severity,
    message,
    evidence,
    state,
    acknowledged_at,
    resolved_at,
    created_at,
    updated_at,
});
