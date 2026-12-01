//! `lock_when_referenced`: a value stays editable until another record links
//! to the record that holds it, then core refuses every change on every
//! surface.

use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use super::{
    AttricatRepository, Record, RepositoryError,
    record_commands::Revalidation,
    record_values::{RecordState, RecordValues, Selection, load_records},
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
    /// context, of a record another live record linked to when the
    /// transaction started. Both sides are taken at that point, like
    /// movement locks: a batch that creates or edits a record and then links
    /// to it is one change, so its later operations on the record are free.
    /// A blueprint migration's explicit mapping moves locked values, and a
    /// structural revalidation changes no direct value. Changes core derives
    /// from the write, such as `default_from` copies or status effects, are
    /// refused like the caller's own.
    pub(super) async fn ensure_referenced_values_unchanged(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        write: &WriteContext,
        record: &Record,
        mode: Revalidation,
    ) -> Result<(), RepositoryError> {
        if write.new_record || write.blueprint_migration || mode == Revalidation::Structural {
            return Ok(());
        }
        let locked: Vec<String> = write
            .attributes()
            .iter()
            .filter(|attribute| attribute.lock_when_referenced)
            .map(|attribute| attribute.code.clone())
            .collect();
        if locked.is_empty() || !is_referenced(transaction, self.workspace_id.0, record.id).await? {
            return Ok(());
        }
        let before = load_records(
            transaction,
            self.workspace_id.0,
            Selection::Records(&[record.id]),
            Some(&locked),
            RecordState::Before,
        )
        .await?
        .remove(&record.id)
        .unwrap_or_default();
        // The full current values are cached for the validators that follow.
        let after = write
            .after_record(transaction, self.workspace_id.0, record.id)
            .await?
            .unwrap_or_default();
        match locked
            .into_iter()
            .find(|code| !same_values(&before, &after, code))
        {
            Some(attribute) => Err(RepositoryError::ReferencedValueLocked { attribute }),
            None => Ok(()),
        }
    }
}

/// Whether attribute `code` holds the same direct values in every context.
pub(super) fn same_values(before: &RecordValues, after: &RecordValues, code: &str) -> bool {
    let inputs = |values: &RecordValues| {
        values
            .attributes
            .get(code)
            .map(|attribute| {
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
