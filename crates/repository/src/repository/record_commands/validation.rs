//! Record locks, contexts and record schema validation.

use super::*;

impl AttricatRepository {
    pub(in super::super) async fn resolve_context_id(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        context_id: Option<Uuid>,
    ) -> Result<Option<Uuid>, RepositoryError> {
        let workspace_id = self.workspace_id.0;
        // The default context cannot be deleted: a batch finds it once.
        const DEFAULT_CONTEXT_MEMO: &str = "default_context";
        let default = self
            .batch_memo()
            .and_then(|memo| memo.cached::<Uuid>(DEFAULT_CONTEXT_MEMO, &()));
        if let Some(default) = default
            && context_id.is_none_or(|context_id| context_id == default)
        {
            return Ok(Some(default));
        }
        let context_id = match context_id {
            Some(context_id) => context_id,
            None => sqlx::query_scalar::<_, Uuid>(
                "SELECT id FROM attribute_contexts WHERE workspace_id = $1 AND code = 'default'",
            )
            .bind(workspace_id)
            .fetch_optional(&mut **transaction)
            .await?
            .ok_or(RepositoryError::InvalidContext)?,
        };
        let exists = sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS (SELECT 1 FROM attribute_contexts WHERE id = $1 AND workspace_id = $2)",
        )
        .bind(context_id)
        .bind(workspace_id)
        .fetch_one(&mut **transaction)
        .await?;
        if !exists {
            return Err(RepositoryError::InvalidContext);
        }
        if default.is_none()
            && let Some(memo) = self.batch_memo()
            && self
                .context_tree_in(transaction)
                .await?
                .default_context()
                .is_ok_and(|node| node.id == context_id)
        {
            memo.cache(DEFAULT_CONTEXT_MEMO, &(), context_id);
        }
        Ok(Some(context_id))
    }

    pub(in super::super) async fn validate_context_editable(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        context_id: Option<Uuid>,
        context_editable: ContextEditable,
    ) -> Result<(), RepositoryError> {
        if context_editable == ContextEditable::Default {
            let is_default = sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS (SELECT 1 FROM attribute_contexts WHERE id = $1 AND workspace_id = $2 AND code = 'default')",
            )
            .bind(context_id.ok_or(RepositoryError::InvalidContext)?)
            .bind(self.workspace_id.0)
            .fetch_one(&mut **transaction)
            .await?;
            if !is_default {
                return Err(RepositoryError::DefaultContextOnly);
            }
        }
        Ok(())
    }

    pub(in super::super) async fn lock_record(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        record_id: Uuid,
    ) -> Result<Record, RepositoryError> {
        self.share_record_writes(transaction).await?;
        sqlx::query_as::<_, Db<Record>>(
            r#"SELECT id, blueprint_id, blueprint_version, projections, system_tags, system_metadata, ('attricat.sample'=ANY(system_tags)) AS is_sample, created_at, updated_at, deleted_at
               FROM records WHERE id = $1 AND workspace_id = $2 AND deleted_at IS NULL FOR UPDATE"#,
        )
        .bind(record_id)
        .bind(self.workspace_id.0)
        .fetch_optional(&mut **transaction)
        .await?
        .into_domain()
        .ok_or(RepositoryError::NotFound("record"))
    }

    /// [`Self::lock_record`] for several records in one query, in ID order.
    pub(in super::super) async fn lock_records(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        record_ids: &BTreeSet<Uuid>,
    ) -> Result<(), RepositoryError> {
        self.share_record_writes(transaction).await?;
        let ids: Vec<Uuid> = record_ids.iter().copied().collect();
        let locked: Vec<Uuid> = sqlx::query_scalar(
            "SELECT id FROM records WHERE id = ANY($1) AND workspace_id = $2 AND deleted_at IS NULL ORDER BY id FOR UPDATE",
        )
        .bind(&ids)
        .bind(self.workspace_id.0)
        .fetch_all(&mut **transaction)
        .await?;
        if locked.len() != ids.len() {
            return Err(RepositoryError::NotFound("record"));
        }
        Ok(())
    }

    /// [`Self::lock_record`] and the workspace's generations as this
    /// transaction sees them, in one query.
    pub(in super::super) async fn lock_record_with_generations(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        record_id: Uuid,
    ) -> Result<(Record, Option<WorkspaceGenerations>), RepositoryError> {
        #[derive(sqlx::FromRow)]
        struct Row {
            #[sqlx(flatten)]
            record: Db<Record>,
            attricat_generation: Option<i64>,
            contexts_generation: Option<i64>,
            extensions_generation: Option<i64>,
            access_generation: Option<i64>,
        }
        self.share_record_writes(transaction).await?;
        let row = sqlx::query_as::<_, Row>(
            r#"SELECT e.id, e.blueprint_id, e.blueprint_version, e.projections, e.system_tags, e.system_metadata, ('attricat.sample'=ANY(e.system_tags)) AS is_sample, e.created_at, e.updated_at, e.deleted_at,
                      w.attricat_generation, w.contexts_generation, w.extensions_generation, w.access_generation
               FROM records e LEFT JOIN workspaces w ON w.id = e.workspace_id
               WHERE e.id = $1 AND e.workspace_id = $2 AND e.deleted_at IS NULL FOR UPDATE OF e"#,
        )
        .bind(record_id)
        .bind(self.workspace_id.0)
        .fetch_optional(&mut **transaction)
        .await?
        .ok_or(RepositoryError::NotFound("record"))?;
        let generations = WorkspaceGenerations::from_columns(
            row.attricat_generation,
            row.contexts_generation,
            row.extensions_generation,
            row.access_generation,
        );
        Ok((row.record.into_domain(), generations))
    }

    pub(super) async fn insert_record(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        record_id: Uuid,
        blueprint_id: Uuid,
        blueprint_version: i64,
        system_tags: Vec<String>,
        system_metadata: Value,
    ) -> Result<Record, RepositoryError> {
        self.share_record_writes(transaction).await?;
        self.ensure_blueprint_not_archived(transaction, blueprint_id)
            .await?;
        sqlx::query_as::<_, Db<Record>>(
            r#"INSERT INTO records (id, workspace_id, blueprint_id, blueprint_version, projections, system_tags, system_metadata)
               SELECT $1, $2, b.id, b.version, $3, $4, $5
               FROM blueprints b
                WHERE b.id = $6 AND b.version = $7 AND b.workspace_id = $2 AND b.kind = 'record' AND b.status = 'published' AND b.deleted_at IS NULL
                RETURNING id, blueprint_id, blueprint_version, projections, system_tags, system_metadata, ('attricat.sample'=ANY(system_tags)) AS is_sample, created_at, updated_at, deleted_at"#,
        )
        .bind(record_id)
        .bind(self.workspace_id.0)
        .bind(empty_projections())
        .bind(system_tags)
        .bind(system_metadata)
        .bind(blueprint_id)
        .bind(blueprint_version)
        .fetch_optional(&mut **transaction)
        .await?
        .into_domain()
        .ok_or(RepositoryError::NotFound("blueprint version"))
    }

    /// The shared validation step of every record write; see [`Revalidation`].
    pub(in super::super) async fn validate_record_schema_with(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        record: &Record,
        mode: Revalidation,
    ) -> Result<(), RepositoryError> {
        let write = WriteContext::load(transaction, self.workspace_id.0, record).await?;
        self.validate_record_schema_in(transaction, &write, record, mode)
            .await
    }

    pub(in super::super) async fn validate_record_schema_in(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        write: &WriteContext,
        record: &Record,
        mode: Revalidation,
    ) -> Result<(), RepositoryError> {
        let tree = &write.tree;
        // The write's own status changes, validated before system effects
        // (approval voids) add transitions of their own.
        let changes = match mode {
            Revalidation::Write => {
                self.checked_status_changes(transaction, record, write)
                    .await?
            }
            Revalidation::Structural => Vec::new(),
        };
        if mode == Revalidation::Write {
            self.ensure_owned_record_writable(transaction, write, record)
                .await?;
        }
        let assigned = self
            .validate_principal_values(transaction, record, write, mode)
            .await?;
        if mode == Revalidation::Write {
            self.apply_status_effects_in(transaction, record, write)
                .await?;
            self.notify_assignments_on(transaction, record.id, &assigned)
                .await?;
        }
        self.ensure_movement_values_unchanged(transaction, write, record)
            .await?;
        self.ensure_movement_lines_open(transaction, write, record)
            .await?;
        self.ensure_referenced_values_unchanged(transaction, write, record, mode)
            .await?;
        if mode == Revalidation::Write {
            // Movements a transition applies change other records through
            // this same seam, so the call is boxed. A target an edit's
            // movement creates is part of the edit, which a usage limit never
            // refuses; a new record was already checked against it.
            let repository = if write.new_record {
                self.clone()
            } else {
                self.editing_past_usage_limits()
            };
            Box::pin(repository.apply_status_movements_in(transaction, write, record, &changes))
                .await?;
        }
        // Every value write validates here, so unique keys stay current.
        self.sync_record_unique_keys(transaction, write, record)
            .await?;
        const RECORD_SCHEMA_MEMO: &str = "record_schema";
        let revision = (record.blueprint_id, record.blueprint_version);
        let memoized = self
            .batch_memo()
            .and_then(|memo| memo.cached::<Option<Value>>(RECORD_SCHEMA_MEMO, &revision));
        let record_schema = match memoized {
            Some(record_schema) => record_schema,
            None => {
                let record_schema = match self
                    .cached_published_revision(record.blueprint_id, record.blueprint_version)
                    .await
                {
                    Some(revision) => revision.0.record_schema.clone(),
                    None => sqlx::query_scalar::<_, Option<Value>>(
                        "SELECT record_schema FROM blueprints WHERE id = $1 AND version = $2 AND workspace_id = $3 AND deleted_at IS NULL",
                    )
                    .bind(record.blueprint_id)
                    .bind(record.blueprint_version)
                    .bind(self.workspace_id.0)
                    .fetch_one(&mut **transaction)
                    .await?,
                };
                if let Some(memo) = self.batch_memo() {
                    memo.cache(RECORD_SCHEMA_MEMO, &revision, record_schema.clone());
                }
                record_schema
            }
        };
        let record = write
            .after_record(transaction, self.workspace_id.0, record.id)
            .await?
            .unwrap_or_else(|| {
                RecordValues::empty(record.id, record.blueprint_id, record.blueprint_version)
            });
        if let Some(record_schema) = &record_schema {
            validate_json_record_schema(tree, &record, record_schema)?;
        }
        self.enforce_declarative_checks(
            transaction,
            record_schema.as_ref(),
            write.enabled_rules.as_deref(),
            tree,
            &record,
            &changes,
        )
        .await
    }

    /// The validation tail for writes that change stored values without the
    /// update seam (file references, reusable attribute attachment):
    /// [`Self::validate_record_schema_with`] with its status side effects, then the
    /// rebuilt preview. Returns the stored record.
    pub(in super::super) async fn revalidate_record(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        record: &Record,
    ) -> Result<Record, RepositoryError> {
        let write = WriteContext::load(transaction, self.workspace_id.0, record).await?;
        self.validate_record_schema_in(transaction, &write, record, Revalidation::Write)
            .await?;
        let preview = write.preview(transaction, record.id).await?;
        self.store_preview(transaction, record.id, preview).await
    }
}
