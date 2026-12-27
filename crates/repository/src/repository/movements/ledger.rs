//! Reading which movements a record has applied, and the lines they settled.

use super::*;

impl AttricatRepository {
    /// Codes of the movements that applied to `record_id`, sorted.
    pub async fn applied_movement_codes(
        &self,
        record_id: Uuid,
    ) -> Result<Vec<String>, RepositoryError> {
        Ok(
            sqlx::query_scalar(concat!(applied_movements_sql!(), " ORDER BY movement_code"))
                .bind(self.workspace_id.0)
                .bind(record_id)
                .fetch_all(&self.pool)
                .await?,
        )
    }

    /// The movements that changed `target_id`'s balances after sequence
    /// `after`, in sequence order, at most `limit` (1 to
    /// [`MAX_MOVEMENT_LEDGER_PAGE`]). A missing target is
    /// [`RepositoryError::NotFound`], a bad page [`RepositoryError::InvalidPage`].
    /// Replaying them from the start rebuilds every balance of the target,
    /// which is what derived views such as stock valuation read.
    pub async fn movement_ledger(
        &self,
        target_id: Uuid,
        after: i64,
        limit: i64,
    ) -> Result<attricat_domain::model::MovementLedgerPage, RepositoryError> {
        use attricat_domain::model::{MovementLedgerEntry, MovementLedgerPage};
        if after < 0 || !(1..=MAX_MOVEMENT_LEDGER_PAGE).contains(&limit) {
            return Err(RepositoryError::InvalidPage(format!(
                "limit must be 1-{MAX_MOVEMENT_LEDGER_PAGE} and after must not be negative"
            )));
        }
        if !self.record_exists(target_id).await? {
            return Err(RepositoryError::NotFound("record"));
        }
        let rows: Vec<LedgerRow> = sqlx::query_as(
            r#"SELECT m.sequence, m.record_id, b.code AS record_blueprint, m.movement_code,
                      m.balance_code, m.amount, m.direction, m.applied_at
               FROM record_movement_applications m
               JOIN records r ON r.id = m.record_id AND r.workspace_id = m.workspace_id
               JOIN blueprints b ON b.id = r.blueprint_id AND b.version = r.blueprint_version
                AND b.workspace_id = r.workspace_id
               WHERE m.workspace_id = $1 AND m.target_record_id = $2 AND m.sequence > $3
               ORDER BY m.sequence LIMIT $4"#,
        )
        .bind(self.workspace_id.0)
        .bind(target_id)
        .bind(after)
        .bind(limit + 1)
        .fetch_all(&self.pool)
        .await?;
        // A reader who may read the target but not a movement record sees
        // that entry without the record, so the history stays gapless and
        // still rebuilds the balance.
        let readable = self
            .actor_readable_record_ids(&rows.iter().map(|row| row.record_id).collect::<Vec<_>>())
            .await?;
        let mut items: Vec<MovementLedgerEntry> = rows
            .into_iter()
            .map(|row| {
                let shown = Self::actor_may_read(&readable, &row.record_id);
                MovementLedgerEntry {
                    sequence: row.sequence,
                    record_id: shown.then_some(row.record_id),
                    record_blueprint: shown.then_some(row.record_blueprint),
                    movement_code: shown.then_some(row.movement_code),
                    balance: row.balance_code,
                    amount: row.amount.normalize().to_string(),
                    direction: row.direction,
                    applied_at: row.applied_at,
                }
            })
            .collect();
        let next_after =
            super::super::record_search::next_page_cursor(&mut items, limit, |entry| {
                entry.sequence
            });
        Ok(MovementLedgerPage { items, next_after })
    }

    /// The line relationships to `record_id` whose lines' movements its
    /// status applied, such as a production order's approved material lines.
    pub async fn settled_lines(
        &self,
        record_id: Uuid,
    ) -> Result<Vec<attricat_domain::model::SettledLines>, RepositoryError> {
        let rows: Vec<(String, String, Value)> = sqlx::query_as(
            r#"SELECT DISTINCT b.code, a.code, b.movements
               FROM record_movement_applications m
               JOIN records r ON r.id = m.record_id AND r.workspace_id = m.workspace_id
                AND r.deleted_at IS NULL
               JOIN blueprints b ON b.id = r.blueprint_id AND b.version = r.blueprint_version
                AND b.workspace_id = r.workspace_id
               JOIN attribute_values av ON av.record_id = m.record_id
                AND av.workspace_id = m.workspace_id AND av.active
                AND av.relationship_target_record_id = $2
               JOIN attributes a ON a.id = av.attribute_id AND a.workspace_id = av.workspace_id
               WHERE m.workspace_id = $1"#,
        )
        .bind(self.workspace_id.0)
        .bind(record_id)
        .fetch_all(&self.pool)
        .await?;
        let mut settled = BTreeSet::new();
        for (blueprint, relationship, movements) in rows {
            let movements = parse_movements(movements)?;
            // Only the link the movements trigger through settles them.
            if movements.iter().any(|movement| {
                movement
                    .apply_on
                    .iter()
                    .any(|trigger| trigger.relationship.as_deref() == Some(relationship.as_str()))
            }) {
                settled.insert(attricat_domain::model::SettledLines {
                    blueprint,
                    relationship,
                });
            }
        }
        Ok(settled.into_iter().collect())
    }

    /// Codes of the record's movements that another transaction applied. This
    /// one's have `applied_at = now()`; those of a transaction that started
    /// later, but committed while this one waited, have a later time.
    pub(super) async fn applied_movements_before(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        record_id: Uuid,
    ) -> Result<HashSet<String>, RepositoryError> {
        self.applied_movements_where(
            transaction,
            record_id,
            concat!(applied_movements_sql!(), " AND applied_at <> now()"),
        )
        .await
    }

    /// Codes of the record's movements that applied, in any transaction.
    pub(super) async fn applied_movements(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        record_id: Uuid,
    ) -> Result<HashSet<String>, RepositoryError> {
        self.applied_movements_where(transaction, record_id, applied_movements_sql!())
            .await
    }

    /// Codes the applications `sql`, a filter of `applied_movements_sql!`,
    /// selects for the record.
    pub(super) async fn applied_movements_where(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        record_id: Uuid,
        sql: &'static str,
    ) -> Result<HashSet<String>, RepositoryError> {
        Ok(sqlx::query_scalar::<_, String>(sql)
            .bind(self.workspace_id.0)
            .bind(record_id)
            .fetch_all(&mut **transaction)
            .await?
            .into_iter()
            .collect())
    }
}
