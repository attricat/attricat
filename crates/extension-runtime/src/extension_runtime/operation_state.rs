//! Per-run operation state: artifacts, batches, transfers and connector pages.

use super::*;

impl OperationState {
    pub(super) fn new(
        installation: ExtensionRuntimeInstallation,
        repository: AttricatRepository,
        object_store: Arc<dyn ObjectStore>,
        run_id: Uuid,
        batch_key: &str,
    ) -> Self {
        Self {
            installation,
            repository,
            object_store,
            run_id,
            batch_key: batch_key.to_owned(),
            artifacts: ResourceTable::new(),
            run_facts: Arc::default(),
            network_wait: NetworkWait::default(),
            linked_records: HashSet::new(),
        }
    }

    /// Host state for one of the run's own calls: the run's installation and
    /// repository, bounded by the run's scope.
    pub(super) fn host(&self) -> HostState {
        let mut host = HostState::new(self.installation.clone(), self.repository.clone(), 0);
        host.run_id = Some(self.run_id);
        host.run_facts = self.run_facts.clone();
        host
    }

    /// Requires `capability` of the snapshot the run began with and of the
    /// installation as it is now. The future borrows nothing of this state,
    /// which holds a resource table and is not Sync.
    fn require_artifact_access(
        &self,
        capability: &'static str,
    ) -> impl Future<Output = Result<(), String>> + use<> {
        let granted = self.installation.capability_grants.contains(capability);
        let repository = self.repository.clone();
        let extension_id = self.installation.extension_id.clone();
        let release_id = self.installation.installed_release_id;
        async move {
            let missing = || format!("missing capability '{capability}'");
            if !granted {
                return Err(missing());
            }
            let installation = repository
                .runtime_extension_installation(&extension_id, release_id)
                .await
                .map_err(|_| "extension authorization could not be checked")?
                .ok_or_else(|| "extension invocation is no longer authorized".to_owned())?;
            if !installation.capability_grants.contains(capability) {
                return Err(missing());
            }
            Ok(())
        }
    }
}

/// Where a completed operation artifact is stored. The prefix is an immutable
/// storage format contract: future artifact layouts get a new version rather
/// than changing how v1 objects read.
fn operation_artifact_key(artifact_id: Uuid) -> String {
    format!("extension-operation-artifacts/v1/{artifact_id}")
}

pub(super) fn require_operation_batch_key(supplied: &str, current: &str) -> Result<(), String> {
    if supplied != current || current.is_empty() {
        return Err("batch key must match the current operation batch".into());
    }
    Ok(())
}

/// The batch an output chunk's key names: `<batch key>`, or `<batch key>/<n>`
/// for a further chunk of the same batch.
pub(super) fn output_batch_key(supplied: &str) -> Result<&str, String> {
    match supplied.split_once(OUTPUT_CHUNK_SEPARATOR) {
        None => Ok(supplied),
        Some((batch, chunk)) => chunk
            .parse::<u32>()
            .ok()
            .filter(|number| {
                (1..MAX_OUTPUT_CHUNKS_PER_BATCH).contains(number) && number.to_string() == chunk
            })
            .map(|_| batch)
            .ok_or_else(|| {
                format!("a batch appends at most {MAX_OUTPUT_CHUNKS_PER_BATCH} chunks to an output")
            }),
    }
}

impl OperationState {
    pub(super) async fn attricat_schema(
        &mut self,
        blueprint_id: String,
        blueprint_version: u64,
        context_id: String,
    ) -> Result<String, String> {
        let mut host = self.host();
        host.require_active(ATTRICAT_READ_CAPABILITY).await?;
        let blueprint = parse_uuid(&blueprint_id, "blueprint ID")?;
        let version = i64::try_from(blueprint_version).map_err(|_| "invalid blueprint version")?;
        let context = parse_uuid(&context_id, "context ID")?;
        if let Some((selected_blueprint, selected_context, selected_version, _, _)) = self
            .repository
            .connector_run_scope(self.run_id)
            .await
            .map_err(|error| error.to_string())?
            && (blueprint, context, version)
                != (selected_blueprint, selected_context, selected_version)
        {
            return Err("connector schema is outside the host-selected job scope".into());
        }
        host.repository
            .get_context_by_id(context)
            .await
            .map_err(|error| error.to_string())?
            .ok_or_else(|| "context not found".to_owned())?;
        host.repository
            .get_blueprint_revision(blueprint, version)
            .await
            .map_err(|error| error.to_string())?
            .ok_or_else(|| "blueprint revision not found".to_owned())?;
        let attrs = host
            .repository
            .list_attributes(blueprint, version)
            .await
            .map_err(|error| error.to_string())?;
        bounded_serialize(
            &json!({"attributes": attrs.iter().map(|a| json!({"id":a.code,"kind":a.value_type})).collect::<Vec<_>>()}),
        )
    }

