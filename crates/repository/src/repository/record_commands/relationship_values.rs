//! Validating relationship targets and cardinality, and writing relationship values.

use super::*;

/// The key of [`AttricatRepository::lock_relationship_cardinality_writes`].
pub(in super::super) fn relationship_cardinality_lock_key(workspace_id: Uuid) -> String {
    format!("relationship-cardinality:{workspace_id}")
}

impl AttricatRepository {
    pub(super) fn relationship_attribute(
        write: &WriteContext,
        relationship: &RelationshipTargets,
    ) -> Result<(Uuid, Vec<String>, ContextEditable), RepositoryError> {
        let attribute = write.attribute(
            relationship.attribute_id,
            relationship.attribute_code.as_deref(),
        )?;
        if attribute.value_type != ValueType::Relationship {
            return Err(RepositoryError::AttributeKindMismatch);
        }
        attribute.ensure_client_writable()?;
        Ok((
            attribute.id,
            attribute.target_blueprint_codes.clone(),
            attribute.context_editable,
        ))
    }

    pub(in super::super) async fn validate_relationship_target(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        target_record_id: Uuid,
        allowed_target_blueprints: &[String],
    ) -> Result<(), RepositoryError> {
        self.ensure_actor_may(transaction, Permission::RecordsRead, &[target_record_id])
            .await?;
        // A batch linking many records to one target reads it once; a
        // delete in the batch forgets it.
        let memo = self.batch_memo_on(transaction);
        let target = match memo.and_then(|memo| memo.target_blueprint(target_record_id)) {
            Some(target) => target,
            None => {
                let target = sqlx::query_scalar::<_, String>(
                    r#"SELECT b.code FROM records e JOIN blueprints b ON b.id = e.blueprint_id AND b.version = e.blueprint_version
                       WHERE e.id = $1 AND e.workspace_id = $2 AND e.deleted_at IS NULL"#,
                )
                .bind(target_record_id)
                .bind(self.workspace_id.0)
                .fetch_optional(&mut **transaction)
                .await?
                .ok_or(RepositoryError::NotFound("relationship target record"))?;
                if let Some(memo) = self.batch_memo_on(transaction) {
                    memo.set_target_blueprint(target_record_id, target.clone());
                }
                target
            }
        };
        // An empty set accepts any record blueprint.
        if !allowed_target_blueprints.is_empty() && !allowed_target_blueprints.contains(&target) {
            return Err(RepositoryError::RelationshipTargetTypeMismatch);
        }
        Ok(())
    }

    /// Refuses a link to a record the actor can't read. A target already
    /// linked stays allowed, so saving a record keeps links its editor can't
    /// see. This runs before the existence check, or the two answers would
    /// tell whether an unreadable record exists.
    pub(super) async fn ensure_new_targets_readable(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        targets: &BTreeSet<Uuid>,
        current: &BTreeSet<Uuid>,
    ) -> Result<(), RepositoryError> {
        let added: Vec<Uuid> = targets.difference(current).copied().collect();
        self.ensure_actor_may(transaction, Permission::RecordsRead, &added)
            .await
    }

    /// [`Self::validate_relationship_target`] for a set of targets in one
    /// query, reporting the first failing target in set order.
    pub(super) async fn validate_relationship_targets(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        targets: &BTreeSet<Uuid>,
        allowed_target_blueprints: &[String],
    ) -> Result<(), RepositoryError> {
        if targets.is_empty() {
            return Ok(());
        }
        let ids: Vec<Uuid> = targets.iter().copied().collect();
        let codes: HashMap<Uuid, String> = sqlx::query_as::<_, (Uuid, String)>(
            r#"SELECT e.id, b.code FROM records e JOIN blueprints b ON b.id = e.blueprint_id AND b.version = e.blueprint_version
               WHERE e.id = ANY($1) AND e.workspace_id = $2 AND e.deleted_at IS NULL"#,
        )
        .bind(&ids)
        .bind(self.workspace_id.0)
        .fetch_all(&mut **transaction)
        .await?
        .into_iter()
        .collect();
        for target in &ids {
            let code = codes
                .get(target)
                .ok_or(RepositoryError::NotFound("relationship target record"))?;
            // An empty set accepts any record blueprint.
            if !allowed_target_blueprints.is_empty() && !allowed_target_blueprints.contains(code) {
                return Err(RepositoryError::RelationshipTargetTypeMismatch);
            }
        }
        Ok(())
    }

