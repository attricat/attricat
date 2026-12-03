//! Batches of record writes.

use super::*;

/// Operations a record batch may hold.
pub const MAX_RECORD_BATCH_OPERATIONS: usize = 50;

/// Scalar values, relationship targets and removals across one record batch.
pub const MAX_RECORD_BATCH_VALUES: usize = 1000;

/// Writes, status transitions and deletions applied to several records in
/// one transaction: every operation commits, or none does.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecordBatchRequest {
    pub operations: Vec<RecordBatchOperation>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum RecordBatchOperation {
    /// Creates a record. A caller-chosen `record_id` lets later operations
    /// in the same batch link to it.
    Create {
        record_id: Option<Uuid>,
        blueprint: SearchBlueprint,
        #[serde(default)]
        values: Vec<NewAttributeValue>,
        /// Files the caller staged for the blueprint's file attributes, as on
        /// `POST /v1/records`.
        #[serde(default)]
        files: Vec<NewFileAttributeValue>,
        #[serde(default)]
        system_tags: Vec<String>,
        #[serde(default = "empty_json_object")]
        system_metadata: Value,
    },
    /// Updates a record like `PUT /v1/records/{id}`.
    Update {
        record_id: Uuid,
        expected_updated_at: Option<DateTime<Utc>>,
        #[serde(default)]
        values: Vec<NewAttributeValue>,
        #[serde(default)]
        relationships: Vec<RelationshipTargets>,
        #[serde(default)]
        remove_values: Vec<AttributeValueSelector>,
        system_tags: Option<Vec<String>>,
        system_metadata: Option<Value>,
    },
    /// Deletes a record.
    Delete {
        record_id: Uuid,
        expected_updated_at: Option<DateTime<Utc>>,
    },
}

impl RecordBatchOperation {
    /// The record the operation writes, when known before it runs.
    pub fn record_id(&self) -> Option<Uuid> {
        match self {
            Self::Create { record_id, .. } => *record_id,
            Self::Update { record_id, .. } | Self::Delete { record_id, .. } => Some(*record_id),
        }
    }

    /// The permission the operation needs and the record it is checked on.
    pub fn permission(&self) -> (crate::permissions::Permission, Option<Uuid>) {
        match self {
            Self::Create { .. } => (crate::permissions::Permission::RecordsWrite, None),
            Self::Update { record_id, .. } => (
                crate::permissions::Permission::RecordsWrite,
                Some(*record_id),
            ),
            Self::Delete { record_id, .. } => (
                crate::permissions::Permission::RecordsDelete,
                Some(*record_id),
            ),
        }
    }

    pub fn value_count(&self) -> usize {
        match self {
            Self::Create { values, files, .. } => {
                values.len()
                    + files
                        .iter()
                        .map(|file| file.file_ids.len().max(1))
                        .sum::<usize>()
            }
            Self::Update {
                values,
                relationships,
                remove_values,
                ..
            } => {
                values.len()
                    + remove_values.len()
                    + relationships
                        .iter()
                        .map(|relationship| relationship.target_record_ids.len().max(1))
                        .sum::<usize>()
            }
            Self::Delete { .. } => 0,
        }
    }

    pub fn writes_relationships(&self) -> bool {
        match self {
            Self::Create { values, .. } => values
                .iter()
                .any(|value| matches!(value, NewAttributeValue::Relationship { .. })),
            Self::Update {
                values,
                relationships,
                ..
            } => {
                !relationships.is_empty()
                    || values
                        .iter()
                        .any(|value| matches!(value, NewAttributeValue::Relationship { .. }))
            }
            // Deleting a record deletes the records that are part of it,
            // which takes the relationship lock before the record rows.
            Self::Delete { .. } => true,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct RecordBatchResponse {
    pub operations: Vec<RecordBatchOperationResult>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum RecordBatchOperationResult {
    Create { record: Record },
    Update { record: Record },
    Delete { record_id: Uuid },
}
