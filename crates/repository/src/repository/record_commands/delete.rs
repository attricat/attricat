//! Deleting records.

use super::*;

impl AttricatRepository {
    pub async fn delete_record(&self, record_id: Uuid) -> Result<(), RepositoryError> {
        self.delete_record_checked(record_id, None).await
    }

    /// Deletes a record, failing with [`RepositoryError::StaleRecord`] when
    /// `expected_updated_at` is set and no longer current.
    pub async fn delete_record_checked(
        &self,
        record_id: Uuid,
        expected_updated_at: Option<DateTime<Utc>>,
    ) -> Result<(), RepositoryError> {
        let mut transaction = self.pool.begin().await?;
        let (changes, event) = self
            .delete_record_in_transaction(&mut transaction, record_id, expected_updated_at)
            .await?;
        self.commit_record_mutation(transaction, changes, event)
            .await?;
        Ok(())
    }

    /// Caller-transaction seam for record deletion with an optional
    /// optimistic-concurrency precondition; see
    /// [`Self::create_record_in_transaction`] for the shared contract.
    ///
    /// The records that are part of the record (its `owned_records`) are
    /// deleted first, the deepest first, each with its own audit entry and
    /// `record.deleted` event staged in the transaction. One that cannot be
    /// deleted, such as a line with an applied movement, fails the whole
    /// delete with its own error.
    pub(in super::super) async fn delete_record_in_transaction(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        record_id: Uuid,
        expected_updated_at: Option<DateTime<Utc>>,
    ) -> Result<(Vec<AuditEventChange>, NewDomainEvent), RepositoryError> {
        // A record whose revision can own records takes the relationship
        // lock before listing them, as every link write does before writing,
        // so no record can become part of it between the listing and its
        // delete.
        let owns_records: bool = sqlx::query_scalar(
            r#"SELECT EXISTS (SELECT 1 FROM records r
                 JOIN attributes a ON a.workspace_id = r.workspace_id
                  AND a.blueprint_id = r.blueprint_id AND a.blueprint_version = r.blueprint_version
                  AND a.value_type = 'owned_records' AND a.deleted_at IS NULL
                 WHERE r.workspace_id = $1 AND r.id = $2)"#,
        )
        .bind(self.workspace_id.0)
        .bind(record_id)
        .fetch_one(&mut **transaction)
        .await?;
        if !owns_records {
            return self
                .delete_one_record_in_transaction(transaction, record_id, expected_updated_at)
                .await;
        }
        self.lock_relationship_cardinality_writes(transaction)
            .await?;
        let default_context_id = self.default_context_id(&mut **transaction).await?;
        let levels = self
            .owned_record_levels(
                transaction,
                &[record_id],
                default_context_id,
                usize::MAX,
                || unreachable!("deleting owned records has no record limit"),
            )
            .await?;
        for row in levels.iter().rev().flatten() {
            let (changes, event) = self
                .delete_one_record_in_transaction(transaction, row.id, None)
                .await?;
            self.stage_record_mutation(transaction, changes, event)
                .await?;
        }
        self.delete_one_record_in_transaction(transaction, record_id, expected_updated_at)
            .await
    }

    /// Deletes one record, without the records that are part of it.
    pub(super) async fn delete_one_record_in_transaction(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        record_id: Uuid,
        expected_updated_at: Option<DateTime<Utc>>,
    ) -> Result<(Vec<AuditEventChange>, NewDomainEvent), RepositoryError> {
        // No rule run reports on a deleted record, so its findings end here.
        // Before the record lock, the order rule runs take them in.
        sqlx::query("UPDATE rule_findings SET state=$3,resolved_at=clock_timestamp(),resolved_by_run_id=NULL,updated_at=clock_timestamp() WHERE workspace_id=$1 AND record_id=$2 AND state<>$3")
            .bind(self.workspace_id.0)
            .bind(record_id)
            .bind(attricat_domain::states::RuleFindingState::Resolved.as_str())
            .execute(&mut **transaction)
            .await?;
        let record = self.lock_record(transaction, record_id).await?;
        let before = self.record_audit_snapshot(transaction, record_id).await?;
        if expected_updated_at.is_some_and(|expected| expected != record.updated_at) {
            return Err(RepositoryError::StaleRecord);
        }
        self.ensure_record_deletable(transaction, &record).await?;
        self.ensure_owners_unlocked(transaction, record_id).await?;
        self.ensure_movement_deletable(transaction, &record).await?;
        // Withdraw live publications through the shared helper so consumers
        // receive `record.unpublished`, then drop the record's rows.
        self.clear_record_publications(transaction, record_id, "record_deleted")
            .await?;
        sqlx::query(
            "DELETE FROM record_channel_publications WHERE workspace_id = $1 AND record_id = $2",
        )
        .bind(self.workspace_id.0)
        .bind(record_id)
        .execute(&mut **transaction)
        .await?;
        let result = sqlx::query(
            "UPDATE records SET deleted_at = now(), updated_at = now() WHERE id = $1 AND workspace_id = $2 AND deleted_at IS NULL",
        )
        .bind(record_id)
        .bind(self.workspace_id.0)
        .execute(&mut **transaction)
        .await?;
        if result.rows_affected() == 0 {
            return Err(RepositoryError::NotFound("record"));
        }
        if self
            .record_counts_toward_usage(
                transaction,
                record.blueprint_id,
                record.blueprint_version,
                &record.system_tags,
            )
            .await?
        {
            self.count_record_change(transaction, -1).await?;
        }
        self.delete_record_unique_keys(transaction, record_id)
            .await?;
        let changes = Self::audit_changes(record_id, before, Vec::new(), false);
        let event = self.record_mutation_event(
            RECORD_DELETED_V1,
            &record,
            Vec::new(),
            Vec::new(),
            Vec::new(),
        );
        Ok((changes, event))
    }
}
