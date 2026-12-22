use super::*;
use crate::constants::{
    CONVERSATION_ATTACHMENT_LIFETIME_SECONDS, EXTENSION_INPUT_UPLOAD_LIFETIME_SECONDS,
    STAGED_UPLOAD_LIFETIME_SECONDS,
};
use crate::domain_events::{ATTRIBUTE_VALUE_CHANGED_V1, AttributeValueMutationV1};
use crate::model::NewFileAttributeValue;
use crate::persistence_rows::{Db, IntoDomain};
use attricat_domain::attribute_options::{Cardinality, ContextEditable};
use attricat_domain::constants::TEXT_FILE_VARIANT;
use attricat_domain::states::{
    FileJobKind, FileJobStatus, FileStatus, FileTextExtractionStatus, TextExtractionFailure,
};
use attricat_validation::files::{TEXT_EXTRACTION_MIME_TYPES, is_text_extraction_mime};
use chrono::Utc;
use serde::Serialize;
use sqlx::AssertSqlSafe;
use sqlx::Transaction;
use std::collections::{HashMap, HashSet};

pub use attricat_blueprint::FilePolicy;

mod reclaim;
mod scan;
mod staged;

pub use scan::{FileScanFence, FileScanTarget, MalwareScanOutcome};
pub(super) use scan::{ensure_files_scanned, queue_file_processing, queue_malware_scan};
pub use staged::StagedUploadResult;

/// A file attribute's local value before and after one write.
struct FileValueChange<'a> {
    attribute_id: Uuid,
    attribute_code: &'a str,
    context_id: Uuid,
    before: Vec<Uuid>,
    after: Vec<Uuid>,
}

#[derive(Clone, Debug)]
pub struct NewUploadedFile {
    pub original_filename: String,
    pub display_filename: String,
    pub mime_type: String,
    pub byte_size: u64,
    pub sha256: String,
    pub object_key: String,
}

#[derive(Clone, Debug, Serialize, schemars::JsonSchema)]
pub struct UploadedFile {
    pub id: Uuid,
    pub filename: String,
    pub mime_type: String,
    pub byte_size: i64,
    pub sha256: String,
    pub status: FileStatus,
}

#[derive(Clone, Debug, Serialize, schemars::JsonSchema)]
pub struct FileUploadResult {
    pub attribute_code: String,
    pub context_id: Uuid,
    pub files: Vec<UploadedFile>,
    /// The record's new `updated_at`, so an open edit form can adopt it.
    pub record_updated_at: chrono::DateTime<chrono::Utc>,
}

#[derive(Clone, Debug, sqlx::FromRow)]
pub struct FileReadTarget {
    pub record_id: Uuid,
    pub blueprint_id: Uuid,
}

#[derive(Clone, Debug, sqlx::FromRow)]
pub struct FileObject {
    pub mime_type: String,
    pub byte_size: i64,
    pub display_filename: String,
    pub object_key: String,
    #[sqlx(try_from = "String")]
    pub status: FileStatus,
    /// Digest of the stored bytes; a file and its variants never change.
    pub sha256: String,
}

/// The stored outcome of extracting a document's text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileTextExtraction {
    pub extractor_version: u32,
    pub outcome: FileTextOutcome,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileTextOutcome {
    /// The extracted text is stored at `object_key` as a JSON document.
    Ready {
        object_key: String,
    },
    Failed(TextExtractionFailure),
}

/// A record's file attribute, checked to accept uploads in `context_id`.
struct FileUploadTarget {
    record: Record,
    attribute_id: Uuid,
    policy: FilePolicy,
    context_id: Uuid,
}

/// Who may attach an uploaded file that no attribute references yet.
pub(super) enum UploadClaim<'a> {
    /// The upload transaction references the file itself.
    Immediate,
    /// A create of a record of `blueprint_id` by `user_id` may claim it for
    /// `attribute_code` in `context_id` until `expires_at`.
    Staged {
        expires_at: DateTime<Utc>,
        user_id: Uuid,
        blueprint_id: Uuid,
        attribute_code: &'a str,
        context_id: Uuid,
    },
    /// A message by `user_id` in `conversation_id` may attach it until
    /// `expires_at`.
    Conversation {
        expires_at: DateTime<Utc>,
        conversation_id: Uuid,
        user_id: Uuid,
    },
    /// A run of `extension_id` started by `user_id` may take it as its input
    /// until `expires_at`.
    ExtensionInput {
        expires_at: DateTime<Utc>,
        user_id: Uuid,
        extension_id: &'a str,
    },
}