    pub(super) async fn attricat_page(
        &mut self,
        blueprint_id: String,
        blueprint_version: u64,
        context_id: String,
        cursor: String,
        limit: u32,
    ) -> Result<String, String> {
        let mut host = self.host();
        host.require_active(ATTRICAT_READ_CAPABILITY).await?;
        if limit == 0 || limit > MAX_CONNECTOR_PAGE_LIMIT {
            return Err(format!(
                "connector page limit must be 1-{MAX_CONNECTOR_PAGE_LIMIT}"
            ));
        }
        let blueprint = parse_uuid(&blueprint_id, "blueprint ID")?;
        let version = i64::try_from(blueprint_version).map_err(|_| "invalid blueprint version")?;
        let context = parse_uuid(&context_id, "context ID")?;
        let publication_context_id = if let Some((
            selected_blueprint,
            selected_context,
            selected_version,
            channel,
            direction,
        )) = self
            .repository
            .connector_run_scope(self.run_id)
            .await
            .map_err(|error| error.to_string())?
        {
            if direction != "export"
                || (blueprint, context, version)
                    != (selected_blueprint, selected_context, selected_version)
            {
                return Err("connector page is outside the host-selected export scope".into());
            }
            channel
        } else {
            None
        };
        let page = host
            .repository
            .extension_attricat_page(ExtensionAttricatPageRequest {
                blueprint_id: blueprint,
                blueprint_version: version,
                context_id: Some(context),
                publication_context_id,
                cursor: (!cursor.is_empty()).then_some(cursor),
                limit,
            })
            .await
            .map_err(|error| error.to_string())?;
        let attributes = host
            .repository
            .list_attributes(blueprint, version)
            .await
            .map_err(|error| error.to_string())?;
        let mut rows = Vec::with_capacity(page.records.len());
        for record in page.records {
            let mut row = serde_json::Map::new();
            for value in host
                .repository
                .extension_attricat_values_at(record.id, page.snapshot_at)
                .await
                .map_err(|error| error.to_string())?
            {
                if value.context_id == Some(context)
                    && let Some(attribute) = attributes
                        .iter()
                        .find(|attribute| attribute.id == value.attribute_id)
                {
                    row.insert(attribute.code.clone(), value.value);
                }
            }
            rows.push(row);
        }
        bounded_serialize(&json!({"rows":rows,"next_cursor":page.next_cursor}))
    }

    pub(super) async fn attricat_upsert_batch(&mut self, request: String) -> Result<(), String> {
        if request.len() > MAX_HOST_JSON_BYTES {
            return Err("request exceeds host JSON limit".into());
        }
        let input: ConnectorUpsertBatch = parse_storage_request(&request)?;
        require_operation_batch_key(&input.batch_key, &self.batch_key)?;
        if input.run_id != self.run_id {
            return Err("batch run ID does not match".into());
        }
        if input.intents.is_empty() || input.intents.len() > MAX_EXTENSION_BATCH_INTENTS {
            return Err(format!(
                "batch must contain 1-{MAX_EXTENSION_BATCH_INTENTS} intents"
            ));
        }
        let mut host = self.host();
        host.require_active(ATTRICAT_WRITE_CAPABILITY).await?;
        let version =
            i64::try_from(input.blueprint_version).map_err(|_| "invalid blueprint version")?;
        if let Some((selected_blueprint, selected_context, selected_version, _, direction)) = self
            .repository
            .connector_run_scope(self.run_id)
            .await
            .map_err(|error| error.to_string())?
            && (direction != "import"
                || (input.blueprint_id, input.context_id, version)
                    != (selected_blueprint, selected_context, selected_version))
        {
            return Err("connector upsert is outside the host-selected import scope".into());
        }
        let attrs = host
            .repository
            .list_attributes(input.blueprint_id, version)
            .await
            .map_err(|error| error.to_string())?;
        let mut intents = Vec::with_capacity(input.intents.len());
        for row in input.intents {
            let lookup = attrs
                .iter()
                .find(|a| a.code == row.business_key && !a.readonly)
                .ok_or_else(|| "business key attribute is not writable".to_owned())?;
            if row.values.get(&row.business_key) != Some(&Value::String(row.key.clone())) {
                return Err("business key value does not match the lookup value".into());
            }
            if row.key.is_empty()
                || row.key.len() > MAX_EXTENSION_LOOKUP_VALUE_BYTES
                || row.values.len() > MAX_CONNECTOR_UPSERT_VALUES
            {
                return Err("invalid bounded upsert row".into());
            }
            let mut values = Vec::with_capacity(row.values.len());
            for (code, value) in row.values {
                if !attrs.iter().any(|a| a.code == code && !a.readonly) {
                    return Err("upsert attribute is not writable".into());
                }
                values.push(NewAttributeValue::Scalar {
                    attribute_id: None,
                    attribute_code: Some(code),
                    context_id: Some(input.context_id),
                    value,
                });
            }
            intents.push(ExtensionAttricatIntent::Upsert {
                intent_key: row.row.to_string(),
                blueprint_id: input.blueprint_id,
                blueprint_version: version,
                lookup_attribute_id: lookup.id,
                lookup_value: row.key,
                values,
                relationships: Vec::new(),
                remove_values: Vec::new(),
                system_tags: Vec::new(),
                system_metadata: json!({}),
            });
        }
        let repository = host
            .repository
            .for_extension(&host.installation.extension_id);
        let outcomes = AttricatMutationService::new(&repository)
            .execute_extension_attricat_batch(ExtensionAttricatBatch {
                batch_key: input.batch_key,
                dry_run: false,
                intents,
            })
            .await
            .map_err(|error| error.to_string())?;
        if outcomes.iter().any(|outcome| outcome.error.is_some()) {
            return Err("one or more catalog intents were rejected".into());
        }
        Ok(())
    }
}

