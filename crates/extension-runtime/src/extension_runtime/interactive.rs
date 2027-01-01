//! Run-bound host interfaces of `attricat:host@1.1.0`, for operation runs.
//!
//! Artifact, transfer and administrative catalog calls apply to every run.
//! Interactive runs are additionally confined to their frozen selection:
//! generic page/lookup reads and connector calls are rejected, and every
//! write is checked against the selection and the initiator's live grants.

use std::collections::HashSet;

use attricat_domain::permissions::Permission;

use super::*;
use crate::extensions::InteractiveScope;
use crate::repository::{
    BlueprintRecordLookup, BlueprintRecordPageRequest, BlueprintRecordWrite,
    ExtensionAttricatBatch, ExtensionAttricatIntent, InteractiveRunScope,
    MAX_SELECTION_LINK_ANCHORS, SelectionLink,
};

const SELECTION_SCOPE_ERROR: &str =
    "interactive runs read catalog data through their run-bound selection";

// Borrow only the Sync repository field: `OperationState` holds a resource
// table and is not Sync, so host futures cannot capture `&OperationState`.
async fn load_scope(
    repository: &AttricatRepository,
    run_id: Uuid,
) -> Result<Option<InteractiveRunScope>, String> {
    repository
        .interactive_run_scope(run_id)
        .await
        .map_err(|_| "operation scope could not be loaded".to_owned())
}

/// Confines a batch to what its run's scope reaches. A blueprint run only adds
/// or matches records of its revision, with no system tags or metadata, so it
/// reaches nothing a person filling in the same values could not.
fn check_batch_scope(
    scope: &InteractiveRunScope,
    batch: &ExtensionAttricatBatch,
) -> Result<(), String> {
    for intent in &batch.intents {
        match scope.scope {
            InteractiveScope::Selection => match intent.target_record_id() {
                Some(record_id) if scope.record_ids.contains(&record_id) => {}
                Some(_) => return Err("intent targets a record outside the run selection".into()),
                None => return Err("interactive runs cannot create or upsert records".into()),
            },
            InteractiveScope::Search => return Err("search runs only read records".into()),
            InteractiveScope::Blueprint => match intent {
                ExtensionAttricatIntent::Create {
                    blueprint_id,
                    blueprint_version,
                    system_tags,
                    system_metadata,
                    ..
                }
                | ExtensionAttricatIntent::Upsert {
                    blueprint_id,
                    blueprint_version,
                    system_tags,
                    system_metadata,
                    ..
                } => {
                    if *blueprint_id != scope.blueprint_id
                        || *blueprint_version != scope.blueprint_version
                    {
                        return Err("intent targets another blueprint than the run's".into());
                    }
                    if !system_tags.is_empty()
                        || system_metadata
                            .as_object()
                            .is_none_or(|item| !item.is_empty())
                    {
                        return Err(
                            "blueprint runs cannot set system tags or system metadata".into()
                        );
                    }
                }
                _ => return Err("blueprint runs can only create or upsert records".into()),
            },
        }
    }
    Ok(())
}

/// What a selection run may ask `attricat-data.read` for.
enum SelectionRead {
    /// Blueprint and context lookups by code: shape, not record data.
    Shape,
    /// One record linked from the selection.
    Record(Uuid),
    /// The records linking to a selected record.
    Incoming(Uuid),
}

fn selection_read_kind(request: &str) -> Result<SelectionRead, String> {
    let request: Value = parse_host_request(request, "read request")?;
    let record_id = || {
        request["record_id"]
            .as_str()
            .ok_or_else(|| "read request names no record".to_owned())
            .and_then(|id| parse_uuid(id, "record ID"))
    };
    match request["operation"].as_str() {
        Some("blueprint" | "context") => Ok(SelectionRead::Shape),
        Some("record") => Ok(SelectionRead::Record(record_id()?)),
        Some("incoming") => Ok(SelectionRead::Incoming(record_id()?)),
        _ => Err(SELECTION_SCOPE_ERROR.into()),
    }
}

