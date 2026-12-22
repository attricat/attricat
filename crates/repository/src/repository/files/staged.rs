//! Uploads stored before anything references them.

use super::*;

/// Files uploaded for a blueprint's file attribute before the record exists.
#[derive(Clone, Debug, Serialize, schemars::JsonSchema)]
pub struct StagedUploadResult {
    pub attribute_code: String,
    pub context_id: Uuid,
    pub files: Vec<UploadedFile>,
    /// Creating a record must claim the files before this instant; unclaimed
    /// files are reclaimed afterwards.
    pub expires_at: DateTime<Utc>,
}

/// A file row locked while a create claims staged uploads.
#[derive(sqlx::FromRow)]
struct StagedFileRow {
    id: Uuid,
    staged_upload_user_id: Option<Uuid>,
    staged_upload_blueprint_id: Option<Uuid>,
    staged_upload_attribute_code: Option<String>,
    staged_upload_context_id: Option<Uuid>,
    mime_type: String,
    display_filename: String,
    byte_size: i64,
}

impl AttricatRepository {
    /// The database time `seconds` from now, as stored in a claim window.
    async fn claim_window_end(
        transaction: &mut Transaction<'_, Postgres>,
        seconds: i64,
    ) -> Result<DateTime<Utc>, RepositoryError> {
        Ok(
            sqlx::query_scalar("SELECT now() + make_interval(secs => $1)")
                .bind(seconds)
                .fetch_one(&mut **transaction)
                .await?,
        )
    }

    /// Claims files that `uploaded_by` staged for the new `record`, which the
    /// caller has locked along with the files (see
    /// [`Self::lock_files_in_transaction`]). Each file must be live, inside its
    /// staging window, unclaimed, staged for the record's blueprint family and
    /// for the value's attribute and context, and accepted by the attribute
    /// of the record's revision. Claiming ends the staging window and clears
    /// the binding, so a file is claimed at most once; the caller then links
    /// the files. Every rejection is the same error, so the response does not
    /// reveal another user's uploads.
    pub(in super::super) async fn claim_staged_files_in_transaction(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        record: &Record,
        uploaded_by: Uuid,
        values: &[NewFileAttributeValue],
    ) -> Result<(), RepositoryError> {
        let mut requested = HashSet::new();
        let mut lists = HashSet::new();
        let mut expected = Vec::new();
        for value in values {
            let context_id = self
                .file_upload_context(transaction, value.context_id)
                .await?;
            if value.file_ids.is_empty()
                || !lists.insert((value.attribute_code.as_str(), context_id))
            {
                return Err(RepositoryError::InvalidFileReferences);
            }
            let (_, policy, _) = self
                .file_upload_attribute(transaction, record, &value.attribute_code)
                .await?;
            for file_id in &value.file_ids {
                if !requested.insert(*file_id) {
                    return Err(RepositoryError::InvalidFileReferences);
                }
                expected.push((
                    *file_id,
                    value.attribute_code.as_str(),
                    context_id,
                    policy.clone(),
                ));
            }
        }
        let file_ids: Vec<Uuid> = requested.into_iter().collect();
        let rows: HashMap<Uuid, StagedFileRow> = sqlx::query_as::<_, StagedFileRow>(
            "SELECT id, staged_upload_user_id, staged_upload_blueprint_id, staged_upload_attribute_code, staged_upload_context_id, mime_type, display_filename, byte_size FROM files WHERE id = ANY($1) AND workspace_id = $2 AND deleted_at IS NULL AND purpose = 'attachment' AND attachment_expires_at > now() ORDER BY id FOR UPDATE",
        )
        .bind(&file_ids)
        .bind(self.workspace_id.0)
        .fetch_all(&mut **transaction)
        .await?
        .into_iter()
        .map(|row| (row.id, row))
        .collect();
        for (file_id, attribute_code, context_id, policy) in expected {
            let claimable = rows.get(&file_id).is_some_and(|row| {
                row.staged_upload_user_id == Some(uploaded_by)
                    && row.staged_upload_blueprint_id == Some(record.blueprint_id)
                    && row.staged_upload_attribute_code.as_deref() == Some(attribute_code)
                    && row.staged_upload_context_id == Some(context_id)
                    && u64::try_from(row.byte_size).is_ok_and(|size| {
                        policy.allows(&row.mime_type, &row.display_filename, size)
                    })
            });
            if !claimable {
                return Err(RepositoryError::InvalidFileReferences);
            }
        }
        // Only now that every file is the uploader's own may the error say
        // which one is held back by its malware scan.
        ensure_files_scanned(transaction, self.workspace_id.0, &file_ids).await?;
        sqlx::query(
            "UPDATE files SET attachment_expires_at = NULL, staged_upload_user_id = NULL, staged_upload_blueprint_id = NULL, staged_upload_attribute_code = NULL, staged_upload_context_id = NULL, updated_at = now() WHERE id = ANY($1) AND workspace_id = $2",
        )
        .bind(&file_ids)
        .bind(self.workspace_id.0)
        .execute(&mut **transaction)
        .await?;
        Ok(())
    }