    pub(super) async fn current_relationship_targets(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        record_id: Uuid,
        attribute_id: Uuid,
        context_id: Option<Uuid>,
    ) -> Result<BTreeSet<Uuid>, RepositoryError> {
        Ok(sqlx::query_scalar::<_, Uuid>(
            r#"SELECT relationship_target_record_id
               FROM attribute_values
               WHERE record_id = $1
                 AND attribute_id = $2
                 AND context_id IS NOT DISTINCT FROM $3
                 AND workspace_id = $4
                 AND relationship_target_record_id IS NOT NULL
                  AND active"#,
        )
        .bind(record_id)
        .bind(attribute_id)
        .bind(context_id)
        .bind(self.workspace_id.0)
        .fetch_all(&mut **transaction)
        .await?
        .into_iter()
        .collect())
    }

    pub(in super::super) async fn lock_relationship_cardinality_writes(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
    ) -> Result<(), RepositoryError> {
        // All relationship writers in a workspace acquire the same lock before
        // record rows, cardinality validation, or relationship mutations. A
        // single canonical key avoids opposite-order deadlocks across payloads
        // that claim more than one target while keeping workspaces independent.
        let lock_key = relationship_cardinality_lock_key(self.workspace_id.0);
        if self
            .batch_memo_on(transaction)
            .is_some_and(|memo| memo.holds_lock(&lock_key))
        {
            return Ok(());
        }
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
            .bind(lock_key)
            .execute(&mut **transaction)
            .await?;
        Ok(())
    }

