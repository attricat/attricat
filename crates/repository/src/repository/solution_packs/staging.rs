//! Staging sample files and presentation assets for a plan, and cleaning them up.

use super::*;

/// Marks staged sample-file uploads of the given plans for immediate cleanup.
/// Files already attached to a sample record no longer have an intent.
pub(super) async fn expire_sample_file_staging(
    tx: &mut Transaction<'_, Postgres>,
    workspace_id: Uuid,
    plan_ids: &[Uuid],
) -> Result<(), RepositoryError> {
    sqlx::query("UPDATE file_upload_intents SET cleanup_after=clock_timestamp() WHERE workspace_id=$1 AND state='pending' AND object_key IN (SELECT object_key FROM solution_pack_plan_sample_files WHERE workspace_id=$1 AND plan_id=ANY($2))")
        .bind(workspace_id)
        .bind(plan_ids)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// Reserves a plan's sample dataset identity and records its sample records
/// and staged files. Staged files stay claimable for the plan lifetime and
/// the sample application's resumability window.
pub(super) async fn insert_plan_sample_staging(
    tx: &mut Transaction<'_, Postgres>,
    workspace_id: Uuid,
    plan_id: Uuid,
    pack: &ValidatedSolutionPack,
    draft: &SolutionPackPlanDraft,
    staged_sample_files: &[StagedSampleFile],
    expires_at: DateTime<Utc>,
) -> Result<(), RepositoryError> {
    let sample = pack.sample_data().expect("selected sample exists");
    let manifest = pack.manifest();
    let reservation = sqlx::query("INSERT INTO solution_pack_sample_dataset_reservations (workspace_id,pack_id,pack_version,archive_sha256,sample_declaration_sha256,plan_id) VALUES ($1,$2,$3,$4,$5,$6)")
        .bind(workspace_id)
        .bind(&manifest.id)
        .bind(&manifest.version)
        .bind(pack.archive_sha256())
        .bind(&sample.canonical_sha256)
        .bind(plan_id)
        .execute(&mut **tx)
        .await;
    if let Err(error) = reservation {
        if error
            .as_database_error()
            .is_some_and(|database| database.is_unique_violation())
        {
            return Err(RepositoryError::InvalidSolutionPackPlan(
                "this exact sample dataset identity is permanently reserved by its original plan; retry that plan instead".into(),
            ));
        }
        return Err(error.into());
    }
    let mut sample_rows = SampleRecordRows::default();
    for (position, record_index) in sample.target_first_order.iter().copied().enumerate() {
        let record = &sample.declaration.records[record_index];
        let mapping = draft
            .mappings
            .iter()
            .find(|mapping| mapping.logical_key == record.blueprint)
            .ok_or_else(|| {
                RepositoryError::InvalidSolutionPackPlan(format!(
                    "sample record '{}' blueprint mapping is missing",
                    record.key
                ))
            })?;
        let action = draft
            .actions
            .iter()
            .find(|action| action.logical_key == record.blueprint)
            .ok_or_else(|| {
                RepositoryError::InvalidSolutionPackPlan(format!(
                    "sample record '{}' blueprint action is missing",
                    record.key
                ))
            })?;
        if !action.action.provides_target() || mapping.target_version.is_none() {
            return Err(RepositoryError::InvalidSolutionPackPlan(format!(
                "sample record '{}' requires a published mapped or created blueprint",
                record.key
            )));
        }
        let sample_mapping = draft
            .mappings
            .iter()
            .find(|candidate| candidate.logical_key == record.key)
            .expect("selected sample mapping exists");
        let (canonical_input, record_digest) = canonical_sample_input(pack, record);
        sample_rows.positions.push(position as i32);
        sample_rows.logical_keys.push(record.key.clone());
        sample_rows.target_ids.push(sample_mapping.target_id);
        sample_rows
            .blueprint_logical_keys
            .push(record.blueprint.clone());
        sample_rows.blueprint_ids.push(mapping.target_id);
        sample_rows
            .blueprint_versions
            .push(mapping.target_version.expect("checked"));
        sample_rows.digests.push(record_digest);
        sample_rows.scalar_counts.push(record.facts.len() as i32);
        sample_rows.relationship_target_counts.push(
            record
                .relationships
                .iter()
                .map(|relationship| relationship.targets.len() as i32)
                .sum::<i32>(),
        );
        sample_rows.canonical_inputs.push(canonical_input);
    }
    sample_rows.insert(tx, workspace_id, plan_id).await?;
    if !staged_sample_files.is_empty() {
        sqlx::query("INSERT INTO solution_pack_plan_sample_files (plan_id,workspace_id,path,file_id,object_key,filename,media_type,byte_size,sha256) SELECT $1,$2,f.path,f.file_id,f.object_key,f.filename,f.media_type,f.byte_size,f.sha256 FROM unnest($3::text[],$4::uuid[],$5::text[],$6::text[],$7::text[],$8::bigint[],$9::text[]) WITH ORDINALITY AS f(path,file_id,object_key,filename,media_type,byte_size,sha256,position) ORDER BY f.position")
            .bind(plan_id)
            .bind(workspace_id)
            .bind(staged_sample_files.iter().map(|file| file.path.as_str()).collect::<Vec<_>>())
            .bind(staged_sample_files.iter().map(|file| file.file_id).collect::<Vec<_>>())
            .bind(staged_sample_files.iter().map(|file| file.object_key.as_str()).collect::<Vec<_>>())
            .bind(staged_sample_files.iter().map(|file| file.filename.as_str()).collect::<Vec<_>>())
            .bind(staged_sample_files.iter().map(|file| file.media_type.as_str()).collect::<Vec<_>>())
            .bind(staged_sample_files.iter().map(|file| file.byte_size).collect::<Vec<_>>())
            .bind(staged_sample_files.iter().map(|file| file.sha256.as_str()).collect::<Vec<_>>())
            .execute(&mut **tx)
            .await?;
    }
    // Staged files stay claimable for the plan lifetime and the
    // sample application's resumability window.
    sqlx::query("UPDATE file_upload_intents SET cleanup_after=$3 WHERE workspace_id=$1 AND object_key=ANY($2) AND state='pending'")
        .bind(workspace_id)
        .bind(staged_sample_files.iter().map(|file| file.object_key.clone()).collect::<Vec<_>>())
        .bind(
            expires_at
                + Duration::days(SAMPLE_APPLICATION_RESUMABLE_DAYS)
                + Duration::hours(SAMPLE_FILE_CLEANUP_MARGIN_HOURS),
        )
        .execute(&mut **tx)
        .await?;
    Ok(())
}

pub(super) fn presentation_asset_object_key(
    workspace_id: Uuid,
    plan_id: Uuid,
    target_id: Uuid,
) -> String {
    let mut hasher = Sha256::new();
    hasher.update(b"attricat.presentation-asset.object.v1\0");
    hasher.update(workspace_id.as_bytes());
    hasher.update(plan_id.as_bytes());
    hasher.update(target_id.as_bytes());
    format!("presentation-assets/{}", hex::encode(hasher.finalize()))
}

pub(super) async fn validate_sample_staging_integrity(
    tx: &mut Transaction<'_, Postgres>,
    workspace_id: Uuid,
    plan_id: Uuid,
) -> Result<(), RepositoryError> {
    let selected: bool = sqlx::query_scalar(
        "SELECT sample_data_selected FROM solution_pack_plans WHERE workspace_id=$1 AND id=$2",
    )
    .bind(workspace_id)
    .bind(plan_id)
    .fetch_one(&mut **tx)
    .await?;
    let evidence: Value = sqlx::query_scalar(
        "SELECT COALESCE(jsonb_agg(to_jsonb(e) - 'workspace_id' - 'plan_id' ORDER BY position),'[]'::jsonb) FROM solution_pack_plan_sample_evidence e WHERE workspace_id=$1 AND plan_id=$2",
    )
    .bind(workspace_id)
    .bind(plan_id)
    .fetch_one(&mut **tx)
    .await?;
    let staging: Value = sqlx::query_scalar(
        "SELECT COALESCE(jsonb_agg(to_jsonb(s) - 'workspace_id' - 'plan_id' - 'canonical_input' - 'created_at' ORDER BY position),'[]'::jsonb) FROM solution_pack_plan_sample_records s WHERE workspace_id=$1 AND plan_id=$2",
    )
    .bind(workspace_id)
    .bind(plan_id)
    .fetch_one(&mut **tx)
    .await?;
    let stage_rows = sqlx::query_as::<_, (String, String, Value)>(
        "SELECT logical_key,canonical_declaration_sha256,canonical_input FROM solution_pack_plan_sample_records WHERE workspace_id=$1 AND plan_id=$2 ORDER BY position",
    )
    .bind(workspace_id)
    .bind(plan_id)
    .fetch_all(&mut **tx)
    .await?;
    if !selected {
        if evidence != serde_json::json!([]) || !stage_rows.is_empty() {
            return Err(RepositoryError::InvalidSolutionPackPlan(
                "unselected sample evidence is present".into(),
            ));
        }
        return Ok(());
    }
    if stage_rows.is_empty() {
        let terminal: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM solution_pack_applications WHERE workspace_id=$1 AND plan_id=$2 AND state IN ('completed','invalid','abandoned','undone'))",
        )
        .bind(workspace_id)
        .bind(plan_id)
        .fetch_one(&mut **tx)
        .await?;
        if terminal {
            return Ok(());
        }
        return Err(RepositoryError::InvalidSolutionPackPlan(
            "sample staging evidence is missing".into(),
        ));
    }
    if evidence != staging {
        return Err(RepositoryError::InvalidSolutionPackPlan(
            "sample staging metadata does not match durable evidence".into(),
        ));
    }
    for (logical_key, expected, input) in stage_rows {
        let actual = canonical_json_sha256(&input)
            .map_err(|error| RepositoryError::InvalidSolutionPackPlan(error.to_string()))?;
        if actual != expected {
            return Err(RepositoryError::InvalidSolutionPackPlan(format!(
                "sample staging input for '{logical_key}' does not match its digest"
            )));
        }
    }
    Ok(())
}

