use super::default_from::{PriorTargets, mark_defaulted, supplied_value_keys};
use super::generations::WritePrefetch;
use super::record_search::empty_projections;
use super::record_values::{ContextTree, RecordValues};
use super::system_annotations::{
    resolve_system_tag_update, validate_system_annotations, validate_system_metadata,
};
use super::values::NativeValue;
use super::write_context::WriteContext;
use super::*;
use crate::domain_events::{
    ATTRIBUTE_VALUE_CHANGED_V1, AttributeValueMutationV1, CHANGE_KIND_RELATIONSHIP_ADD,
    CHANGE_KIND_RELATIONSHIP_REMOVE, CHANGE_KIND_REMOVE, CHANGE_KIND_REPLACE, CHANGE_KIND_RESTORE,
    CHANGE_KIND_SET, NewDomainEvent, RECORD_CREATED_V1, RECORD_DELETED_V1, RECORD_UPDATED_V1,
    RELATIONSHIP_CHANGED_V1, RecordMutationV1, RelationshipMutationV1,
};
use crate::model::{NewFileAttributeValue, UpdateRecordFormRequest};
use crate::persistence_rows::{Db, IntoDomain};
use attricat_domain::attribute_options::{Cardinality, ContextEditable};
use attricat_validation::validate_json_schema;
use chrono::Utc;
use serde_json::{Map, Value};
use sqlx::AssertSqlSafe;
use sqlx::{Postgres, Transaction};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

mod audit;
mod create;
mod delete;
mod mutations;
mod reads;
mod relationship_values;
mod update;
mod validation;
mod values;

pub(super) use relationship_values::relationship_cardinality_lock_key;

use audit::*;

#[derive(sqlx::FromRow, Clone)]
pub(super) struct AuditValueSnapshot {
    attribute_id: Uuid,
    attribute_code: String,
    context_id: Option<Uuid>,
    context_code: Option<String>,
    relationship_target_record_id: Option<Uuid>,
    value: Value,
}

/// The active relationship targets of an audit snapshot, by attribute and
/// context.
pub(super) fn snapshot_relationship_targets(snapshot: &[AuditValueSnapshot]) -> PriorTargets {
    let mut targets = PriorTargets::new();
    for value in snapshot {
        if let (Some(target), Some(context_id)) =
            (value.relationship_target_record_id, value.context_id)
        {
            targets
                .entry((value.attribute_id, context_id))
                .or_default()
                .insert(target);
        }
    }
    targets
}

/// A value resolved against its [`WriteContext`] and validated in memory.
struct PreparedValue {
    attribute_id: Uuid,
    attribute_code: String,
    context_id: Uuid,
    relationship: Option<PreparedRelationship>,
    native: Option<NativeValue>,
}

struct PreparedRelationship {
    target_record_id: Uuid,
    target_blueprint_codes: Vec<String>,
    cardinality: Cardinality,
    target_cardinality: Cardinality,
}

/// Who supplied a value write. Only the sequence allocator may write a
/// generated attribute, and only a movement may write a balance or the
/// values it sets on its own record.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ValueOrigin {
    Client,
    Generated,
    Movement,
}

/// How [`AttricatRepository::validate_record_schema_with`] treats status.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Revalidation {
    /// A record write: status transitions are checked (edges, permissions,
    /// separation of duties, locks) and recorded, and approvals whose covered
    /// content changed are voided, with the writer as actor.
    Write,
    /// A structural change that is not an edit of the record, such as context
    /// reparenting: effective values may change through inheritance, but no
    /// transition is enforced or recorded and no approval is voided or hold
    /// placed. Schema, principal values, unique keys and record checks still
    /// apply.
    Structural,
}

/// File values a create writes before it validates the new record, so that a
/// record schema requiring a file attribute can be satisfied.
pub(super) enum CreateFileValues {
    None,
    /// Files the workspace already holds, such as a duplicated record's.
    Existing(Vec<NewFileAttributeValue>),
    /// Files staged by `uploaded_by` for the blueprint, which the create
    /// claims; see [`AttricatRepository::claim_staged_files_in_transaction`].
    Staged {
        uploaded_by: Uuid,
        values: Vec<NewFileAttributeValue>,
    },
}