    pub(super) async fn validate_relationship_cardinality(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        write: &WriteContext,
        check: CardinalityCheck<'_>,
    ) -> Result<(), RepositoryError> {
        let CardinalityCheck {
            record,
            attribute_id,
            attribute_code,
            cardinality,
            target_cardinality,
            context_id,
            target_record_id,
        } = check;
        self.validate_relationship_hierarchy(
            transaction,
            write,
            record,
            attribute_id,
            attribute_code,
            context_id,
            target_record_id,
        )
        .await?;
        let target_is_one = target_cardinality == Cardinality::One
            || write
                .family_constraints(transaction, self.workspace_id.0, record.blueprint_id)
                .await?
                .target_one_codes
                .contains(attribute_code);
        if cardinality != Cardinality::One && !target_is_one {
            return Ok(());
        }

        // A new record's key this write has not filled links nowhere yet.
        let source_conflict = if cardinality == Cardinality::One
            && !write.unwritten_key(record.id, attribute_id, context_id)
        {
            sqlx::query_scalar::<_, Uuid>(
                r#"SELECT relationship_target_record_id
               FROM attribute_values
               WHERE record_id = $1 AND attribute_id = $2
                 AND context_id IS NOT DISTINCT FROM $3
                 AND relationship_target_record_id IS NOT NULL AND active
                 AND relationship_target_record_id <> $4
                 AND workspace_id = $5
               FOR UPDATE"#,
            )
            .bind(record.id)
            .bind(attribute_id)
            .bind(context_id)
            .bind(target_record_id)
            .bind(self.workspace_id.0)
            .fetch_optional(&mut **transaction)
            .await?
        } else {
            None
        };
        if let Some(existing_target) = source_conflict {
            return Err(RepositoryError::RelationshipCardinalityConflict {
                attribute: attribute_code.to_owned(),
                context_id,
                source_record_id: record.id,
                target_record_id: existing_target,
                conflicting_source_record_id: None,
            });
        }

        // Attribute IDs are revision-local. Field identity is the blueprint
        // family plus code, so revisions with a target limit cannot claim the
        // same target merely because their attribute IDs differ.
        let target_conflict = if target_is_one {
            sqlx::query_scalar::<_, Uuid>(
                r#"SELECT av.record_id
               FROM attribute_values av
               JOIN attributes a ON a.id = av.attribute_id
               JOIN records source ON source.id = av.record_id AND source.deleted_at IS NULL
               WHERE ((a.blueprint_id = $1 AND a.code = $2)
                    OR (a.reusable_attribute_revision_id = (SELECT reusable_attribute_revision_id FROM attributes WHERE id = $7) AND a.code = $2))
                 AND a.workspace_id = $6 AND av.workspace_id = $6
                 AND av.context_id IS NOT DISTINCT FROM $3
                 AND av.relationship_target_record_id = $4 AND av.active
                 AND av.record_id <> $5
               FOR UPDATE OF av"#,
            )
            .bind(record.blueprint_id)
            .bind(attribute_code)
            .bind(context_id)
            .bind(target_record_id)
            .bind(record.id)
            .bind(self.workspace_id.0)
            .bind(attribute_id)
            .fetch_optional(&mut **transaction)
            .await?
        } else {
            None
        };
        if let Some(conflicting_source_record_id) = target_conflict {
            return Err(RepositoryError::RelationshipCardinalityConflict {
                attribute: attribute_code.to_owned(),
                context_id,
                source_record_id: record.id,
                target_record_id,
                conflicting_source_record_id: Some(conflicting_source_record_id),
            });
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) async fn insert_relationship_value(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        write: &WriteContext,
        record: &Record,
        attribute_id: Uuid,
        context_id: Option<Uuid>,
        target_record_id: Uuid,
        active: bool,
    ) -> Result<AttributeValue, RepositoryError> {
        // The caller holds the record lock and resolved the attribute from
        // the same write context.
        let record_id = record.id;
        write.values_changed();
        if active {
            let attribute = write
                .by_id(attribute_id)
                .filter(|attribute| attribute.value_type == ValueType::Relationship)
                .ok_or(RepositoryError::AttributeNotApplicable)?;
            let (cardinality, target_cardinality) = attribute.relationship_cardinalities()?;
            self.validate_relationship_cardinality(
                transaction,
                write,
                CardinalityCheck {
                    record,
                    attribute_id,
                    attribute_code: &attribute.code,
                    cardinality,
                    target_cardinality,
                    context_id,
                    target_record_id,
                },
            )
            .await?;
        }
        let archived = if write.unwritten_key(record_id, attribute_id, context_id) {
            None
        } else {
            self.archive_current_value(
                transaction,
                record_id,
                attribute_id,
                context_id,
                Some(target_record_id),
            )
            .await?
        };
        write.mark_written(record_id, attribute_id, context_id);

        if !active {
            return Ok(archived
                .map(|mut value| {
                    value.active = false;
                    value
                })
                .unwrap_or(AttributeValue {
                    id: Uuid::new_v4(),
                    record_id,
                    attribute_id,
                    value: Value::Null,
                    relationship_target_record_id: Some(target_record_id),
                    active: false,
                    context_id,
                    created_at: Utc::now(),
                }));
        }

        Ok(sqlx::query_as::<_, Db<AttributeValue>>(
            r#"INSERT INTO attribute_values (id, workspace_id, record_id, attribute_id, context_id, relationship_target_record_id, active)
               VALUES ($1, $2, $3, $4, $5, $6, $7)
               RETURNING id, record_id, attribute_id, 'null'::jsonb AS value, relationship_target_record_id, context_id, active, created_at"#,
        )
        .bind(Uuid::new_v4()).bind(self.workspace_id.0).bind(record_id).bind(attribute_id).bind(context_id)
        .bind(target_record_id).bind(active).fetch_one(&mut **transaction).await?
        .into_domain())
    }
}
