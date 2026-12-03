//! Applying a pack's sample records and their files.

use super::*;

impl AttricatRepository {
    /// Creates a staged sample record from its canonical plan evidence.
    pub(in super::super) async fn apply_sample_record_step(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        plan_id: Uuid,
        step: &PendingApplicationStep,
        object_store: &dyn ObjectStore,
    ) -> Result<(Value, Vec<crate::domain_events::NewDomainEvent>), RepositoryError> {
        let workspace_id = self.workspace_id.0;
        Ok({
            let (blueprint_id, blueprint_version, canonical_digest, canonical_input) = sqlx::query_as::<_, (Uuid, i64, String, Value)>(
            "SELECT blueprint_id,blueprint_version,canonical_declaration_sha256,canonical_input FROM solution_pack_plan_sample_records WHERE workspace_id=$1 AND plan_id=$2 AND logical_key=$3 AND target_id=$4 FOR UPDATE",
        )
        .bind(workspace_id).bind(plan_id).bind(&step.logical_key).bind(step.target_id)
        .fetch_optional(&mut **tx).await?
        .ok_or_else(|| RepositoryError::InvalidSolutionPackPlan("sample staging evidence is missing".into()))?;
            let sample: SampleRecord = serde_json::from_value(
                canonical_input
                    .get("record")
                    .cloned()
                    .unwrap_or(Value::Null),
            )
            .map_err(|_| {
                RepositoryError::InvalidSolutionPackPlan("sample staging input is invalid".into())
            })?;
            let contexts = self
                .sample_context_ids(tx, plan_id, sample_record_contexts(&sample))
                .await?;
            let file_values = sample.files.clone();
            let mut values = sample
                .facts
                .into_iter()
                .map(|fact| NewAttributeValue::Scalar {
                    attribute_id: None,
                    attribute_code: fact.attribute.rsplit('/').next().map(str::to_owned),
                    context_id: fact.context.as_ref().map(|context| contexts[context]),
                    value: fact.value,
                })
                .collect::<Vec<_>>();
            for relationship in sample.relationships {
                let target_ids = sqlx::query_as::<_, (String, Uuid)>(
                "SELECT logical_key,target_id FROM solution_pack_plan_sample_records WHERE workspace_id=$1 AND plan_id=$2 AND logical_key=ANY($3)",
            )
            .bind(workspace_id).bind(plan_id).bind(&relationship.targets)
            .fetch_all(&mut **tx).await?
            .into_iter().collect::<std::collections::BTreeMap<_, _>>();
                if target_ids.len() != relationship.targets.len() {
                    return Err(RepositoryError::InvalidSolutionPackPlan(
                        "sample relationship target evidence is missing".into(),
                    ));
                }
                for target in relationship.targets {
                    values.push(NewAttributeValue::Relationship {
                        attribute_id: None,
                        attribute_code: relationship
                            .attribute
                            .rsplit('/')
                            .next()
                            .map(str::to_owned),
                        context_id: relationship
                            .context
                            .as_ref()
                            .map(|context| contexts[context]),
                        target_record_id: target_ids[&target],
                    });
                }
            }
            let (record, changes, event) = self
                .create_record_in_transaction(
                    tx,
                    ChosenIdRecordCreate {
                        record_id: step.target_id,
                        blueprint_id,
                        blueprint_version,
                        values,
                        files: super::super::super::record_commands::CreateFileValues::None,
                        system_tags: vec![SAMPLE_SYSTEM_TAG.to_owned()],
                        system_metadata: serde_json::json!({}),
                        host_sample_marker: true,
                    },
                )
                .await
                .map_err(solution_pack_mutation_error)?;
            // Bundled files are attached in the same transaction before
            // the write is staged, and the record is validated again
            // and its preview refreshed with them, like an ordinary
            // file write.
            let file_count = self
                .attach_sample_files(
                    tx,
                    plan_id,
                    record.id,
                    &file_values,
                    &contexts,
                    object_store,
                )
                .await?;
            if file_count > 0 {
                self.revalidate_record(tx, &record)
                    .await
                    .map_err(solution_pack_mutation_error)?;
            }
            let mut record_repository = self.clone();
            if let Some(audit) = record_repository.audit_context.as_mut() {
                audit.target = serde_json::json!({"type":"record","id":record.id});
            }
            record_repository
                .stage_record_mutation(tx, changes, event)
                .await?;
            (
                {
                    let mut result = serde_json::json!({"id":record.id,"blueprint_id":record.blueprint_id,"blueprint_version":record.blueprint_version,"is_sample":true,"canonical_declaration_sha256":canonical_digest});
                    if file_count > 0 {
                        result["file_count"] = file_count.into();
                    }
                    result
                },
                Vec::new(),
            )
        })
    }