/// The records of `record_ids` the run's initiator can still read. It
/// borrows only the repository, which is Sync.
async fn initiator_reads(
    repository: &AttricatRepository,
    scope: &InteractiveRunScope,
    record_ids: &[Uuid],
) -> Result<HashSet<Uuid>, String> {
    repository
        .principal_record_ids(
            scope.actor,
            repository.workspace_id(),
            Permission::RecordsRead,
            record_ids,
        )
        .await
        .map(|readable| readable.into_iter().collect())
        .map_err(|error| error.to_string())
}

impl OperationState {
    /// A read of a selection run: blueprint and context lookups, a record
    /// linked from the selection, or the records linking to a selected one,
    /// each only as far as the initiator can still read.
    async fn selection_read(
        &mut self,
        scope: InteractiveRunScope,
        request: String,
    ) -> Result<String, String> {
        if request.len() > MAX_HOST_JSON_BYTES {
            return Err("request exceeds host JSON limit".into());
        }
        match selection_read_kind(&request)? {
            SelectionRead::Shape => self.attricat_data_read(request).await,
            SelectionRead::Record(record_id) => {
                if !self.linked_records.contains(&record_id) {
                    match self
                        .repository
                        .selection_links_record(&scope.record_ids, record_id)
                        .await
                        .map_err(|error| error.to_string())?
                    {
                        SelectionLink::Linked => {
                            self.linked_records.insert(record_id);
                        }
                        SelectionLink::NotLinked => {
                            return Err("the record is not linked from the run selection".into());
                        }
                        SelectionLink::TooManyLinks => {
                            return Err(format!(
                                "more than {MAX_SELECTION_LINK_ANCHORS} records link to the run selection, so only selected records can be read"
                            ));
                        }
                    }
                }
                if !initiator_reads(&self.repository, &scope, &[record_id])
                    .await?
                    .contains(&record_id)
                {
                    return Err("the run's initiator can no longer read the record".into());
                }
                self.attricat_data_read(request).await
            }
            SelectionRead::Incoming(record_id) => {
                if !scope.record_ids.contains(&record_id) {
                    return Err("incoming reads start at a record of the run selection".into());
                }
                if !initiator_reads(&self.repository, &scope, &[record_id])
                    .await?
                    .contains(&record_id)
                {
                    return Err("the run's initiator can no longer read the record".into());
                }
                let mut page: Value =
                    parse_host_request(&self.attricat_data_read(request).await?, "incoming page")?;
                // A page keeps its cursor, so leaving out records the
                // initiator cannot read only shortens it.
                let ids: Vec<Uuid> = page["items"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|item| item["id"].as_str()?.parse().ok())
                    .collect();
                let readable = initiator_reads(&self.repository, &scope, &ids).await?;
                if let Some(items) = page["items"].as_array_mut() {
                    items.retain(|item| {
                        item["id"]
                            .as_str()
                            .and_then(|id| id.parse().ok())
                            .is_some_and(|id: Uuid| readable.contains(&id))
                    });
                }
                bounded_serialize(&page)
            }
        }
    }

    /// Validates a batch against an interactive run's scope, then applies it
    /// with the initiator as the authorization actor.
    async fn interactive_batch(
        &mut self,
        scope: InteractiveRunScope,
        batch: ExtensionAttricatBatch,
    ) -> Result<String, String> {
        check_batch_scope(&scope, &batch)?;
        let mut host = self.host();
        host.require_all_active(batch_capabilities(&batch)).await?;
        let repository = self.repository.for_interactive_run(
            &self.installation.extension_id,
            self.run_id,
            &scope,
        );
        let outcomes = AttricatMutationService::new(&repository)
            .execute_extension_attricat_batch(batch)
            .await
            .map_err(|error| error.to_string())?;
        bounded_serialize(&outcomes)
    }
}

/// The longest selection page cursor a component may pass back.
const MAX_SELECTION_CURSOR_BYTES: usize = 32;

impl wit::selection::Host for OperationState {
    async fn describe(&mut self) -> Result<String, String> {
        let scope = load_scope(&self.repository, self.run_id)
            .await?
            .ok_or_else(|| "this run has no interactive selection".to_owned())?;
        // A toolbar with the default context selected names no context, but
        // catalog calls need one.
        let default_context_id = self
            .repository
            .default_attribute_context_id()
            .await
            .map_err(|error| error.to_string())?;
        bounded_serialize(&json!({
            "scope": scope.scope.as_str(),
            "default_context_id": default_context_id,
            "count": scope.record_ids.len(),
            "blueprint_id": scope.blueprint_id,
            "blueprint_version": scope.blueprint_version,
            "context_id": scope.context_id,
        }))
    }