impl AttricatRepository {
    /// Uploads every bundled sample file of the pack, verifying each object
    /// by reading it back. Every object key is first recorded as an ordinary
    /// upload intent with a short deadline; the plan transaction extends the
    /// deadline, so an unused upload is removed by ordinary cleanup.
    pub(super) async fn stage_solution_pack_sample_files(
        &self,
        pack: &ValidatedSolutionPack,
        object_store: &dyn ObjectStore,
    ) -> Result<Vec<StagedSampleFile>, RepositoryError> {
        let Some(sample) = pack.sample_data() else {
            return Ok(Vec::new());
        };
        if sample.files.is_empty() {
            return Ok(Vec::new());
        }
        let staged = sample
            .files
            .iter()
            .map(|(path, file)| {
                let bytes = pack.file(path).expect("validated sample file exists");
                StagedSampleFile {
                    path: path.clone(),
                    file_id: Uuid::new_v4(),
                    object_key: format!("files/{}", Uuid::new_v4()),
                    filename: file.filename.clone(),
                    media_type: file.media_type.clone(),
                    byte_size: bytes.len() as i64,
                    sha256: hex::encode(Sha256::digest(bytes)),
                }
            })
            .collect::<Vec<_>>();
        let keys = staged
            .iter()
            .map(|file| file.object_key.clone())
            .collect::<Vec<_>>();
        self.begin_file_uploads(
            &keys,
            Utc::now() + Duration::hours(SAMPLE_FILE_STAGING_HOURS),
        )
        .await?;
        for file in &staged {
            let bytes = pack.file(&file.path).expect("validated sample file exists");
            let stored = object_store
                .put(
                    &file.object_key,
                    StoredObject {
                        bytes: bytes::Bytes::copy_from_slice(bytes),
                        content_type: Some(file.media_type.clone()),
                    },
                )
                .await
                .is_ok();
            let verified = stored
                && get_object_for_integrity(object_store, &file.object_key, bytes.len())
                    .await
                    .is_ok_and(|stored| object_matches(&stored, bytes.len(), &file.sha256));
            if !verified {
                sqlx::query("UPDATE file_upload_intents SET cleanup_after=clock_timestamp() WHERE workspace_id=$1 AND object_key=ANY($2) AND state='pending'")
                    .bind(self.workspace_id.0)
                    .bind(&keys)
                    .execute(&self.pool)
                    .await?;
                return Err(RepositoryError::SolutionPackAssetStorageUnavailable);
            }
        }
        Ok(staged)
    }