    /// Workspace context ids of the pack contexts a sample record uses, from
    /// the plan's reviewed context mappings.
    pub(in super::super) async fn sample_context_ids(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        plan_id: Uuid,
        keys: std::collections::BTreeSet<&str>,
    ) -> Result<std::collections::BTreeMap<String, Uuid>, RepositoryError> {
        if keys.is_empty() {
            return Ok(Default::default());
        }
        let keys = keys.into_iter().map(str::to_owned).collect::<Vec<_>>();
        let contexts = sqlx::query_as::<_, (String, Uuid)>(
            "SELECT m.logical_key,m.target_id FROM solution_pack_plan_mappings m JOIN attribute_contexts c ON c.workspace_id=m.workspace_id AND c.id=m.target_id AND c.code=m.target_code WHERE m.workspace_id=$1 AND m.plan_id=$2 AND m.resource_kind='context' AND m.logical_key=ANY($3)",
        )
        .bind(self.workspace_id.0)
        .bind(plan_id)
        .bind(&keys)
        .fetch_all(&mut **tx)
        .await?
        .into_iter()
        .collect::<std::collections::BTreeMap<_, _>>();
        if contexts.len() != keys.len() {
            return Err(RepositoryError::SolutionPackPlanStale);
        }
        Ok(contexts)
    }

    /// Attaches bundled sample files to a just-created sample record through
    /// ordinary file storage. Each bundled path becomes one ordinary file the
    /// first time a sample record attaches it; later references link it.
    pub(in super::super) async fn attach_sample_files(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        plan_id: Uuid,
        record_id: Uuid,
        values: &[crate::solution_pack_sample_data::SampleFileValue],
        contexts: &std::collections::BTreeMap<String, Uuid>,
        object_store: &dyn ObjectStore,
    ) -> Result<usize, RepositoryError> {
        if values.is_empty() {
            return Ok(0);
        }
        let workspace_id = self.workspace_id.0;
        let record = self.lock_record(tx, record_id).await?;
        let default_context: Uuid = sqlx::query_scalar(
            "SELECT id FROM attribute_contexts WHERE workspace_id=$1 AND code='default'",
        )
        .bind(workspace_id)
        .fetch_one(&mut **tx)
        .await?;
        let paths = values
            .iter()
            .flat_map(|value| &value.files)
            .map(|file| file.path.as_str())
            .collect::<Vec<_>>();
        let staged = sqlx::query_as::<_, (String, Uuid, String, String, String, i64, String)>(
            "SELECT path,file_id,object_key,filename,media_type,byte_size,sha256 FROM solution_pack_plan_sample_files WHERE workspace_id=$1 AND plan_id=$2 AND path=ANY($3)",
        )
        .bind(workspace_id)
        .bind(plan_id)
        .bind(&paths)
        .fetch_all(&mut **tx)
        .await?
        .into_iter()
        .map(|(path, file_id, object_key, filename, media_type, byte_size, sha256)| {
            (path, (file_id, object_key, filename, media_type, byte_size, sha256))
        })
        .collect::<std::collections::HashMap<_, _>>();
        let staged_ids = staged
            .values()
            .map(|(file_id, ..)| *file_id)
            .collect::<Vec<_>>();
        // Files an earlier sample record of this application already created.
        let mut created = sqlx::query_scalar::<_, Uuid>(
            "SELECT id FROM files WHERE workspace_id=$1 AND id=ANY($2)",
        )
        .bind(workspace_id)
        .bind(&staged_ids)
        .fetch_all(&mut **tx)
        .await?
        .into_iter()
        .collect::<std::collections::HashSet<_>>();
        let mut attached = 0;
        for value in values {
            let code = value.attribute.rsplit('/').next().unwrap_or_default();
            let (attribute_id, _, context_editable) =
                self.file_upload_attribute(tx, &record, code).await?;
            let context_id = value
                .context
                .as_ref()
                .map_or(default_context, |context| contexts[context]);
            self.validate_context_editable(tx, Some(context_id), context_editable)
                .await?;
            self.ensure_attribute_unlocked(tx, &record, code, context_id)
                .await?;
            let value_id: Uuid = sqlx::query_scalar(
                "INSERT INTO attribute_values (id, workspace_id, record_id, attribute_id, context_id, active) VALUES ($1, $2, $3, $4, $5, true) RETURNING id",
            )
            .bind(Uuid::new_v4())
            .bind(workspace_id)
            .bind(record_id)
            .bind(attribute_id)
            .bind(context_id)
            .fetch_one(&mut **tx)
            .await?;
            for (position, file) in value.files.iter().enumerate() {
                let (file_id, object_key, filename, media_type, byte_size, sha256) =
                    staged.get(&file.path).cloned().ok_or_else(|| {
                        RepositoryError::InvalidSolutionPackPlan(
                            "sample file staging evidence is missing".into(),
                        )
                    })?;
                if filename != file.filename || media_type != file.media_type {
                    return Err(RepositoryError::InvalidSolutionPackPlan(
                        "sample file staging evidence is inconsistent".into(),
                    ));
                }
                if created.insert(file_id) {
                    verify_stored_object(object_store, &object_key, byte_size, &sha256).await?;
                    self.insert_file_in_transaction(
                        tx,
                        file_id,
                        crate::repository::NewUploadedFile {
                            original_filename: filename.clone(),
                            display_filename: filename,
                            mime_type: media_type,
                            byte_size: byte_size as u64,
                            sha256,
                            object_key,
                        },
                        super::super::super::files::UploadClaim::Immediate,
                    )
                    .await?;
                }
                self.insert_attribute_file_reference_in_transaction(
                    tx,
                    value_id,
                    file_id,
                    position as i32,
                )
                .await?;
                attached += 1;
            }
        }
        Ok(attached)
    }
}