impl OperationState {
    pub(super) async fn attricat_data_read(&mut self, request: String) -> Result<String, String> {
        if request.len() > MAX_HOST_JSON_BYTES {
            return Err("request exceeds host JSON limit".into());
        }
        if self
            .repository
            .connector_run_scope(self.run_id)
            .await
            .map_err(|error| error.to_string())?
            .is_some()
        {
            return Err("scoped jobs must use host-filtered connector catalog calls".into());
        }
        let mut host = self.host();
        host.require_active(ATTRICAT_READ_CAPABILITY).await?;
        host.attricat_read_call(&request).await
    }

    pub(super) async fn attricat_data_batch(&mut self, request: String) -> Result<String, String> {
        if request.len() > MAX_HOST_JSON_BYTES {
            return Err("request exceeds host JSON limit".into());
        }
        let scope = self
            .repository
            .connector_run_scope(self.run_id)
            .await
            .map_err(|error| error.to_string())?;
        let input: AttricatCommandRequest = parse_storage_request(&request)?;
        let AttricatCommandRequest::Batch { batch } = input;
        require_operation_batch_key(&batch.batch_key, &self.batch_key)?;
        if let Some((blueprint_id, ..)) = scope {
            return self.scoped_annotation_batch(blueprint_id, batch).await;
        }
        self.apply_batch(batch).await
    }
}

impl OperationState {
    pub(super) async fn artifacts_append_output(
        &mut self,
        name: String,
        media_type: String,
        batch_key: String,
        bytes: Vec<u8>,
    ) -> Result<(), String> {
        self.require_artifact_access(ARTIFACTS_WRITE_CAPABILITY)
            .await?;
        require_operation_batch_key(output_batch_key(&batch_key)?, &self.batch_key)?;
        let hash = hex::encode(Sha256::digest(&bytes));
        let chunk = self
            .repository
            .reserve_extension_output_chunk(
                self.run_id,
                &name,
                &media_type,
                &batch_key,
                bytes.len(),
                &hash,
            )
            .await
            .map_err(|error| error.to_string())?;
        if !chunk.uploaded {
            self.object_store
                .put(
                    &chunk.key,
                    StoredObject {
                        bytes: bytes.into(),
                        content_type: Some(media_type),
                    },
                )
                .await
                .map_err(|_| "output staging storage is unavailable".to_owned())?;
            self.repository
                .confirm_extension_output_chunk(chunk.id, self.run_id)
                .await
                .map_err(|error| error.to_string())?;
        }
        Ok(())
    }