    pub(super) async fn reconcile_solution_pack_asset_cleanup(
        &self,
        object_store: &dyn ObjectStore,
    ) -> Result<(), RepositoryError> {
        let workspace_id = self.workspace_id.0;
        let reconciliation_started_at = Utc::now();
        for _ in 0..MAX_ASSET_CLEANUP_OBJECTS_PER_PASS {
            let mut tx = self.pool.begin().await?;
            // Lock the plan and staging row in the same order as application preparation.
            // A plan with any durable application is never cleanup-eligible: applications
            // intentionally remain resumable after plan expiry.
            let row = sqlx::query_as::<_, (Uuid, String, String)>(
                "SELECT o.plan_id,o.logical_key,o.object_key FROM solution_pack_plan_asset_objects o JOIN solution_pack_plans p ON p.id=o.plan_id AND p.workspace_id=o.workspace_id WHERE o.workspace_id=$1 AND o.updated_at < $2 AND o.state IN ('uploading','staged','cleanup_pending') AND (o.state='cleanup_pending' OR p.expires_at <= now()) AND NOT EXISTS (SELECT 1 FROM solution_pack_applications a WHERE a.workspace_id=o.workspace_id AND a.plan_id=o.plan_id) ORDER BY o.updated_at FOR UPDATE OF p,o SKIP LOCKED LIMIT 1",
            )
            .bind(workspace_id)
            .bind(reconciliation_started_at)
            .fetch_optional(&mut *tx)
            .await?;
            let Some((plan_id, logical_key, object_key)) = row else {
                tx.commit().await?;
                break;
            };
            // Recheck in a new READ COMMITTED statement after acquiring the plan lock.
            // This closes the case where application insertion committed while this
            // cleanup SELECT was waiting on the same plan row.
            let has_application: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM solution_pack_applications WHERE workspace_id=$1 AND plan_id=$2)",
            )
            .bind(workspace_id)
            .bind(plan_id)
            .fetch_one(&mut *tx)
            .await?;
            if has_application {
                tx.commit().await?;
                continue;
            }
            let claimed: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM presentation_assets WHERE workspace_id=$1 AND object_key=$2)",
            )
            .bind(workspace_id)
            .bind(&object_key)
            .fetch_one(&mut *tx)
            .await?;
            if claimed {
                sqlx::query("UPDATE solution_pack_plan_asset_objects SET state='claimed',updated_at=now() WHERE workspace_id=$1 AND plan_id=$2 AND logical_key=$3 AND state <> 'claimed'")
                    .bind(workspace_id)
                    .bind(plan_id)
                    .bind(&logical_key)
                    .execute(&mut *tx)
                    .await?;
                tx.commit().await?;
                continue;
            }
            let cleanup_claim = sqlx::query("UPDATE solution_pack_plan_asset_objects SET state='cleanup_pending',updated_at=now() WHERE workspace_id=$1 AND plan_id=$2 AND logical_key=$3 AND state <> 'claimed'")
                .bind(workspace_id)
                .bind(plan_id)
                .bind(&logical_key)
                .execute(&mut *tx)
                .await?;
            if cleanup_claim.rows_affected() != 1 {
                tx.rollback().await?;
                continue;
            }
            tx.commit().await?;
            // Deletion occurs only after the cleanup claim commits. Application creation
            // cannot race this point because it must lock the plan and rejects this state.
            if object_store.delete(&object_key).await.is_ok() {
                sqlx::query("UPDATE solution_pack_plan_asset_objects SET state='cleaned',updated_at=now() WHERE workspace_id=$1 AND plan_id=$2 AND logical_key=$3 AND state='cleanup_pending'")
                    .bind(workspace_id)
                    .bind(plan_id)
                    .bind(&logical_key)
                    .execute(&self.pool)
                    .await?;
            }
        }
        Ok(())
    }

    pub async fn cleanup_solution_pack_sample_staging(&self) -> Result<(), RepositoryError> {
        let workspace_id = self.workspace_id.0;
        loop {
            let mut tx = self.pool.begin().await?;
            set_solution_pack_transaction_timeouts(&mut tx).await?;
            // Preparation and cleanup lock the same plan row. Cleanup skips a plan
            // while preparation owns it, then rechecks application absence while
            // holding the lock, so expiry cannot strand a started application.
            let expired_plan_ids = sqlx::query_scalar::<_, Uuid>(AssertSqlSafe(format!(
                "SELECT p.id FROM solution_pack_plans p WHERE p.workspace_id=$1 AND p.expires_at <= now() AND EXISTS (SELECT 1 FROM solution_pack_plan_sample_records s WHERE s.workspace_id=p.workspace_id AND s.plan_id=p.id) AND NOT EXISTS (SELECT 1 FROM solution_pack_applications a WHERE a.workspace_id=p.workspace_id AND a.plan_id=p.id) ORDER BY p.expires_at,p.id FOR UPDATE OF p SKIP LOCKED LIMIT {SAMPLE_STAGING_CLEANUP_BATCH}",
            )))
            .bind(workspace_id)
            .fetch_all(&mut *tx)
            .await?;
            if expired_plan_ids.is_empty() {
                tx.commit().await?;
                break;
            }
            sqlx::query("DELETE FROM solution_pack_plan_sample_records s WHERE s.workspace_id=$1 AND s.plan_id=ANY($2) AND NOT EXISTS (SELECT 1 FROM solution_pack_applications a WHERE a.workspace_id=s.workspace_id AND a.plan_id=s.plan_id)")
                .bind(workspace_id).bind(&expired_plan_ids).execute(&mut *tx).await?;
            expire_sample_file_staging(&mut tx, workspace_id, &expired_plan_ids).await?;
            tx.commit().await?;
            if expired_plan_ids.len() < SAMPLE_STAGING_CLEANUP_BATCH {
                break;
            }
        }

        // Each application is independently locked so an active step either commits
        // before abandonment or observes the terminal state before beginning.
        loop {
            let expired = sqlx::query_scalar::<_, Uuid>(AssertSqlSafe(format!(
                "SELECT id FROM solution_pack_applications WHERE workspace_id=$1 AND resumable_until <= now() AND state IN ('running','failed') ORDER BY resumable_until LIMIT {SAMPLE_STAGING_CLEANUP_BATCH}",
            ))).bind(workspace_id).fetch_all(&self.pool).await?;
            if expired.is_empty() {
                break;
            }
            for application_id in expired {
                self.abandon_solution_pack_application_inner(application_id, true)
                    .await?;
            }
        }
        Ok(())
    }

    /// Uploads a plan's created presentation assets after its transaction
    /// commits, reading each back before trusting it. Any failure cleans up
    /// every upload; once all are verified the assets are staged and the plan
    /// takes its `ready` state and final evidence digest.
    pub(super) async fn stage_plan_assets(
        &self,
        object_store: &dyn ObjectStore,
        pack: &ValidatedSolutionPack,
        plan_id: Uuid,
        asset_creates: &[&PlannedMapping],
        ready: bool,
    ) -> Result<(), RepositoryError> {
        let workspace_id = self.workspace_id.0;
        for mapping in asset_creates {
            let asset = pack
                .presentation_asset(&mapping.logical_key)
                .expect("create asset was validated");
            let key = presentation_asset_object_key(workspace_id, plan_id, mapping.target_id);
            let object = StoredObject {
                bytes: bytes::Bytes::from(asset.stored_bytes.clone()),
                content_type: Some(asset.media_type.clone()),
            };
            let preexisting = match get_object_for_integrity(
                object_store,
                &key,
                asset.stored_bytes.len(),
            )
            .await
            {
                Ok(stored) => Some(object_matches(
                    &stored,
                    asset.stored_bytes.len(),
                    &asset.stored_sha256,
                )),
                Err(
                    ObjectStoreError::Unavailable
                    | ObjectStoreError::UntrustedCertificate
                    | ObjectStoreError::TimedOut(_)
                    | ObjectStoreError::Operation(_),
                ) => Some(false),
                Err(ObjectStoreError::NotFound) => None,
            };
            let uploaded = match preexisting {
                Some(exact) => exact,
                None => {
                    // A successful PUT acknowledgment does not prove that the
                    // stored bytes are complete. Read back after either outcome
                    // before marking the plan asset staged.
                    let _ = object_store.put(&key, object).await;
                    get_object_for_integrity(object_store, &key, asset.stored_bytes.len())
                        .await
                        .is_ok_and(|stored| {
                            object_matches(&stored, asset.stored_bytes.len(), &asset.stored_sha256)
                        })
                }
            };
            if !uploaded {
                sqlx::query("UPDATE solution_pack_plan_asset_objects SET state='cleanup_pending',updated_at=now() WHERE workspace_id=$1 AND plan_id=$2 AND state IN ('uploading','staged')")
                    .bind(workspace_id)
                    .bind(plan_id)
                    .execute(&self.pool)
                    .await?;
                for cleanup_mapping in asset_creates {
                    let cleanup_key = presentation_asset_object_key(
                        workspace_id,
                        plan_id,
                        cleanup_mapping.target_id,
                    );
                    let _ = object_store.delete(&cleanup_key).await;
                }
                return Err(RepositoryError::SolutionPackAssetStorageUnavailable);
            }
        }
        // Every upload was verified above; a failed one cleans them all up,
        // so the assets are marked staged together.
        sqlx::query("UPDATE solution_pack_plan_asset_objects SET state='staged',updated_at=now() WHERE workspace_id=$1 AND plan_id=$2 AND logical_key=ANY($3) AND state='uploading'")
            .bind(workspace_id)
            .bind(plan_id)
            .bind(
                asset_creates
                    .iter()
                    .map(|mapping| mapping.logical_key.as_str())
                    .collect::<Vec<_>>(),
            )
            .execute(&self.pool)
            .await?;
        let mut finalize = self.pool.begin().await?;
        sqlx::query("UPDATE solution_pack_plans SET ready=$3 WHERE workspace_id=$1 AND id=$2")
            .bind(workspace_id)
            .bind(plan_id)
            .bind(ready)
            .execute(&mut *finalize)
            .await?;
        seal_plan_resource_evidence(&mut finalize, workspace_id, plan_id).await?;
        finalize.commit().await?;
        Ok(())
    }
}