    /// Validates a file attribute of the blueprint family's latest published
    /// revision for uploads made before the record exists, and returns its
    /// policy and the resolved context (the default context when omitted).
    /// Creating the record checks the files again against its own revision.
    pub async fn staged_upload_policy(
        &self,
        blueprint_id: Uuid,
        attribute_code: &str,
        context_id: Option<Uuid>,
    ) -> Result<(FilePolicy, Uuid), RepositoryError> {
        let mut transaction = self.pool.begin().await?;
        let resolved = self
            .staged_upload_attribute(&mut transaction, blueprint_id, attribute_code, context_id)
            .await?;
        transaction.commit().await?;
        Ok(resolved)
    }

    async fn staged_upload_attribute(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        blueprint_id: Uuid,
        attribute_code: &str,
        context_id: Option<Uuid>,
    ) -> Result<(FilePolicy, Uuid), RepositoryError> {
        let workspace_id = self.workspace_id.0;
        let revision: Option<i64> = sqlx::query_scalar(
            "SELECT version FROM blueprints WHERE id = $1 AND workspace_id = $2 AND status = 'published' AND kind = 'record' AND deleted_at IS NULL ORDER BY version DESC LIMIT 1",
        )
        .bind(blueprint_id)
        .bind(workspace_id)
        .fetch_optional(&mut **transaction)
        .await?;
        let version = revision.ok_or(RepositoryError::NotFound("blueprint"))?;
        let row = sqlx::query_as::<_, (Option<Value>, String, bool)>(
            "SELECT file_policy, context_editable, readonly FROM attributes WHERE code = $1 AND blueprint_id = $2 AND blueprint_version = $3 AND workspace_id = $4 AND value_type = $5 AND deleted_at IS NULL",
        )
        .bind(attribute_code)
        .bind(blueprint_id)
        .bind(version)
        .bind(workspace_id)
        .bind(ValueType::File.as_str())
        .fetch_optional(&mut **transaction)
        .await?
        .ok_or(RepositoryError::AttributeNotApplicable)?;
        let (file_policy, context_editable, readonly) = row;
        let context_editable: ContextEditable = stored_code(context_editable)?;
        if readonly {
            return Err(RepositoryError::FileAttributeReadonly);
        }
        let policy = file_policy
            .and_then(|value| serde_json::from_value(value).ok())
            .ok_or(RepositoryError::InvalidFilePolicy)?;
        let context_id = self.file_upload_context(transaction, context_id).await?;
        self.validate_context_editable(transaction, Some(context_id), context_editable)
            .await?;
        Ok((policy, context_id))
    }