    /// `artifacts.publish-input` (1.7): makes a completed input the host
    /// wrote for this run the output `name`, without copying it through the
    /// component. Reading the input and writing an output are both needed.
    pub(super) async fn artifacts_publish_input(
        &mut self,
        artifact_id: String,
        name: String,
    ) -> Result<String, String> {
        self.require_artifact_access(ARTIFACTS_READ_CAPABILITY)
            .await?;
        self.require_artifact_access(ARTIFACTS_WRITE_CAPABILITY)
            .await?;
        let artifact_id = artifact_id
            .parse::<Uuid>()
            .map_err(|_| "invalid input artifact handle")?;
        self.repository
            .publish_extension_input(
                self.run_id,
                &self.installation.extension_id,
                self.installation.installed_release_id,
                artifact_id,
                &name,
            )
            .await
            .map(|output| output.to_string())
            .map_err(|error| error.to_string())
    }

    pub(super) async fn artifacts_finalize_output(
        &mut self,
        name: String,
    ) -> Result<String, String> {
        self.require_artifact_access(ARTIFACTS_WRITE_CAPABILITY)
            .await?;
        let (media_type, existing, chunks) = self
            .repository
            .extension_output_chunks(self.run_id, &name)
            .await
            .map_err(|error| error.to_string())?;
        if chunks.is_empty() {
            return Err("output contains no chunks".into());
        }
        let artifact = match existing {
            Some(id) => self
                .repository
                .extension_output_artifact(self.run_id, id)
                .await
                .map_err(|error| error.to_string())?,
            None => {
                let artifact = self
                    .repository
                    .create_extension_operation_output_artifact(
                        self.run_id,
                        &self.installation.extension_id,
                        self.installation.installed_release_id,
                        &media_type,
                    )
                    .await
                    .map_err(|error| error.to_string())?;
                let assigned = self
                    .repository
                    .set_extension_output_artifact(self.run_id, &name, artifact.id)
                    .await
                    .map_err(|error| error.to_string())?;
                if assigned != artifact.id {
                    let _ = self
                        .repository
                        .abort_extension_operation_artifact(artifact.id, self.run_id)
                        .await;
                    self.repository
                        .extension_output_artifact(self.run_id, assigned)
                        .await
                        .map_err(|error| error.to_string())?
                } else {
                    artifact
                }
            }
        };
        if artifact.state == ArtifactState::Completed {
            return Ok(artifact.id.to_string());
        }
        let path =
            std::env::temp_dir().join(format!("attricat-operation-finalize-{}", artifact.id));
        let _remove_on_drop = TempFile(path.clone());
        async {
            let mut file =
                File::create(&path).map_err(|_| "temporary output unavailable".to_owned())?;
            let mut hasher = Sha256::new();
            let mut length: i64 = 0;
            for chunk in chunks {
                let object = self
                    .object_store
                    .get(&chunk.object_key)
                    .await
                    .map_err(|_| "staged output unavailable".to_owned())?;
                if object.bytes.len() != chunk.content_length as usize
                    || hex::encode(Sha256::digest(&object.bytes)) != chunk.checksum_sha256
                {
                    return Err("staged output checksum mismatch".into());
                }
                length += chunk.content_length as i64;
                if length > crate::repository::MAX_OPERATION_ARTIFACT_BYTES {
                    return Err("output quota exhausted".into());
                }
                file.write_all(&object.bytes)
                    .map_err(|_| "temporary output unavailable".to_owned())?;
                hasher.update(&object.bytes);
            }
            drop(file);
            if artifact.content_length == 0 {
                self.repository
                    .reserve_extension_operation_artifact_bytes(artifact.id, self.run_id, length)
                    .await
                    .map_err(|error| error.to_string())?;
            } else if artifact.content_length != length {
                return Err("output length changed across finalize retry".into());
            }
            let key = operation_artifact_key(artifact.id);
            self.object_store
                .put_file(&key, &path, Some(&media_type))
                .await
                .map_err(|_| "output storage unavailable".to_owned())?;
            let checksum = hex::encode(hasher.finalize());
            self.repository
                .complete_extension_operation_artifact(artifact.id, self.run_id, &checksum, &key)
                .await
                .map_err(|error| error.to_string())?;
            Ok(artifact.id.to_string())
        }
        .await
    }

    pub(super) async fn artifacts_open_input(
        &mut self,
        artifact_id: String,
    ) -> Result<Resource<InputArtifactStream>, String> {
        self.require_artifact_access(ARTIFACTS_READ_CAPABILITY)
            .await?;
        let artifact = self
            .repository
            .extension_operation_input_artifact(
                self.run_id,
                &self.installation.extension_id,
                self.installation.installed_release_id,
                &artifact_id,
            )
            .await
            .map_err(|_| "operation input artifact is not authorized".to_owned())?;
        self.artifacts
            .push(InputArtifactStream {
                artifact,
                offset: 0,
            })
            .map_err(|_| "artifact handle limit reached".to_owned())
    }