#[derive(sqlx::FromRow)]
struct FileVariantRow {
    file_id: Uuid,
    #[sqlx(flatten)]
    variant: Db<FileVariantMetadata>,
}

impl AttricatRepository {
    /// Validates the immutable record blueprint and returns its file policy before
    /// object bytes are accepted. The record is locked again while persisting,
    /// so a concurrent mutation cannot evade the cardinality check.
    pub async fn file_upload_policy(
        &self,
        record_id: Uuid,
        attribute_code: &str,
        context_id: Option<Uuid>,
    ) -> Result<FilePolicy, RepositoryError> {
        let mut transaction = self.pool.begin().await?;
        let target = self
            .lock_file_upload_target(&mut transaction, record_id, attribute_code, context_id)
            .await?;
        transaction.commit().await?;
        Ok(target.policy)
    }

    /// The file policy of a record's file attribute, like
    /// [`Self::file_upload_policy`], with the attribute's current files in
    /// `context_id`, so a writer can tell whether a file is already there.
    pub async fn file_upload_target_files(
        &self,
        record_id: Uuid,
        attribute_code: &str,
        context_id: Option<Uuid>,
    ) -> Result<(FilePolicy, Vec<UploadedFile>), RepositoryError> {
        let mut transaction = self.pool.begin().await?;
        let target = self
            .lock_file_upload_target(&mut transaction, record_id, attribute_code, context_id)
            .await?;
        let current = self
            .current_file_ids(
                &mut transaction,
                record_id,
                target.attribute_id,
                target.context_id,
            )
            .await?;
        let files = sqlx::query_as::<_, (Uuid, String, String, i64, String, String)>(
            "SELECT id, display_filename, mime_type, byte_size, sha256, status FROM files WHERE workspace_id = $1 AND id = ANY($2)",
        )
        .bind(self.workspace_id.0)
        .bind(&current)
        .fetch_all(&mut *transaction)
        .await?;
        transaction.commit().await?;
        let files = files
            .into_iter()
            .map(|(id, filename, mime_type, byte_size, sha256, status)| {
                Ok(UploadedFile {
                    id,
                    filename,
                    mime_type,
                    byte_size,
                    sha256,
                    status: status
                        .parse()
                        .map_err(|_| RepositoryError::NotFound("file status"))?,
                })
            })
            .collect::<Result<_, RepositoryError>>()?;
        Ok((target.policy, files))
    }

    /// Locks the record and checks that `attribute_code` accepts files in an
    /// editable, unlocked context.
    async fn lock_file_upload_target(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        record_id: Uuid,
        attribute_code: &str,
        context_id: Option<Uuid>,
    ) -> Result<FileUploadTarget, RepositoryError> {
        let record = self.lock_record(transaction, record_id).await?;
        let (attribute_id, policy, context_editable) = self
            .file_upload_attribute(transaction, &record, attribute_code)
            .await?;
        let context_id = self.file_upload_context(transaction, context_id).await?;
        self.validate_context_editable(transaction, Some(context_id), context_editable)
            .await?;
        self.ensure_attribute_unlocked(transaction, &record, attribute_code, context_id)
            .await?;
        Ok(FileUploadTarget {
            record,
            attribute_id,
            policy,
            context_id,
        })
    }

    pub async fn persist_uploaded_files(
        &self,
        record_id: Uuid,
        attribute_code: &str,
        context_id: Option<Uuid>,
        files: Vec<NewUploadedFile>,
    ) -> Result<FileUploadResult, RepositoryError> {
        let mut transaction = self.pool.begin().await?;
        let FileUploadTarget {
            record,
            attribute_id,
            policy,
            context_id,
        } = self
            .lock_file_upload_target(&mut transaction, record_id, attribute_code, context_id)
            .await?;

        let current = self
            .current_file_ids(&mut transaction, record_id, attribute_id, context_id)
            .await?;
        if policy.cardinality == Cardinality::One && files.len() != 1 {
            return Err(RepositoryError::FileCardinality);
        }
        if policy.cardinality == Cardinality::Many
            && current.len() + files.len() > i32::MAX as usize
        {
            return Err(RepositoryError::FileCardinality);
        }

        let mut file_ids = if policy.cardinality == Cardinality::Many {
            current.clone()
        } else {
            Vec::new()
        };
        let mut result = Vec::with_capacity(files.len());
        for file in files {
            let id = Uuid::new_v4();
            result.push(
                self.insert_file_in_transaction(&mut transaction, id, file, UploadClaim::Immediate)
                    .await?,
            );
            file_ids.push(id);
        }
        let updated = self
            .replace_file_value(
                transaction,
                &record,
                FileValueChange {
                    attribute_id,
                    attribute_code,
                    context_id,
                    before: current,
                    after: file_ids,
                },
            )
            .await?;
        Ok(FileUploadResult {
            attribute_code: attribute_code.to_owned(),
            context_id,
            files: result,
            record_updated_at: updated.updated_at,
        })
    }