    /// Persists files uploaded for a blueprint's file attribute before the
    /// record exists, bound to the uploading user, the blueprint family, the
    /// attribute and the context. A [`STAGED_UPLOAD_LIFETIME_SECONDS`] window
    /// protects them from reconciliation until a create claims them; see
    /// [`Self::claim_staged_files_in_transaction`].
    pub async fn persist_staged_uploads(
        &self,
        uploaded_by: Uuid,
        blueprint_id: Uuid,
        attribute_code: &str,
        context_id: Option<Uuid>,
        files: Vec<NewUploadedFile>,
    ) -> Result<StagedUploadResult, RepositoryError> {
        let mut transaction = self.pool.begin().await?;
        let (policy, context_id) = self
            .staged_upload_attribute(&mut transaction, blueprint_id, attribute_code, context_id)
            .await?;
        if policy.cardinality == Cardinality::One && files.len() != 1 {
            return Err(RepositoryError::FileCardinality);
        }
        let expires_at =
            Self::claim_window_end(&mut transaction, STAGED_UPLOAD_LIFETIME_SECONDS).await?;
        let mut result = Vec::with_capacity(files.len());
        for file in files {
            result.push(
                self.insert_file_in_transaction(
                    &mut transaction,
                    Uuid::new_v4(),
                    file,
                    UploadClaim::Staged {
                        expires_at,
                        user_id: uploaded_by,
                        blueprint_id,
                        attribute_code,
                        context_id,
                    },
                )
                .await?,
            );
        }
        transaction.commit().await?;
        Ok(StagedUploadResult {
            attribute_code: attribute_code.to_owned(),
            context_id,
            files: result,
            expires_at,
        })
    }

    /// Persists files uploaded from a conversation without creating a record
    /// attribute value. A 15-minute attachment window protects them from
    /// reconciliation until the message attachment transaction claims them.
    pub async fn persist_conversation_uploads(
        &self,
        conversation_id: Uuid,
        uploaded_by_user_id: Uuid,
        files: Vec<NewUploadedFile>,
    ) -> Result<Vec<UploadedFile>, RepositoryError> {
        let workspace_id = self.workspace_id.0;
        let mut transaction = self.pool.begin().await?;
        let exists: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM conversations WHERE id = $1 AND workspace_id = $2 AND archived_at IS NULL)",
        )
        .bind(conversation_id)
        .bind(workspace_id)
        .fetch_one(&mut *transaction)
        .await?;
        if !exists {
            return Err(RepositoryError::NotFound("conversation"));
        }
        let expires_at =
            Self::claim_window_end(&mut transaction, CONVERSATION_ATTACHMENT_LIFETIME_SECONDS)
                .await?;
        let mut result = Vec::with_capacity(files.len());
        for file in files {
            result.push(
                self.insert_file_in_transaction(
                    &mut transaction,
                    Uuid::new_v4(),
                    file,
                    UploadClaim::Conversation {
                        expires_at,
                        conversation_id,
                        user_id: uploaded_by_user_id,
                    },
                )
                .await?,
            );
        }
        transaction.commit().await?;
        Ok(result)
    }

    /// Stores a file a person chose for an extension action. It stays bound to
    /// them and to that extension, and expires unless a run claims it first.
    pub async fn persist_extension_input_upload(
        &self,
        extension_id: &str,
        uploaded_by_user_id: Uuid,
        file: NewUploadedFile,
    ) -> Result<UploadedFile, RepositoryError> {
        let mut transaction = self.pool.begin().await?;
        let expires_at =
            Self::claim_window_end(&mut transaction, EXTENSION_INPUT_UPLOAD_LIFETIME_SECONDS)
                .await?;
        let uploaded = self
            .insert_file_in_transaction(
                &mut transaction,
                Uuid::new_v4(),
                file,
                UploadClaim::ExtensionInput {
                    expires_at,
                    user_id: uploaded_by_user_id,
                    extension_id,
                },
            )
            .await?;
        transaction.commit().await?;
        Ok(uploaded)
    }
}