    pub(super) async fn artifacts_describe_input(
        &mut self,
        handle: Resource<InputArtifactStream>,
    ) -> Result<wit::artifacts::InputMetadata, String> {
        self.require_artifact_access(ARTIFACTS_READ_CAPABILITY)
            .await?;
        let artifact = self
            .artifacts
            .get(&handle)
            .map_err(|_| "invalid artifact handle".to_owned())?;
        Ok(wit::artifacts::InputMetadata {
            content_length: artifact.artifact.content_length as u64,
            media_type: artifact.artifact.media_type.clone(),
            checksum_sha256: artifact
                .artifact
                .checksum_sha256
                .clone()
                .unwrap_or_default(),
        })
    }

    pub(super) async fn artifacts_read(
        &mut self,
        handle: Resource<InputArtifactStream>,
        max_bytes: u32,
    ) -> Result<Vec<u8>, String> {
        let offset = self
            .artifacts
            .get(&handle)
            .map_err(|_| "invalid artifact handle".to_owned())?
            .offset;
        let bytes = self
            .read_artifact_range(&handle, offset, max_bytes, MAX_ARTIFACT_CHUNK_BYTES)
            .await?;
        self.artifacts
            .get_mut(&handle)
            .map_err(|_| "invalid artifact handle".to_owned())?
            .offset += bytes.len() as i64;
        Ok(bytes)
    }

    /// `artifacts.read-range` (1.9): any part of an input, without moving the
    /// position `read` continues from.
    pub(super) async fn artifacts_read_range(
        &mut self,
        handle: Resource<InputArtifactStream>,
        offset: u64,
        max_bytes: u32,
    ) -> Result<Vec<u8>, String> {
        let offset = i64::try_from(offset).map_err(|_| "invalid artifact offset".to_owned())?;
        self.read_artifact_range(&handle, offset, max_bytes, MAX_ARTIFACT_RANGE_BYTES)
            .await
    }

    async fn read_artifact_range(
        &mut self,
        handle: &Resource<InputArtifactStream>,
        offset: i64,
        max_bytes: u32,
        limit: usize,
    ) -> Result<Vec<u8>, String> {
        self.require_artifact_access(ARTIFACTS_READ_CAPABILITY)
            .await?;
        let max_bytes =
            usize::try_from(max_bytes).map_err(|_| "invalid artifact chunk".to_owned())?;
        if max_bytes == 0 || max_bytes > limit {
            return Err("artifact read chunk exceeds limit".into());
        }
        let (key, length) = {
            let stream = self
                .artifacts
                .get(handle)
                .map_err(|_| "invalid artifact handle".to_owned())?;
            (
                stream
                    .artifact
                    .object_key
                    .clone()
                    .ok_or_else(|| "artifact is unavailable".to_owned())?,
                stream.artifact.content_length,
            )
        };
        if offset >= length {
            return Ok(Vec::new());
        }
        let end = offset.saturating_add(max_bytes as i64 - 1).min(length - 1);
        let object = self
            .object_store
            .get_range(&key, Some(&format!("bytes={offset}-{end}")))
            .await
            .map_err(|_| "artifact storage is unavailable".to_owned())?;
        if object.bytes.len() > max_bytes {
            return Err("artifact storage returned oversized chunk".into());
        }
        Ok(object.bytes.to_vec())
    }

    pub(super) async fn artifacts_create_output(
        &mut self,
        media_type: String,
    ) -> Result<Resource<OutputArtifactStream>, String> {
        self.require_artifact_access(ARTIFACTS_WRITE_CAPABILITY)
            .await?;
        let artifact = self
            .repository
            .create_extension_operation_output_artifact(
                self.run_id,
                &self.installation.extension_id,
                self.installation.installed_release_id,
                &media_type,
            )
            .await
            .map_err(|_| "operation artifact quota exhausted".to_owned())?;
        let path =
            std::env::temp_dir().join(format!("attricat-operation-artifact-{}", artifact.id));
        File::create(&path).map_err(|_| "temporary artifact storage is unavailable".to_owned())?;
        self.artifacts
            .push(OutputArtifactStream {
                artifact,
                path,
                hasher: Sha256::new(),
            })
            .map_err(|_| "artifact handle limit reached".to_owned())
    }