    async fn page(&mut self, cursor: String, limit: u32) -> Result<String, String> {
        if cursor.len() > MAX_SELECTION_CURSOR_BYTES {
            return Err("selection cursor is invalid".into());
        }
        let scope = load_scope(&self.repository, self.run_id)
            .await?
            .filter(|scope| scope.scope != InteractiveScope::Search)
            .ok_or_else(|| "this run has no interactive selection".to_owned())?;
        let mut host = self.host();
        host.require_active(ATTRICAT_READ_CAPABILITY).await?;
        let page = self
            .repository
            .interactive_selection_page(&self.installation.extension_id, &scope, &cursor, limit)
            .await
            .map_err(|error| error.to_string())?;
        bounded_serialize(&page)
    }
}

const BLUEPRINT_RUN_ERROR: &str = "this call is not available in this kind of run";

/// The scope of a run that may read its blueprint's shape and records.
async fn load_records_scope(
    repository: &AttricatRepository,
    run_id: Uuid,
) -> Result<InteractiveRunScope, String> {
    load_scope(repository, run_id)
        .await?
        .filter(|scope| scope.scope != InteractiveScope::Selection)
        .ok_or_else(|| BLUEPRINT_RUN_ERROR.to_owned())
}

async fn load_blueprint_scope(
    repository: &AttricatRepository,
    run_id: Uuid,
) -> Result<InteractiveRunScope, String> {
    load_scope(repository, run_id)
        .await?
        .filter(|scope| scope.scope == InteractiveScope::Blueprint)
        .ok_or_else(|| BLUEPRINT_RUN_ERROR.to_owned())
}

impl wit::blueprint_records::Host for OperationState {
    async fn describe(&mut self) -> Result<String, String> {
        let scope = load_records_scope(&self.repository, self.run_id).await?;
        let mut host = self.host();
        host.require_active(ATTRICAT_READ_CAPABILITY).await?;
        let shape = self
            .repository
            .blueprint_record_shape(&scope, self.run_id)
            .await
            .map_err(|error| error.to_string())?;
        bounded_serialize(&shape)
    }

    async fn resolve(&mut self, request: String) -> Result<String, String> {
        let lookup: BlueprintRecordLookup = parse_host_request(&request, "record lookup")?;
        let scope = load_blueprint_scope(&self.repository, self.run_id).await?;
        let mut host = self.host();
        host.require_active(ATTRICAT_READ_CAPABILITY).await?;
        let matches = self
            .repository
            .resolve_blueprint_records(&scope, lookup)
            .await
            .map_err(|error| error.to_string())?;
        bounded_serialize(&matches)
    }

    async fn page(&mut self, request: String) -> Result<String, String> {
        let page: BlueprintRecordPageRequest = parse_host_request(&request, "record page")?;
        let scope = load_records_scope(&self.repository, self.run_id).await?;
        if scope.scope != InteractiveScope::Search {
            return Err(BLUEPRINT_RUN_ERROR.into());
        }
        let mut host = self.host();
        host.require_active(ATTRICAT_READ_CAPABILITY).await?;
        let page = self
            .repository
            .blueprint_record_page(&scope, self.run_id, &page)
            .await
            .map_err(|error| error.to_string())?;
        bounded_serialize(&page)
    }

    async fn write(&mut self, request: String) -> Result<String, String> {
        if request.len() > MAX_RECORD_WRITE_JSON_BYTES {
            return Err("record write exceeds host JSON limit".into());
        }
        let write: BlueprintRecordWrite =
            serde_json::from_str(&request).map_err(|_| "invalid record write".to_owned())?;
        require_operation_batch_key(&write.batch_key, &self.batch_key)?;
        let scope = load_blueprint_scope(&self.repository, self.run_id).await?;
        let mut host = self.host();
        host.require_active(ATTRICAT_WRITE_CAPABILITY).await?;
        let repository = self.repository.for_interactive_run(
            &self.installation.extension_id,
            self.run_id,
            &scope,
        );
        let outcomes = repository
            .write_blueprint_records(&scope, write)
            .await
            .map_err(|error| error.to_string())?;
        bounded_serialize(&outcomes)
    }
}