    /// Records an uploaded object as a queued workspace file with a metadata
    /// job, in the caller's transaction. `claim` says who may later attach a
    /// file that nothing references yet, and until when reconciliation keeps it.
    pub(super) async fn insert_file_in_transaction(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        id: Uuid,
        file: NewUploadedFile,
        claim: UploadClaim<'_>,
    ) -> Result<UploadedFile, RepositoryError> {
        let workspace_id = self.workspace_id.0;
        self.finish_file_upload(transaction, &file.object_key)
            .await?;
        self.count_uploaded_file(transaction, file.byte_size as i64)
            .await?;
        // An extension input goes straight into a run: nothing shows, previews
        // or searches it, so it needs no processing and is ready at once.
        let extension_input = match &claim {
            UploadClaim::ExtensionInput {
                user_id,
                extension_id,
                ..
            } => Some((*user_id, *extension_id)),
            _ => None,
        };
        let status = if self.upload_scanning {
            FileStatus::Scanning
        } else if extension_input.is_some() {
            FileStatus::Ready
        } else {
            FileStatus::Queued
        };
        let (expires_at, staged, conversation) = match claim {
            UploadClaim::Immediate => (None, None, None),
            UploadClaim::ExtensionInput { expires_at, .. } => (Some(expires_at), None, None),
            UploadClaim::Staged {
                expires_at,
                user_id,
                blueprint_id,
                attribute_code,
                context_id,
            } => (
                Some(expires_at),
                Some((user_id, blueprint_id, attribute_code, context_id)),
                None,
            ),
            UploadClaim::Conversation {
                expires_at,
                conversation_id,
                user_id,
            } => (Some(expires_at), None, Some((conversation_id, user_id))),
        };
        sqlx::query(
            "INSERT INTO files (id, workspace_id, original_filename, display_filename, mime_type, byte_size, sha256, original_key, status, attachment_expires_at, staged_upload_user_id, staged_upload_blueprint_id, staged_upload_attribute_code, staged_upload_context_id, conversation_upload_conversation_id, conversation_upload_user_id, extension_input_user_id, extension_input_extension_id) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18)",
        )
        .bind(id)
        .bind(workspace_id)
        .bind(&file.original_filename)
        .bind(&file.display_filename)
        .bind(&file.mime_type)
        .bind(file.byte_size as i64)
        .bind(&file.sha256)
        .bind(&file.object_key)
        .bind(status.as_str())
        .bind(expires_at)
        .bind(staged.map(|staged| staged.0))
        .bind(staged.map(|staged| staged.1))
        .bind(staged.map(|staged| staged.2))
        .bind(staged.map(|staged| staged.3))
        .bind(conversation.map(|conversation| conversation.0))
        .bind(conversation.map(|conversation| conversation.1))
        .bind(extension_input.map(|input| input.0))
        .bind(extension_input.map(|input| input.1))
        .execute(&mut **transaction)
        .await?;
        if self.upload_scanning {
            scan::queue_malware_scan(transaction, workspace_id, id).await?;
        } else if extension_input.is_none() {
            scan::queue_file_processing(transaction, workspace_id, id, &file.mime_type).await?;
        }
        Ok(UploadedFile {
            id,
            filename: file.display_filename,
            mime_type: file.mime_type,
            byte_size: file.byte_size as i64,
            sha256: file.sha256,
            status,
        })
    }

    /// References files from an attribute value at the given positions.
    pub(super) async fn insert_attribute_file_references_in_transaction(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        value_id: Uuid,
        references: &[(Uuid, i32)],
    ) -> Result<(), RepositoryError> {
        if references.is_empty() {
            return Ok(());
        }
        let (file_ids, positions): (Vec<Uuid>, Vec<i32>) = references.iter().copied().unzip();
        sqlx::query("INSERT INTO attribute_file_references (attribute_value_id, workspace_id, file_id, position) SELECT $1, $2, file_id, position FROM UNNEST($3::uuid[], $4::int4[]) AS r(file_id, position)")
            .bind(value_id).bind(self.workspace_id.0).bind(file_ids).bind(positions)
            .execute(&mut **transaction).await?;
        Ok(())
    }