impl CreateFileValues {
    /// `files` that `uploaded_by` staged for a create to claim. Files require
    /// the uploader.
    pub(super) fn staged(
        files: Vec<NewFileAttributeValue>,
        uploaded_by: Option<Uuid>,
    ) -> Result<Self, RepositoryError> {
        match (files.is_empty(), uploaded_by) {
            (true, _) => Ok(Self::None),
            (false, Some(uploaded_by)) => Ok(Self::Staged {
                uploaded_by,
                values: files,
            }),
            (false, None) => Err(RepositoryError::InvalidFileReferences),
        }
    }
}

pub(super) struct ChosenIdRecordCreate {
    pub record_id: Uuid,
    pub blueprint_id: Uuid,
    pub blueprint_version: i64,
    pub values: Vec<NewAttributeValue>,
    pub files: CreateFileValues,
    pub system_tags: Vec<String>,
    pub system_metadata: Value,
    pub host_sample_marker: bool,
}

struct CardinalityCheck<'a> {
    record: &'a Record,
    attribute_id: Uuid,
    attribute_code: &'a str,
    cardinality: Cardinality,
    target_cardinality: Cardinality,
    context_id: Option<Uuid>,
    target_record_id: Uuid,
}

pub(super) fn writes_relationship_values(values: &[NewAttributeValue]) -> bool {
    values
        .iter()
        .any(|value| matches!(value, NewAttributeValue::Relationship { .. }))
}

/// Validates the blueprint's JSON record schema in every context against the
/// resolved values of the blueprint's fields (see
/// [`RecordValues::schema_document`]); the first violation is returned.
pub(super) fn validate_json_record_schema(
    tree: &ContextTree,
    record: &RecordValues,
    record_schema: &Value,
) -> Result<(), RepositoryError> {
    for context in tree.nodes() {
        let document = record.schema_document(&tree.path(context.id, true)?);
        if let Some(error) = validate_json_schema(record_schema, &Value::Object(document))
            .map_err(|message| RepositoryError::RecordSchemaMismatch {
                context: context.code.clone(),
                instance_path: String::new(),
                message,
            })?
            .into_iter()
            .next()
        {
            return Err(RepositoryError::RecordSchemaMismatch {
                context: context.code.clone(),
                instance_path: error.instance_path,
                message: error.message,
            });
        }
    }
    Ok(())
}

/// The key of [`lock_record_writes`].
pub(super) fn record_writes_lock_key(workspace_id: Uuid) -> String {
    format!("record-writes:{workspace_id}")
}

impl AttricatRepository {
    /// Takes [`lock_record_writes`] shared, unless this batch already holds it.
    pub(in super::super) async fn share_record_writes(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
    ) -> Result<(), RepositoryError> {
        let key = record_writes_lock_key(self.workspace_id.0);
        if self
            .batch_memo_on(transaction)
            .is_some_and(|memo| memo.holds_lock(&key))
        {
            return Ok(());
        }
        lock_record_writes(transaction, self.workspace_id.0, false).await
    }
}

/// Every record writer holds this workspace lock shared from before its
/// first record row lock until it commits; context creation and reparenting
/// take it exclusively, so they wait for this workspace's in-flight writers
/// without blocking other workspaces. See the lock order in `mod.rs`.
pub(super) async fn lock_record_writes(
    transaction: &mut Transaction<'_, Postgres>,
    workspace_id: Uuid,
    exclusive: bool,
) -> Result<(), RepositoryError> {
    let statement = if exclusive {
        "SELECT pg_advisory_xact_lock(hashtextextended($1, 0))"
    } else {
        "SELECT pg_advisory_xact_lock_shared(hashtextextended($1, 0))"
    };
    sqlx::query(statement)
        .bind(record_writes_lock_key(workspace_id))
        .execute(&mut **transaction)
        .await?;
    Ok(())
}