impl wit::attricat_data::Host for OperationState {
    async fn read(&mut self, request: String) -> Result<String, String> {
        match load_scope(&self.repository, self.run_id).await? {
            None => self.attricat_data_read(request).await,
            Some(scope) if scope.scope == InteractiveScope::Selection => {
                self.selection_read(scope, request).await
            }
            Some(_) => Err(SELECTION_SCOPE_ERROR.into()),
        }
    }

    async fn batch(&mut self, request: String) -> Result<String, String> {
        if request.len() > MAX_HOST_JSON_BYTES {
            return Err("request exceeds host JSON limit".into());
        }
        let Some(scope) = load_scope(&self.repository, self.run_id).await? else {
            return self.attricat_data_batch(request).await;
        };
        let input: AttricatCommandRequest = parse_storage_request(&request)?;
        let AttricatCommandRequest::Batch { batch } = input;
        require_operation_batch_key(&batch.batch_key, &self.batch_key)?;
        self.interactive_batch(scope, batch).await
    }
}

impl wit::attricat::Host for OperationState {
    async fn schema(
        &mut self,
        blueprint_id: String,
        blueprint_version: u64,
        context_id: String,
    ) -> Result<String, String> {
        // A blueprint run needs its revision's shape to build intents; the
        // shape is not record data.
        if let Some(scope) = load_scope(&self.repository, self.run_id).await?
            && (scope.scope != InteractiveScope::Blueprint
                || scope.blueprint_id.to_string() != blueprint_id
                || scope.blueprint_version as u64 != blueprint_version)
        {
            return Err(SELECTION_SCOPE_ERROR.into());
        }
        self.attricat_schema(blueprint_id, blueprint_version, context_id)
            .await
    }

    async fn page(
        &mut self,
        blueprint_id: String,
        blueprint_version: u64,
        context_id: String,
        cursor: String,
        limit: u32,
    ) -> Result<String, String> {
        if load_scope(&self.repository, self.run_id).await?.is_some() {
            return Err(SELECTION_SCOPE_ERROR.into());
        }
        self.attricat_page(blueprint_id, blueprint_version, context_id, cursor, limit)
            .await
    }

    async fn upsert_batch(&mut self, request: String) -> Result<(), String> {
        if load_scope(&self.repository, self.run_id).await?.is_some() {
            return Err(SELECTION_SCOPE_ERROR.into());
        }
        self.attricat_upsert_batch(request).await
    }

    async fn page_v2(&mut self, request: String) -> Result<String, String> {
        if load_scope(&self.repository, self.run_id).await?.is_some() {
            return Err(SELECTION_SCOPE_ERROR.into());
        }
        self.attricat_page_v2(request).await
    }

    async fn withdrawn(&mut self, cursor: String, limit: u32) -> Result<String, String> {
        if load_scope(&self.repository, self.run_id).await?.is_some() {
            return Err(SELECTION_SCOPE_ERROR.into());
        }
        self.attricat_withdrawn(cursor, limit).await
    }
}

impl wit::transfer::Host for OperationState {
    async fn fetch_input(&mut self, request: String) -> Result<String, String> {
        let network_wait = self.network_wait.clone();
        network_wait
            .around(self.transfer_fetch_input(request))
            .await
    }

    async fn deliver_output(&mut self, request: String) -> Result<String, String> {
        let network_wait = self.network_wait.clone();
        network_wait
            .around(self.transfer_deliver_output(request))
            .await
    }

    async fn fetch_input_v2(&mut self, request: String) -> Result<String, String> {
        let network_wait = self.network_wait.clone();
        network_wait
            .around(self.transfer_fetch_input_v2(request))
            .await
    }

    async fn deliver_output_v2(&mut self, request: String) -> Result<String, String> {
        let network_wait = self.network_wait.clone();
        network_wait
            .around(self.transfer_deliver_output_v2(request))
            .await
    }

    async fn open_record_file(&mut self, request: String) -> Result<String, String> {
        self.transfer_open_record_file(request).await
    }

    async fn exchange_v1(&mut self, request: String) -> Result<String, String> {
        let network_wait = self.network_wait.clone();
        network_wait
            .around(self.transfer_exchange_v1(request))
            .await
    }
}