    /// References a file from an attribute value at a position.
    pub(super) async fn insert_attribute_file_reference_in_transaction(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        value_id: Uuid,
        file_id: Uuid,
        position: i32,
    ) -> Result<(), RepositoryError> {
        sqlx::query("INSERT INTO attribute_file_references (attribute_value_id, workspace_id, file_id, position) VALUES ($1,$2,$3,$4)")
            .bind(value_id).bind(self.workspace_id.0).bind(file_id).bind(position)
            .execute(&mut **transaction).await?;
        Ok(())
    }

    /// Removes or reorders existing references only. The expected ordered list
    /// is a compare-and-swap guard against concurrent uploads and edits. Archived
    /// references preserve history; this never deletes shared file objects.
    /// Returns the record's new `updated_at`, so an open edit form can adopt
    /// its own change instead of treating it as a concurrent edit.
    pub async fn update_file_references(
        &self,
        record_id: Uuid,
        attribute_code: &str,
        context_id: Option<Uuid>,
        expected_file_ids: &[Uuid],
        file_ids: &[Uuid],
    ) -> Result<DateTime<Utc>, RepositoryError> {
        let mut transaction = self.pool.begin().await?;
        let FileUploadTarget {
            record,
            attribute_id,
            policy,
            context_id,
        } = self
            .lock_file_upload_target(&mut transaction, record_id, attribute_code, context_id)
            .await?;
        let current = self
            .current_file_ids(&mut transaction, record_id, attribute_id, context_id)
            .await?;
        if current != expected_file_ids {
            return Err(RepositoryError::FileReferencesChanged);
        }
        let unique: std::collections::HashSet<_> = file_ids.iter().collect();
        let existing: std::collections::HashSet<_> = current.iter().collect();
        if unique.len() != file_ids.len() || !unique.is_subset(&existing) {
            return Err(RepositoryError::InvalidFileReferences);
        }
        if !policy.ordered
            && current
                .iter()
                .filter(|id| unique.contains(id))
                .copied()
                .collect::<Vec<_>>()
                != file_ids
        {
            return Err(RepositoryError::InvalidFileReferences);
        }
        if policy.cardinality == Cardinality::One && file_ids.len() > 1 {
            return Err(RepositoryError::FileCardinality);
        }
        if current == file_ids {
            transaction.commit().await?;
            return Ok(record.updated_at);
        }
        // Keep an explicit empty local value: removing every image must not
        // unexpectedly reveal photos inherited from a fallback context.
        let updated = self
            .replace_file_value(
                transaction,
                &record,
                FileValueChange {
                    attribute_id,
                    attribute_code,
                    context_id,
                    before: current,
                    after: file_ids.to_vec(),
                },
            )
            .await?;
        Ok(updated.updated_at)
    }

    /// Links an existing workspace file to a file attribute without copying
    /// storage bytes or creating another file record.
    pub async fn link_file_to_attribute(
        &self,
        record_id: Uuid,
        attribute_code: &str,
        context_id: Option<Uuid>,
        file_id: Uuid,
    ) -> Result<FileMetadata, RepositoryError> {
        self.link_file_to_attribute_checked(record_id, attribute_code, context_id, file_id, None)
            .await
    }

    /// [`Self::link_file_to_attribute`], failing with
    /// [`RepositoryError::StaleRecord`] when `expected_updated_at` is set and
    /// no longer current.
    pub async fn link_file_to_attribute_checked(
        &self,
        record_id: Uuid,
        attribute_code: &str,
        context_id: Option<Uuid>,
        file_id: Uuid,
        expected_updated_at: Option<chrono::DateTime<chrono::Utc>>,
    ) -> Result<FileMetadata, RepositoryError> {
        let mut transaction = self.pool.begin().await?;
        let record = self.lock_record(&mut transaction, record_id).await?;
        if expected_updated_at.is_some_and(|expected| expected != record.updated_at) {
            return Err(RepositoryError::StaleRecord);
        }
        let (change, file_ids) = self
            .prepare_file_link(
                &mut transaction,
                &record,
                attribute_code,
                context_id,
                &[file_id],
            )
            .await?;
        self.replace_file_value(
            transaction,
            &record,
            FileValueChange {
                after: file_ids,
                ..change
            },
        )
        .await?;
        self.file_metadata(file_id).await
    }

