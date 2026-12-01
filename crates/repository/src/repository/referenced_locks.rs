//! `lock_when_referenced`: a value stays editable until another record links
//! to the record that holds it, then core refuses every change on every
//! surface.

use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use super::{
    AttricatRepository, Record, RepositoryError,
    record_values::{AttributeValues, RecordValues},
    references::is_referenced,
    write_context::WriteContext,
};

impl AttricatRepository {
    /// Whether another live record links to `record_id`, which locks its
    /// `lock_when_referenced` values.
    pub async fn record_is_referenced(&self, record_id: Uuid) -> Result<bool, RepositoryError> {
        let mut connection = self.pool.acquire().await?;
        is_referenced(&mut connection, self.workspace_id.0, record_id).await
    }

    /// Rejects a write that changes a `lock_when_referenced` value, in any
    /// context, of a record another live record links to. A record created
    /// by this transaction is still being set up, so its values are free,
    /// and a blueprint migration's explicit mapping moves them.
    pub(super) async fn ensure_referenced_values_unchanged(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        write: &WriteContext,
        record: &Record,
    ) -> Result<(), RepositoryError> {
        if write.new_record || write.blueprint_migration {
            return Ok(());
        }
        let locked: Vec<&str> = write
            .attributes()
            .iter()
            .filter(|attribute| attribute.lock_when_referenced)
            .map(|attribute| attribute.code.as_str())
            .collect();
        if locked.is_empty() {
            return Ok(());
        }
        let (before, after) = self.before_and_after(transaction, write, record.id).await?;
        let Some(changed) = locked
            .into_iter()
            .find(|code| !same_values(&before, &after, code))
        else {
            return Ok(());
        };
        if is_referenced(transaction, self.workspace_id.0, record.id).await? {
            return Err(RepositoryError::ReferencedValueLocked {
                attribute: changed.to_owned(),
            });
        }
        Ok(())
    }
}

/// Whether attribute `code` holds the same direct values in every context.
fn same_values(before: &RecordValues, after: &RecordValues, code: &str) -> bool {
    let inputs = |values: &RecordValues| {
        values
            .attributes
            .get(code)
            .map(|attribute: &AttributeValues| {
                attribute
                    .by_context
                    .iter()
                    .map(|(context, value)| (*context, value.key_input()))
                    .collect::<std::collections::BTreeMap<_, _>>()
            })
            .unwrap_or_default()
    };
    inputs(before) == inputs(after)
}
