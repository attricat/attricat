//! Status locks on attributes and records.

use super::*;

/// A context whose saved effective status locks some of the record.
struct ActiveLock<'a> {
    context: &'a ContextNode,
    /// The status attribute declaring the lock.
    attribute_code: &'a str,
    status: String,
    coverage: StatusCoverage,
}

impl AttricatRepository {
    /// Rejects changes to attributes locked by a context's status at the start
    /// of the transaction. Moving into a locked status may carry final edits;
    /// leaving one must be a pure status change through an explicit edge.
    pub(super) async fn check_status_locks(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        record: &Record,
        attributes: &[StatusAttribute],
        write: &WriteContext,
    ) -> Result<(), RepositoryError> {
        let tree = &write.tree;
        let locks = Self::active_locks(record, attributes, tree)?;
        if locks.is_empty() {
            return Ok(());
        }
        let before = self
            .record_values(transaction, record, RecordState::Before)
            .await?;
        let after = write
            .after_record(transaction, self.workspace_id.0, record.id)
            .await?
            .unwrap_or_else(|| {
                RecordValues::empty(record.id, record.blueprint_id, record.blueprint_version)
            });
        let all_codes = attribute_codes(&[&before, &after]);
        for lock in locks {
            let path = tree.path(lock.context.id, true)?;
            let codes: Vec<&str> = match &lock.coverage {
                StatusCoverage::All => all_codes.clone(),
                StatusCoverage::Attributes(codes) => codes.iter().map(String::as_str).collect(),
            };
            if let Some(code) = codes.into_iter().find(|code| {
                lock.coverage.covers(code, lock.attribute_code)
                    && effective(&before, &path, code) != effective(&after, &path, code)
            }) {
                return Err(RepositoryError::RecordLocked {
                    attribute: code.to_owned(),
                    context: lock.context.code.clone(),
                    status: lock.status,
                });
            }
        }
        Ok(())
    }

    /// Every context whose saved effective status declares a lock.
    fn active_locks<'a>(
        record: &Record,
        attributes: &'a [StatusAttribute],
        tree: &'a ContextTree,
    ) -> Result<Vec<ActiveLock<'a>>, RepositoryError> {
        let projection = record.projections.get("preview").unwrap_or(&Value::Null);
        let mut locks = Vec::new();
        let controlled: Vec<&StatusAttribute> = attributes
            .iter()
            .filter(|attribute| has_record_controls(&attribute.schema))
            .collect();
        if controlled.is_empty() {
            return Ok(locks);
        }
        let paths = context_paths(tree)?;
        for attribute in controlled {
            for (context, path) in &paths {
                let status = effective_projection(
                    projection,
                    tree,
                    path,
                    attribute.inherit,
                    &attribute.code,
                );
                if let Some(coverage) = status_lock(&attribute.schema, &status) {
                    locks.push(ActiveLock {
                        context,
                        attribute_code: &attribute.code,
                        status: label(&status),
                        coverage,
                    });
                }
            }
        }
        Ok(locks)
    }

    /// Rejects a direct write to `attribute_code` in `context_id` (file
    /// uploads, links and reorders, which bypass value reconstruction) when a
    /// status locks it in that context or a context that inherits from it.
    pub(in super::super) async fn ensure_attribute_unlocked(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        record: &Record,
        attribute_code: &str,
        context_id: Uuid,
    ) -> Result<(), RepositoryError> {
        let attributes = Self::status_attributes(transaction, record).await?;
        if !attributes
            .iter()
            .any(|attribute| has_record_controls(&attribute.schema))
        {
            return Ok(());
        }
        let tree = ContextTree::load(transaction, self.workspace_id.0).await?;
        let inherit = sqlx::query_scalar::<_, String>(
            "SELECT context_fallback FROM attributes WHERE code = $4 AND ((blueprint_id = $1 AND blueprint_version = $2) OR record_id = $3) AND deleted_at IS NULL",
        )
        .bind(record.blueprint_id)
        .bind(record.blueprint_version)
        .bind(record.id)
        .bind(attribute_code)
        .fetch_optional(&mut **transaction)
        .await?
        .is_none_or(|fallback| fallback != ContextFallback::None.as_str());
        if tree.get(context_id).is_none() {
            return Err(RepositoryError::InvalidContext);
        }
        for lock in Self::active_locks(record, &attributes, &tree)? {
            if lock.coverage.covers(attribute_code, lock.attribute_code)
                && tree.path(lock.context.id, inherit)?.contains(&context_id)
            {
                return Err(RepositoryError::RecordLocked {
                    attribute: attribute_code.to_owned(),
                    context: lock.context.code.clone(),
                    status: lock.status,
                });
            }
        }
        Ok(())
    }

    /// A record with any locked content cannot be deleted; a correction
    /// transition must unlock it first.
    pub(in super::super) async fn ensure_record_deletable(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        record: &Record,
    ) -> Result<(), RepositoryError> {
        let attributes = Self::status_attributes(transaction, record).await?;
        if !attributes
            .iter()
            .any(|attribute| has_record_controls(&attribute.schema))
        {
            return Ok(());
        }
        let tree = ContextTree::load(transaction, self.workspace_id.0).await?;
        if let Some(lock) = Self::active_locks(record, &attributes, &tree)?
            .into_iter()
            .next()
        {
            return Err(RepositoryError::RecordLocked {
                attribute: "*".to_owned(),
                context: lock.context.code.clone(),
                status: lock.status,
            });
        }
        Ok(())
    }
}