    /// Appends files to a file attribute of `record`, which the caller has
    /// locked, in one value write, without revalidating or committing, so the
    /// transaction that creates the record can link every file of an
    /// attribute and context without archiving intermediate lists. Returns
    /// the audit change for the caller's mutation.
    pub(super) async fn link_files_in_transaction(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        record: &Record,
        attribute_code: &str,
        context_id: Option<Uuid>,
        file_ids: &[Uuid],
    ) -> Result<AuditEventChange, RepositoryError> {
        let (change, file_ids) = self
            .prepare_file_link(transaction, record, attribute_code, context_id, file_ids)
            .await?;
        self.write_file_value(
            transaction,
            record.id,
            change.attribute_id,
            change.context_id,
            &file_ids,
        )
        .await?;
        self.file_value_audit_change(
            transaction,
            record.id,
            FileValueChange {
                after: file_ids,
                ..change
            },
        )
        .await
    }

    /// Locks the workspace's file rows among `file_ids`, in ID order. A write
    /// that links several file lists takes every lock here first, so two such
    /// writes sharing files lock them in one global order and cannot
    /// deadlock; each list's own lock in [`Self::prepare_file_link`] then
    /// finds them held.
    pub(super) async fn lock_files_in_transaction(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        file_ids: &[Uuid],
    ) -> Result<(), RepositoryError> {
        let mut unique = file_ids.to_vec();
        unique.sort_unstable();
        unique.dedup();
        sqlx::query(
            "SELECT id FROM files WHERE id = ANY($1) AND workspace_id = $2 ORDER BY id FOR UPDATE",
        )
        .bind(&unique)
        .bind(self.workspace_id.0)
        .execute(&mut **transaction)
        .await?;
        Ok(())
    }