    pub(super) async fn artifacts_write(
        &mut self,
        handle: Resource<OutputArtifactStream>,
        bytes: Vec<u8>,
    ) -> Result<(), String> {
        self.require_artifact_access(ARTIFACTS_WRITE_CAPABILITY)
            .await?;
        if bytes.is_empty() || bytes.len() > MAX_ARTIFACT_CHUNK_BYTES {
            return Err("artifact write chunk exceeds limit".into());
        }
        let artifact_id = self
            .artifacts
            .get(&handle)
            .map_err(|_| "invalid artifact handle".to_owned())?
            .artifact
            .id;
        self.repository
            .reserve_extension_operation_artifact_bytes(
                artifact_id,
                self.run_id,
                bytes.len() as i64,
            )
            .await
            .map_err(|_| "operation artifact quota exhausted".to_owned())?;
        let output = self
            .artifacts
            .get_mut(&handle)
            .map_err(|_| "invalid artifact handle".to_owned())?;
        OpenOptions::new()
            .append(true)
            .open(&output.path)
            .and_then(|mut file| file.write_all(&bytes))
            .map_err(|_| "temporary artifact storage is unavailable".to_owned())?;
        output.hasher.update(&bytes);
        Ok(())
    }

    pub(super) async fn artifacts_complete(
        &mut self,
        handle: Resource<OutputArtifactStream>,
        checksum_sha256: String,
    ) -> Result<wit::artifacts::OutputMetadata, String> {
        self.require_artifact_access(ARTIFACTS_WRITE_CAPABILITY)
            .await?;
        let output = self
            .artifacts
            .delete(handle)
            .map_err(|_| "invalid artifact handle".to_owned())?;
        let actual = hex::encode(output.hasher.clone().finalize());
        if checksum_sha256 != actual {
            let _ = self
                .repository
                .abort_extension_operation_artifact(output.artifact.id, self.run_id)
                .await;
            return Err("artifact checksum mismatch".into());
        }
        let key = operation_artifact_key(output.artifact.id);
        if self
            .object_store
            .put_file(&key, &output.path, Some(&output.artifact.media_type))
            .await
            .is_err()
        {
            let _ = self
                .repository
                .abort_extension_operation_artifact(output.artifact.id, self.run_id)
                .await;
            return Err("artifact storage is unavailable".into());
        }
        let artifact = match self
            .repository
            .complete_extension_operation_artifact(output.artifact.id, self.run_id, &actual, &key)
            .await
        {
            Ok(artifact) => artifact,
            Err(_) => {
                // An object write can succeed before its database completion
                // transaction. Delete that orphan before returning; the
                // incomplete row is also terminalized so retry cannot expose it.
                let _ = self.object_store.delete(&key).await;
                let _ = self
                    .repository
                    .abort_extension_operation_artifact(output.artifact.id, self.run_id)
                    .await;
                return Err("operation output artifact is not completable".into());
            }
        };
        Ok(wit::artifacts::OutputMetadata {
            artifact_id: artifact.id.to_string(),
            content_length: artifact.content_length as u64,
            media_type: artifact.media_type,
            checksum_sha256: actual,
        })
    }

    pub(super) async fn artifacts_abort(
        &mut self,
        handle: Resource<OutputArtifactStream>,
    ) -> Result<(), String> {
        self.require_artifact_access(ARTIFACTS_WRITE_CAPABILITY)
            .await?;
        let output = self
            .artifacts
            .delete(handle)
            .map_err(|_| "invalid artifact handle".to_owned())?;
        self.repository
            .abort_extension_operation_artifact(output.artifact.id, self.run_id)
            .await
            .map_err(|_| "operation output artifact could not be aborted".to_owned())?;
        Ok(())
    }
}

impl OperationState {
    pub(super) async fn artifacts_drop_input(
        &mut self,
        handle: Resource<InputArtifactStream>,
    ) -> wasmtime::Result<()> {
        self.artifacts.delete(handle)?;
        Ok(())
    }
}

impl OperationState {
    pub(super) async fn artifacts_drop_output(
        &mut self,
        handle: Resource<OutputArtifactStream>,
    ) -> wasmtime::Result<()> {
        if let Ok(output) = self.artifacts.delete(handle) {
            // Resource destruction is the normal trap/unwind cleanup path.
            // It must terminalize the durable record immediately rather than
            // relying solely on the periodic abandoned-stream sweep.
            let _ = self
                .repository
                .abort_extension_operation_artifact(output.artifact.id, self.run_id)
                .await;
        }
        Ok(())
    }
}