    /// Checks that `file_ids` can be linked to the attribute and returns the
    /// change with the current files and the file list after linking: the
    /// files appended in order to a many-valued attribute, or replacing the
    /// value of a single-valued one.
    async fn prepare_file_link<'a>(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        record: &Record,
        attribute_code: &'a str,
        context_id: Option<Uuid>,
        file_ids: &[Uuid],
    ) -> Result<(FileValueChange<'a>, Vec<Uuid>), RepositoryError> {
        let workspace_id = self.workspace_id.0;
        let (attribute_id, policy, context_editable) = self
            .file_upload_attribute(transaction, record, attribute_code)
            .await?;
        let context_id = self.file_upload_context(transaction, context_id).await?;
        self.validate_context_editable(transaction, Some(context_id), context_editable)
            .await?;
        self.ensure_attribute_unlocked(transaction, record, attribute_code, context_id)
            .await?;
        let mut unique = file_ids.to_vec();
        unique.sort_unstable();
        unique.dedup();
        // Lock the files, in ID order, so reconciliation, which locks
        // candidates before marking them deleted, cannot reclaim one before
        // this reference commits. A staged upload is linked only by the
        // create that claims it.
        let live = sqlx::query_scalar::<_, Uuid>(
            "SELECT id FROM files WHERE id = ANY($1) AND workspace_id = $2 AND deleted_at IS NULL AND purpose = 'attachment' AND staged_upload_user_id IS NULL ORDER BY id FOR UPDATE",
        )
        .bind(&unique)
        .bind(workspace_id)
        .fetch_all(&mut **transaction)
        .await?;
        if live.len() != unique.len() {
            return Err(RepositoryError::NotFound("file"));
        }
        ensure_files_scanned(transaction, workspace_id, &unique).await?;
        let current = self
            .current_file_ids(transaction, record.id, attribute_id, context_id)
            .await?;
        let mut linked = if policy.cardinality == Cardinality::Many {
            current.clone()
        } else {
            Vec::new()
        };
        linked.extend_from_slice(file_ids);
        if linked.len() > i32::MAX as usize
            || (policy.cardinality == Cardinality::One && linked.len() > 1)
        {
            return Err(RepositoryError::FileCardinality);
        }
        Ok((
            FileValueChange {
                attribute_id,
                attribute_code,
                context_id,
                before: current,
                after: Vec::new(),
            },
            linked,
        ))
    }

    /// Returns active records that currently reference a file. Deleted records
    /// and archived attribute values cannot authorize a file read.
    pub async fn file_read_targets(
        &self,
        file_id: Uuid,
    ) -> Result<Vec<FileReadTarget>, RepositoryError> {
        let workspace_id = self.workspace_id.0;
        Ok(sqlx::query_as::<_, FileReadTarget>(
            "SELECT DISTINCT e.id AS record_id, e.blueprint_id FROM attribute_file_references r JOIN attribute_values v ON v.id = r.attribute_value_id AND v.workspace_id = r.workspace_id JOIN records e ON e.id = v.record_id AND e.workspace_id = v.workspace_id JOIN blueprints b ON b.id = e.blueprint_id AND b.version = e.blueprint_version AND b.workspace_id = e.workspace_id WHERE r.file_id = $1 AND r.workspace_id = $2 AND v.active AND e.deleted_at IS NULL AND b.deleted_at IS NULL",
        )
        .bind(file_id)
        .bind(workspace_id)
        .fetch_all(&self.pool)
        .await?)
    }

    /// The files each record's active values reference now, in any context.
    pub async fn records_file_ids(
        &self,
        record_ids: &[Uuid],
    ) -> Result<HashMap<Uuid, HashSet<Uuid>>, RepositoryError> {
        let rows: Vec<(Uuid, Uuid)> = sqlx::query_as(
            "SELECT DISTINCT v.record_id, r.file_id FROM attribute_file_references r JOIN attribute_values v ON v.id = r.attribute_value_id AND v.workspace_id = r.workspace_id WHERE v.record_id = ANY($1) AND v.workspace_id = $2 AND v.active",
        )
        .bind(record_ids)
        .bind(self.workspace_id.0)
        .fetch_all(&self.pool)
        .await?;
        let mut files: HashMap<Uuid, HashSet<Uuid>> = HashMap::new();
        for (record_id, file_id) in rows {
            files.entry(record_id).or_default().insert(file_id);
        }
        Ok(files)
    }

    /// Reads client-safe metadata. Object keys and original filenames remain
    /// repository internals and are never serialized from this method.
    pub async fn file_metadata(&self, file_id: Uuid) -> Result<FileMetadata, RepositoryError> {
        self.files_metadata(&[file_id])
            .await?
            .remove(&file_id)
            .ok_or(RepositoryError::NotFound("file"))
    }

    /// [`Self::file_metadata`] of each live file among `file_ids`, in two
    /// reads however many there are; deleted and unknown IDs are left out.
    pub(super) async fn files_metadata(
        &self,
        file_ids: &[Uuid],
    ) -> Result<HashMap<Uuid, FileMetadata>, RepositoryError> {
        if file_ids.is_empty() {
            return Ok(HashMap::new());
        }
        let workspace_id = self.workspace_id.0;
        let rows = sqlx::query_as::<_, (Uuid, String, String, i64, String, String)>(
            "SELECT id, display_filename, mime_type, byte_size, sha256, status FROM files WHERE id = ANY($1) AND workspace_id = $2 AND deleted_at IS NULL",
        )
        .bind(file_ids)
        .bind(workspace_id)
        .fetch_all(&self.pool)
        .await?;
        let mut files = HashMap::with_capacity(rows.len());
        for (id, filename, mime_type, byte_size, sha256, status) in rows {
            files.insert(
                id,
                FileMetadata {
                    id,
                    filename,
                    mime_type,
                    byte_size,
                    sha256,
                    status: stored_code(status)?,
                    variants: Vec::new(),
                },
            );
        }
        if files.is_empty() {
            return Ok(files);
        }
        let variants = sqlx::query_as::<_, FileVariantRow>(
            "SELECT file_id, kind, mime_type, width, height, byte_size, sha256 FROM file_variants WHERE file_id = ANY($1) AND workspace_id = $2 ORDER BY file_id, kind",
        )
        .bind(file_ids)
        .bind(workspace_id)
        .fetch_all(&self.pool)
        .await?;
        for row in variants {
            if let Some(file) = files.get_mut(&row.file_id) {
                file.variants.push(row.variant.into_domain());
            }
        }
        Ok(files)
    }

    /// Locates a file's original, or one of its variants, for reading.
    /// Fails with [`RepositoryError::FileScanPending`] or
    /// [`RepositoryError::FileInfected`] for a file held back by the
    /// malware scan.
    pub async fn file_object(
        &self,
        file_id: Uuid,
        variant_kind: Option<&str>,
    ) -> Result<FileObject, RepositoryError> {
        let workspace_id = self.workspace_id.0;
        let row = match variant_kind {
            Some(kind) => sqlx::query_as::<_, FileObject>(
                "SELECT v.mime_type, v.byte_size, ''::TEXT AS display_filename, v.object_key, f.status, v.sha256 FROM file_variants v JOIN files f ON f.id = v.file_id AND f.workspace_id = v.workspace_id WHERE v.file_id = $1 AND v.workspace_id = $2 AND v.kind = $3 AND f.deleted_at IS NULL",
            ).bind(file_id).bind(workspace_id).bind(kind).fetch_optional(&self.pool).await?,
            None => sqlx::query_as::<_, FileObject>(
                "SELECT mime_type, byte_size, display_filename, original_key AS object_key, status, sha256 FROM files WHERE id = $1 AND workspace_id = $2 AND deleted_at IS NULL",
            ).bind(file_id).bind(workspace_id).fetch_optional(&self.pool).await?,
        };
        let row = row.ok_or(RepositoryError::NotFound("file"))?;
        // The one place file bytes are located: a file waiting for its
        // malware scan, or found infected, is never read.
        match scan::unscanned_file_error(file_id, row.status) {
            Some(error) => Err(error),
            None => Ok(row),
        }
    }

    /// How text extraction of a file ended, or `None` before it has run.
    pub async fn file_text_extraction(
        &self,
        file_id: Uuid,
    ) -> Result<Option<FileTextExtraction>, RepositoryError> {
        let row = sqlx::query_as::<_, (i32, String, Option<String>, Option<String>)>(
            "SELECT e.extractor_version, e.status, e.failure_reason, v.object_key FROM file_text_extractions e JOIN files f ON f.id = e.file_id AND f.workspace_id = e.workspace_id LEFT JOIN file_variants v ON v.file_id = e.file_id AND v.workspace_id = e.workspace_id AND v.kind = $3 WHERE e.file_id = $1 AND e.workspace_id = $2 AND f.deleted_at IS NULL",
        )
        .bind(file_id)
        .bind(self.workspace_id.0)
        .bind(TEXT_FILE_VARIANT)
        .fetch_optional(&self.pool)
        .await?;
        let Some((version, status, failure, object_key)) = row else {
            return Ok(None);
        };
        let outcome = match (
            stored_code::<FileTextExtractionStatus>(status)?,
            failure,
            object_key,
        ) {
            (FileTextExtractionStatus::Ready, _, Some(object_key)) => {
                FileTextOutcome::Ready { object_key }
            }
            (FileTextExtractionStatus::Failed, Some(failure), _) => {
                FileTextOutcome::Failed(stored_code(failure)?)
            }
            // A ready row whose variant is gone reads as not yet extracted.
            _ => return Ok(None),
        };
        Ok(Some(FileTextExtraction {
            extractor_version: u32::try_from(version).unwrap_or_default(),
            outcome,
        }))
    }

    /// The file IDs of the local value, in position order. The caller holds
    /// the record lock, which serializes every writer of its file values.
    async fn current_file_ids(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        record_id: Uuid,
        attribute_id: Uuid,
        context_id: Uuid,
    ) -> Result<Vec<Uuid>, RepositoryError> {
        Ok(sqlx::query_scalar(
            "SELECT r.file_id FROM attribute_file_references r JOIN attribute_values v ON v.id = r.attribute_value_id AND v.workspace_id = r.workspace_id WHERE v.record_id = $1 AND v.attribute_id = $2 AND v.context_id = $3 AND v.workspace_id = $4 AND v.relationship_target_record_id IS NULL ORDER BY r.position, r.file_id",
        )
        .bind(record_id)
        .bind(attribute_id)
        .bind(context_id)
        .bind(self.workspace_id.0)
        .fetch_all(&mut **transaction)
        .await?)
    }

    /// Replaces a file attribute's local value and commits the record
    /// mutation. Like [`Self::insert_value`], the previous value row and its
    /// references are archived, so history keeps every earlier file list,
    /// even when files are only appended. The change is audited and emitted
    /// through the shared record-mutation seam. Returns the stored record.
    async fn replace_file_value(
        &self,
        mut transaction: Transaction<'_, Postgres>,
        record: &Record,
        change: FileValueChange<'_>,
    ) -> Result<Record, RepositoryError> {
        self.write_file_value(
            &mut transaction,
            record.id,
            change.attribute_id,
            change.context_id,
            &change.after,
        )
        .await?;
        let stored = self.revalidate_record(&mut transaction, record).await?;
        let changes = vec![
            self.file_value_audit_change(&mut transaction, record.id, change)
                .await?,
        ];
        let event = self.core_event(
            ATTRIBUTE_VALUE_CHANGED_V1,
            "record",
            record.id,
            serde_json::to_value(AttributeValueMutationV1 {
                record_id: record.id,
                facts: Self::affected_facts(&changes),
            })
            .expect("attribute-value-changed payload is serializable"),
        );
        self.commit_record_mutation(transaction, changes, event)
            .await?;
        Ok(stored)
    }

    /// The audit change of one file value write: file IDs in order.
    async fn file_value_audit_change(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        record_id: Uuid,
        change: FileValueChange<'_>,
    ) -> Result<AuditEventChange, RepositoryError> {
        let context_code: String = sqlx::query_scalar(
            "SELECT code FROM attribute_contexts WHERE id = $1 AND workspace_id = $2",
        )
        .bind(change.context_id)
        .bind(self.workspace_id.0)
        .fetch_one(&mut **transaction)
        .await?;
        let file_list = |ids: &[Uuid]| {
            (!ids.is_empty())
                .then(|| Value::from(ids.iter().map(Uuid::to_string).collect::<Vec<_>>()))
        };
        let before_value = file_list(&change.before);
        let after_value = file_list(&change.after);
        Ok(AuditEventChange {
            record_id,
            attribute_id: change.attribute_id,
            attribute_code: change.attribute_code.to_owned(),
            context_id: Some(change.context_id),
            context_code: Some(context_code),
            relationship_target_record_id: None,
            change_kind: match (&before_value, &after_value) {
                (None, _) => crate::domain_events::CHANGE_KIND_SET,
                (Some(_), None) => crate::domain_events::CHANGE_KIND_REMOVE,
                (Some(_), Some(_)) => crate::domain_events::CHANGE_KIND_REPLACE,
            },
            before_value,
            after_value,
            origin: None,
        })
    }

    /// Archives the local file value and stores `file_ids` as its new value,
    /// in order, without revalidating, auditing or committing.
    async fn write_file_value(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        record_id: Uuid,
        attribute_id: Uuid,
        context_id: Uuid,
        file_ids: &[Uuid],
    ) -> Result<(), RepositoryError> {
        self.archive_current_value(transaction, record_id, attribute_id, Some(context_id), None)
            .await?;
        let value_id = Uuid::new_v4();
        sqlx::query("INSERT INTO attribute_values (id, workspace_id, record_id, attribute_id, context_id, active) VALUES ($1, $2, $3, $4, $5, true)")
            .bind(value_id).bind(self.workspace_id.0).bind(record_id).bind(attribute_id).bind(context_id)
            .execute(&mut **transaction).await?;
        let references: Vec<(Uuid, i32)> = file_ids
            .iter()
            .enumerate()
            .map(|(position, file_id)| (*file_id, position as i32))
            .collect();
        self.insert_attribute_file_references_in_transaction(transaction, value_id, &references)
            .await
    }

    pub(super) async fn file_upload_attribute(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        record: &Record,
        attribute_code: &str,
    ) -> Result<(Uuid, FilePolicy, ContextEditable), RepositoryError> {
        let row = sqlx::query_as::<_, (Uuid, String, Option<Value>, String, bool)>(
            "SELECT id, value_type, file_policy, context_editable, readonly FROM attributes WHERE code = $1 AND ((blueprint_id = $2 AND blueprint_version = $3) OR record_id = $4) AND workspace_id = $5 AND deleted_at IS NULL",
        )
        .bind(attribute_code).bind(record.blueprint_id).bind(record.blueprint_version).bind(record.id)
        .bind(self.workspace_id.0)
        .fetch_optional(&mut **transaction).await?
        .ok_or(RepositoryError::AttributeNotApplicable)?;
        if row.1 != ValueType::File.as_str() {
            return Err(RepositoryError::AttributeNotApplicable);
        }
        if row.4 {
            return Err(RepositoryError::FileAttributeReadonly);
        }
        let policy = row
            .2
            .and_then(|value| serde_json::from_value(value).ok())
            .ok_or(RepositoryError::InvalidFilePolicy)?;
        Ok((row.0, policy, stored_code(row.3)?))
    }

    async fn file_upload_context(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        context_id: Option<Uuid>,
    ) -> Result<Uuid, RepositoryError> {
        let workspace_id = self.workspace_id.0;
        let context_id = match context_id {
            Some(id) => id,
            None => self.default_context_id(&mut **transaction).await?,
        };
        let exists = sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS (SELECT 1 FROM attribute_contexts WHERE id = $1 AND workspace_id = $2)",
        )
        .bind(context_id)
        .bind(workspace_id)
        .fetch_one(&mut **transaction)
        .await?;
        exists
            .then_some(context_id)
            .ok_or(RepositoryError::InvalidContext)
    }
}

impl SystemRepository {}
