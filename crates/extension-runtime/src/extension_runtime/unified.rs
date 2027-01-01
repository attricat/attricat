//! Host implementation of the `attricat:host` ABI, currently 1.9.0.
//!
//! Every import is linked for every invocation; the host instantiates the
//! component once and loads only the export the invocation needs, so a
//! component may target the combined `attricat-extension` world, the
//! narrower `handler-extension` or `operation-extension` world, or the 1.1
//! `outcome-extension` world. When a component exports the 1.1 interfaces
//! (`event-handler`, `command-handler`, `deferrable-operations`) the host
//! calls them instead of the 1.0 `handler` and `operations`.
//!
//! Run-bound interfaces are implemented by the operation state (including
//! the interactive selection confinement) and fail outside an operation run.
//! Direct catalog access through `api` fails inside an operation run, so a
//! run can never bypass its scope.
//!
//! Export lookup is semver-aware in wasmtime, so components built against an
//! earlier 1.x release keep working when this host binds a later, additive one.

use super::*;

pub(super) mod host_unified {
    // A host-only world that combines every export of the package, so one
    // binding covers components of every released world.
    wasmtime::component::bindgen!({
        path: "wit-host",
        inline: "
            package attricat:host-bindings;
            world host {
                include attricat:host/attricat-extension@1.9.0;
                include attricat:host/webhook-extension@1.9.0;
                include attricat:host/command-extension@1.9.0;
            }
        ",
        world: "attricat:host-bindings/host",
        with: {
            "attricat:host/artifacts.input-artifact": crate::extension_runtime::InputArtifactStream,
            "attricat:host/artifacts.output-artifact": crate::extension_runtime::OutputArtifactStream,
        },
        imports: { default: async },
        exports: { default: async },
    });
}

use host_unified::exports::attricat::host::{
    command_handler as v11_command_handler, commands as v13_commands,
    deferrable_operations as v11_operations, event_handler as v11_event_handler,
    handler as v10_handler, operations as v10_operations, webhook_receiver as v12_webhook_receiver,
};

const RUN_ONLY_ERROR: &str = "this interface is available only during an operation run";
const RUN_ATTRICAT_ERROR: &str =
    "operation runs access catalog data through their run-scoped interfaces";
/// The run-only `api.call` that attaches an input artifact to a record.
const FILES_ATTACH_OPERATION: &str = "files.attach.v1";
const RECEIVE_ERROR: &str = "this interface is not available while receiving a webhook";

pub(super) struct UnifiedState {
    host: HostState,
    operation: Option<OperationState>,
    _permit: super::InvocationPermit,
}

impl UnifiedState {
    fn run(&mut self) -> Result<&mut OperationState, String> {
        self.operation
            .as_mut()
            .ok_or_else(|| RUN_ONLY_ERROR.to_owned())
    }

    fn deny_in_run(&self) -> Result<(), String> {
        if self.operation.is_some() {
            Err(RUN_ATTRICAT_ERROR.into())
        } else {
            self.deny_in_receive()
        }
    }

    fn deny_in_receive(&self) -> Result<(), String> {
        if self.host.receiving_webhook {
            Err(RECEIVE_ERROR.into())
        } else {
            Ok(())
        }
    }
}

impl wit::api::Host for UnifiedState {
    async fn read(
        &mut self,
        request: wit::api::ReadRequest,
    ) -> Result<wit::api::ReadResponse, String> {
        self.deny_in_run()?;
        self.host.read(request).await
    }

    async fn write(
        &mut self,
        request: wit::api::WriteRequest,
    ) -> Result<wit::api::WriteResponse, String> {
        self.deny_in_run()?;
        self.host.write(request).await
    }

    async fn scoped_configuration_get(
        &mut self,
        scope: wit::api::ConfigurationScope,
    ) -> Result<Option<String>, String> {
        self.host.scoped_configuration_get(scope).await
    }

    async fn scoped_configuration_set(
        &mut self,
        request: wit::api::ScopedConfigurationUpdate,
    ) -> Result<(), String> {
        self.deny_in_receive()?;
        self.host.scoped_configuration_set(request).await
    }

    async fn call(&mut self, operation: String, request: String) -> Result<String, String> {
        if matches!(
            operation.as_str(),
            "attricat.read.v1" | "attricat.command.v1"
        ) {
            self.deny_in_run()?;
        }
        if operation == FILES_ATTACH_OPERATION {
            self.deny_in_receive()?;
            return self.run()?.files_attach(request).await;
        }
        if operation == "connector.scope.v1" {
            return match self.operation.as_mut() {
                Some(run) => run.connector_scope().await,
                None => Ok("null".into()),
            };
        }
        self.host.call(operation, request).await
    }

    async fn log(&mut self, level: String, message: String) -> Result<(), String> {
        self.host.log(level, message).await
    }
}

impl wit::selection::Host for UnifiedState {
    async fn describe(&mut self) -> Result<String, String> {
        <OperationState as wit::selection::Host>::describe(self.run()?).await
    }

    async fn page(&mut self, cursor: String, limit: u32) -> Result<String, String> {
        <OperationState as wit::selection::Host>::page(self.run()?, cursor, limit).await
    }
}

impl wit::attricat_data::Host for UnifiedState {
    async fn read(&mut self, request: String) -> Result<String, String> {
        <OperationState as wit::attricat_data::Host>::read(self.run()?, request).await
    }

    async fn batch(&mut self, request: String) -> Result<String, String> {
        <OperationState as wit::attricat_data::Host>::batch(self.run()?, request).await
    }
}

impl wit::attricat::Host for UnifiedState {
    async fn schema(
        &mut self,
        blueprint_id: String,
        blueprint_version: u64,
        context_id: String,
    ) -> Result<String, String> {
        <OperationState as wit::attricat::Host>::schema(
            self.run()?,
            blueprint_id,
            blueprint_version,
            context_id,
        )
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
        <OperationState as wit::attricat::Host>::page(
            self.run()?,
            blueprint_id,
            blueprint_version,
            context_id,
            cursor,
            limit,
        )
        .await
    }

    async fn upsert_batch(&mut self, request: String) -> Result<(), String> {
        <OperationState as wit::attricat::Host>::upsert_batch(self.run()?, request).await
    }

    async fn page_v2(&mut self, request: String) -> Result<String, String> {
        <OperationState as wit::attricat::Host>::page_v2(self.run()?, request).await
    }

    async fn withdrawn(&mut self, cursor: String, limit: u32) -> Result<String, String> {
        <OperationState as wit::attricat::Host>::withdrawn(self.run()?, cursor, limit).await
    }
}

impl wit::transfer::Host for UnifiedState {
    async fn fetch_input(&mut self, request: String) -> Result<String, String> {
        <OperationState as wit::transfer::Host>::fetch_input(self.run()?, request).await
    }

    async fn deliver_output(&mut self, request: String) -> Result<String, String> {
        <OperationState as wit::transfer::Host>::deliver_output(self.run()?, request).await
    }

    async fn fetch_input_v2(&mut self, request: String) -> Result<String, String> {
        <OperationState as wit::transfer::Host>::fetch_input_v2(self.run()?, request).await
    }

    async fn deliver_output_v2(&mut self, request: String) -> Result<String, String> {
        <OperationState as wit::transfer::Host>::deliver_output_v2(self.run()?, request).await
    }

    async fn open_record_file(&mut self, request: String) -> Result<String, String> {
        <OperationState as wit::transfer::Host>::open_record_file(self.run()?, request).await
    }

    async fn exchange_v1(&mut self, request: String) -> Result<String, String> {
        <OperationState as wit::transfer::Host>::exchange_v1(self.run()?, request).await
    }
}

impl wit::clock::Host for UnifiedState {
    async fn now(&mut self) -> wit::clock::Instant {
        let elapsed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default();
        wit::clock::Instant {
            seconds: elapsed.as_secs(),
            nanoseconds: elapsed.subsec_nanos(),
        }
    }
}

impl wit::viewer::Host for UnifiedState {
    async fn locale(&mut self) -> Option<wit::viewer::ViewerLocale> {
        self.host
            .viewer
            .as_ref()
            .map(|viewer| wit::viewer::ViewerLocale {
                language: viewer.language.clone(),
                format_locale: viewer.format_locale.clone(),
                time_zone: viewer.time_zone.clone(),
            })
    }
}

impl wit::deployment::Host for UnifiedState {
    async fn web_url(&mut self) -> Option<String> {
        super::deployment::web_url().map(str::to_owned)
    }
}

impl wit::blueprint_records::Host for UnifiedState {
    async fn describe(&mut self) -> Result<String, String> {
        <OperationState as wit::blueprint_records::Host>::describe(self.run()?).await
    }

    async fn resolve(&mut self, request: String) -> Result<String, String> {
        <OperationState as wit::blueprint_records::Host>::resolve(self.run()?, request).await
    }

    async fn page(&mut self, request: String) -> Result<String, String> {
        <OperationState as wit::blueprint_records::Host>::page(self.run()?, request).await
    }

    async fn write(&mut self, request: String) -> Result<String, String> {
        <OperationState as wit::blueprint_records::Host>::write(self.run()?, request).await
    }
}

// Types-only interfaces still get a (method-less) host trait.
impl wit::outcomes::Host for UnifiedState {}

impl wit::artifacts::Host for UnifiedState {
    async fn open_input(
        &mut self,
        artifact_id: String,
    ) -> Result<Resource<InputArtifactStream>, String> {
        self.run()?.artifacts_open_input(artifact_id).await
    }

    async fn describe_input(
        &mut self,
        handle: Resource<InputArtifactStream>,
    ) -> Result<wit::artifacts::InputMetadata, String> {
        self.run()?.artifacts_describe_input(handle).await
    }

    async fn read(
        &mut self,
        handle: Resource<InputArtifactStream>,
        max_bytes: u32,
    ) -> Result<Vec<u8>, String> {
        self.run()?.artifacts_read(handle, max_bytes).await
    }

    async fn create_output(
        &mut self,
        media_type: String,
    ) -> Result<Resource<OutputArtifactStream>, String> {
        self.run()?.artifacts_create_output(media_type).await
    }

    async fn write(
        &mut self,
        handle: Resource<OutputArtifactStream>,
        bytes: Vec<u8>,
    ) -> Result<(), String> {
        self.run()?.artifacts_write(handle, bytes).await
    }

    async fn complete(
        &mut self,
        handle: Resource<OutputArtifactStream>,
        checksum_sha256: String,
    ) -> Result<wit::artifacts::OutputMetadata, String> {
        self.run()?
            .artifacts_complete(handle, checksum_sha256)
            .await
    }

    async fn abort(&mut self, handle: Resource<OutputArtifactStream>) -> Result<(), String> {
        self.run()?.artifacts_abort(handle).await
    }

    async fn read_range(
        &mut self,
        handle: Resource<InputArtifactStream>,
        offset: u64,
        max_bytes: u32,
    ) -> Result<Vec<u8>, String> {
        self.run()?
            .artifacts_read_range(handle, offset, max_bytes)
            .await
    }

    async fn append_output(
        &mut self,
        name: String,
        media_type: String,
        batch_key: String,
        bytes: Vec<u8>,
    ) -> Result<(), String> {
        self.run()?
            .artifacts_append_output(name, media_type, batch_key, bytes)
            .await
    }

    async fn finalize_output(&mut self, name: String) -> Result<String, String> {
        self.run()?.artifacts_finalize_output(name).await
    }

    async fn publish_input(&mut self, artifact_id: String, name: String) -> Result<String, String> {
        self.run()?.artifacts_publish_input(artifact_id, name).await
    }
}

// Artifact resources can only be created through a run, so outside one there
// is never a handle to drop.
impl wit::artifacts::HostInputArtifact for UnifiedState {
    async fn drop(&mut self, handle: Resource<InputArtifactStream>) -> wasmtime::Result<()> {
        match self.operation.as_mut() {
            Some(run) => run.artifacts_drop_input(handle).await,
            None => Ok(()),
        }
    }
}

impl wit::artifacts::HostOutputArtifact for UnifiedState {
    async fn drop(&mut self, handle: Resource<OutputArtifactStream>) -> wasmtime::Result<()> {
        match self.operation.as_mut() {
            Some(run) => run.artifacts_drop_output(handle).await,
            None => Ok(()),
        }
    }
}

fn to_wit_event(event: &DomainEvent) -> wit::api::Event {
    wit::api::Event {
        id: event.id.to_string(),
        event_type: event.event_type.clone(),
        aggregate_kind: event.aggregate_kind.clone(),
        aggregate_id: event.aggregate_id.to_string(),
        correlation_id: event.correlation_id.to_string(),
        causation_id: event.causation_id.map(|id| id.to_string()),
        payload: event.payload.to_string(),
    }
}

impl ExtensionRuntime {
    /// Instantiates a unified component with every import linked. `hook` is
    /// the entry point the invocation calls; `operation` is present only for
    /// an operation-run batch; `lease_holder` names the invocation for the
    /// export leases it takes.
    async fn instantiate_unified(
        &self,
        installation: &ExtensionRuntimeInstallation,
        repository: AttricatRepository,
        hook: ExtensionHook,
        operation: Option<OperationState>,
        lease_holder: Option<String>,
    ) -> Result<
        (
            Store<UnifiedState>,
            wasmtime::component::InstancePre<UnifiedState>,
            wasmtime::component::Instance,
        ),
        ExtensionRuntimeError,
    > {
        // Taken before the component, whose first use compiles it.
        let permit = self.invocations.enter(repository.workspace_id()).await?;
        let component = self.component(installation).await?;
        let mut host = HostState::new(
            installation.clone(),
            repository,
            self.config.max_memory_bytes,
        );
        host.lease_holder = lease_holder;
        host.hook = hook;
        host.run_id = operation.as_ref().map(|operation| operation.run_id);
        let network_wait = host.network_wait.clone();
        let mut operation = operation;
        if let Some(operation) = &mut operation {
            operation.network_wait = network_wait.clone();
        }
        let state = UnifiedState {
            host,
            operation,
            _permit: permit,
        };
        let mut store = Store::new(&self.engine, state);
        store.limiter(|state| &mut state.host.limits);
        store.set_fuel(self.config.fuel).map_err(runtime_error)?;
        store
            .fuel_async_yield_interval(Some(FUEL_YIELD_INTERVAL))
            .map_err(runtime_error)?;
        limit_invocation_time(&mut store, self.config.invocation_timeout, network_wait);
        let pre = self.unified_instance_pre(installation, &component)?;
        let instance = pre
            .instantiate_async(&mut store)
            .await
            .map_err(runtime_error)?;
        Ok((store, pre, instance))
    }

    /// The release's unified component, linked and pre-instantiated once.
    fn unified_instance_pre(
        &self,
        installation: &ExtensionRuntimeInstallation,
        component: &Component,
    ) -> Result<wasmtime::component::InstancePre<UnifiedState>, ExtensionRuntimeError> {
        let release = (
            installation.installed_release_id,
            installation.dev_server_revision.clone(),
        );
        if let Some(pre) = self
            .unified_instances
            .lock()
            .expect("unified instance cache is not poisoned")
            .get(&release)
        {
            return Ok(pre.clone());
        }
        let pre = self
            .linker
            .instantiate_pre(component)
            .map_err(runtime_error)?;
        let mut instances = self
            .unified_instances
            .lock()
            .expect("unified instance cache is not poisoned");
        if instances.len() >= MAX_CACHED_COMPONENTS {
            instances.clear();
        }
        instances.insert(release, pre.clone());
        Ok(pre)
    }

    /// Loads the 1.1 export `load_v11` when the component has it, otherwise
    /// the 1.0 export `load_v10`.
    fn load_export<V11, V10>(
        store: &mut Store<UnifiedState>,
        pre: &wasmtime::component::InstancePre<UnifiedState>,
        instance: &wasmtime::component::Instance,
        load_v11: impl FnOnce(
            &wasmtime::component::InstancePre<UnifiedState>,
            &mut Store<UnifiedState>,
            &wasmtime::component::Instance,
        ) -> wasmtime::Result<V11>,
        load_v10: impl FnOnce(
            &wasmtime::component::InstancePre<UnifiedState>,
            &mut Store<UnifiedState>,
            &wasmtime::component::Instance,
        ) -> wasmtime::Result<V10>,
        missing: &str,
    ) -> Result<Export<V11, V10>, ExtensionRuntimeError> {
        if let Ok(export) = load_v11(pre, store, instance) {
            return Ok(Export::V11(export));
        }
        load_v10(pre, store, instance)
            .map(Export::V10)
            .map_err(|error| runtime_error(format!("component does not export {missing}: {error}")))
    }

    /// Invokes an event handler. `Ok` carries the handler's outcome; a 1.0
    /// handler's error, a trap, fuel or memory exhaustion and a timeout are
    /// all faults.
    pub(super) async fn invoke_event_handler(
        &self,
        installation: &ExtensionRuntimeInstallation,
        repository: AttricatRepository,
        handler: &ManifestEventHandler,
        event: &DomainEvent,
        delivery: &EventDeliveryAttempt,
    ) -> Result<Result<(), InvocationFailure>, ExtensionRuntimeError> {
        let (mut store, pre, instance) = self
            .instantiate_unified(
                installation,
                repository,
                ExtensionHook::Event,
                None,
                Some(super::handler_lease_holder(event.id, &handler.id)),
            )
            .await?;
        let export = Self::load_export(
            &mut store,
            &pre,
            &instance,
            |pre, store, instance| v11_event_handler::GuestIndices::new(pre)?.load(store, instance),
            |pre, store, instance| v10_handler::GuestIndices::new(pre)?.load(store, instance),
            "attricat:host/event-handler or attricat:host/handler",
        )?;
        let wit_event = to_wit_event(event);
        let probe = start_probe(&store, self.config.invocation_timeout);
        Ok(match export {
            Export::V11(guest) => {
                let delivery = v11_event_handler::Delivery {
                    sequence: delivery.sequence,
                    record_revision: delivery.record_revision,
                    attempt: delivery.attempt,
                    source_kind: event.source_kind.clone(),
                    source_name: event.source_name.clone(),
                };
                let called = guest
                    .call_handle_event(&mut store, &wit_event, &delivery)
                    .await;
                finish_probe(probe, &store, CallEnd::of(&called));
                match called {
                    Ok(Ok(())) => Ok(()),
                    Ok(Err(failure)) => Err(failure.into()),
                    Err(error) => Err(InvocationFailure::Fault(error.to_string())),
                }
            }
            Export::V10(guest) => {
                let called = guest.call_handle_event(&mut store, &wit_event).await;
                finish_probe(probe, &store, CallEnd::of(&called));
                match called {
                    Ok(Ok(())) => Ok(()),
                    Ok(Err(message)) => Err(InvocationFailure::Fault(format!(
                        "handler '{}' failed: {message}",
                        handler.id
                    ))),
                    Err(error) => Err(InvocationFailure::Fault(error.to_string())),
                }
            }
        })
    }

    /// Invokes a component command after its HTTP broker has resolved a
    /// locked enabled-release snapshot. `hook` names the feature the command
    /// serves in metrics. `viewer` is how the invoking person reads the app:
    /// a 1.3 `commands` export receives its language, and every component
    /// can read all of it through the 1.4 `viewer` import. A 1.3 rejection
    /// is [`ExtensionRuntimeError::CommandRejected`].
    #[allow(clippy::too_many_arguments)]
    pub async fn invoke_command(
        &self,
        installation: &ExtensionRuntimeInstallation,
        repository: AttricatRepository,
        hook: ExtensionHook,
        handler: &str,
        request: &str,
        viewer: &Viewer,
        max_response_bytes: u64,
    ) -> Result<String, ExtensionRuntimeError> {
        let (mut store, pre, instance) = self
            .instantiate_unified(installation, repository, hook, None, None)
            .await?;
        // Every command export can ask for its viewer through the import.
        store.data_mut().host.viewer = Some(viewer.clone());
        // A 1.3 component answers through `commands`, which can refuse with a
        // message for the person; older ones through their command export.
        if let Ok(guest) = v13_commands::GuestIndices::new(&pre)
            .and_then(|indices| indices.load(&mut store, &instance))
        {
            let probe = start_probe(&store, self.config.invocation_timeout);
            let called = guest
                .call_handle_command(
                    &mut store,
                    &v13_commands::CommandRequest {
                        handler: handler.to_owned(),
                        payload: request.to_owned(),
                        locale: viewer.language.clone(),
                    },
                )
                .await;
            finish_probe(probe, &store, CallEnd::of(&called));
            let response = called.map(|result| {
                result
                    .map(|response| response.payload)
                    .map_err(|failure| match failure {
                        v13_commands::CommandFailure::Rejected(rejection) => {
                            ExtensionRuntimeError::CommandRejected(super::CommandRejection::new(
                                &rejection.code,
                                &rejection.message,
                            ))
                        }
                        v13_commands::CommandFailure::Fault(error) => {
                            ExtensionRuntimeError::Runtime(error)
                        }
                    })
            });
            return match response {
                Ok(Ok(payload)) => bounded_command_response(payload, max_response_bytes),
                Ok(Err(error)) => Err(error),
                Err(error) => Err(runtime_error(error)),
            };
        }
        let export = Self::load_export(
            &mut store,
            &pre,
            &instance,
            |pre, store, instance| {
                v11_command_handler::GuestIndices::new(pre)?.load(store, instance)
            },
            |pre, store, instance| v10_handler::GuestIndices::new(pre)?.load(store, instance),
            "attricat:host/command-handler or attricat:host/handler",
        )?;
        let probe = start_probe(&store, self.config.invocation_timeout);
        let response = match export {
            Export::V11(guest) => guest
                .call_handle_command(
                    &mut store,
                    &v11_command_handler::CommandRequest {
                        handler: handler.to_owned(),
                        payload: request.to_owned(),
                    },
                )
                .await
                .map(|result| result.map(|response| response.payload)),
            Export::V10(guest) => guest
                .call_handle_command(
                    &mut store,
                    &v10_handler::CommandRequest {
                        handler: handler.to_owned(),
                        payload: request.to_owned(),
                    },
                )
                .await
                .map(|result| result.map(|response| response.payload)),
        };
        finish_probe(probe, &store, CallEnd::of(&response));
        match response {
            Ok(Ok(payload)) => bounded_command_response(payload, max_response_bytes),
            Ok(Err(error)) => Err(ExtensionRuntimeError::Runtime(error)),
            Err(error) => Err(runtime_error(error)),
        }
    }

    /// Executes one bounded operation batch through the 1.1
    /// `deferrable-operations` export when the component has it, otherwise
    /// through the 1.0 `operations` export. The component and its ABI come
    /// from the run's immutable release snapshot, so no current-installation
    /// lookup can substitute upgraded code. Returns whether the 1.1 export
    /// ran, because only its faults quarantine.
    pub(super) async fn invoke_operation_batch(
        &self,
        installation: &ExtensionRuntimeInstallation,
        repository: AttricatRepository,
        run: &ClaimedExtensionOperationRun,
        cancelling: bool,
    ) -> (bool, Result<BatchResult, BatchError>) {
        let operation = OperationState::new(
            installation.clone(),
            repository.clone(),
            self.object_store.clone(),
            run.id,
            &run.batch_key,
        );
        let (mut store, pre, instance) = match self
            .instantiate_unified(
                installation,
                repository,
                ExtensionHook::Operation,
                Some(operation),
                Some(super::run_lease_holder(run.id)),
            )
            .await
        {
            Ok(instance) => instance,
            Err(error) => return (false, Err(error.into())),
        };
        let export = match Self::load_export(
            &mut store,
            &pre,
            &instance,
            |pre, store, instance| v11_operations::GuestIndices::new(pre)?.load(store, instance),
            |pre, store, instance| v10_operations::GuestIndices::new(pre)?.load(store, instance),
            "attricat:host/deferrable-operations or attricat:host/operations",
        ) {
            Ok(export) => export,
            Err(error) => return (false, Err(error.into())),
        };
        // The batch's lifecycle calls are measured together, as one call.
        let probe = start_probe(&store, self.config.invocation_timeout);
        let mut trapped = None;
        let (deferrable, result) = match export {
            Export::V11(operations) => (
                true,
                run_operation_batch(&mut store, &operations, run, cancelling, &mut trapped).await,
            ),
            Export::V10(operations) => (
                false,
                run_operation_batch(&mut store, &operations, run, cancelling, &mut trapped).await,
            ),
        };
        let end = trapped.unwrap_or(if result.is_ok() {
            CallEnd::Completed
        } else {
            CallEnd::Failed
        });
        finish_probe(probe, &store, end);
        (deferrable, result)
    }
}

/// A command's response, unless it exceeds the host's or its declared limit.
fn bounded_command_response(
    payload: String,
    max_response_bytes: u64,
) -> Result<String, ExtensionRuntimeError> {
    if payload.len() <= MAX_HOST_JSON_BYTES && payload.len() <= max_response_bytes as usize {
        Ok(payload)
    } else {
        Err(runtime_error(
            "command response exceeds its declared byte limit",
        ))
    }
}

impl ExtensionRuntime {
    /// Calls the 1.2 `webhook-receiver` export with tighter fuel and time
    /// than other invocations. Every failure is the component's, answered by
    /// the caller with a 500; none quarantines.
    pub(super) async fn invoke_webhook(
        &self,
        installation: &ExtensionRuntimeInstallation,
        repository: AttricatRepository,
        request: super::WebhookRequest,
        fuel: u64,
        timeout: Duration,
    ) -> Result<super::WebhookOutcome, ExtensionRuntimeError> {
        let (mut store, pre, instance) = self
            .instantiate_unified(
                installation,
                repository,
                ExtensionHook::WebhookReceive,
                None,
                None,
            )
            .await?;
        store.data_mut().host.receiving_webhook = true;
        store.set_fuel(fuel).map_err(runtime_error)?;
        limit_invocation_time(&mut store, timeout, NetworkWait::default());
        let guest = v12_webhook_receiver::GuestIndices::new(&pre)
            .and_then(|indices| indices.load(&mut store, &instance))
            .map_err(|error| {
                runtime_error(format!(
                    "component does not export attricat:host/webhook-receiver: {error}"
                ))
            })?;
        let request = v12_webhook_receiver::WebhookRequest {
            webhook: request.webhook,
            endpoint: request.endpoint,
            method: request.method,
            query: request.query,
            headers: request
                .headers
                .into_iter()
                .map(|(name, value)| v12_webhook_receiver::WebhookHeader { name, value })
                .collect(),
            body: request.body,
        };
        let probe = start_probe(&store, timeout);
        let called = guest.call_receive(&mut store, &request).await;
        finish_probe(probe, &store, CallEnd::of(&called));
        let outcome = called
            .map_err(runtime_error)?
            .map_err(ExtensionRuntimeError::Runtime)?;
        Ok(super::WebhookOutcome {
            reply: super::WebhookReply {
                status: outcome.reply.status,
                headers: outcome
                    .reply
                    .headers
                    .into_iter()
                    .map(|header| (header.name, header.value))
                    .collect(),
                body: outcome.reply.body,
            },
            keep: outcome.keep.map(|kept| super::KeptPayload {
                payload: kept.payload,
                dedupe_key: kept.dedupe_key,
            }),
        })
    }
}

/// Starts measuring a call of the store's component, which may run for
/// `timeout`.
fn start_probe(store: &Store<UnifiedState>, timeout: Duration) -> ComponentProbe {
    let host = &store.data().host;
    ComponentProbe::start(
        &host.installation.extension_id,
        host.hook,
        store.get_fuel().unwrap_or_default(),
        timeout,
        host.network_wait.clone(),
    )
}

fn finish_probe(probe: ComponentProbe, store: &Store<UnifiedState>, end: CallEnd) {
    let limits = &store.data().host.limits;
    probe.finish(
        ComponentUsage {
            fuel_left: store.get_fuel().unwrap_or_default(),
            peak_memory_bytes: limits.memory_bytes_granted,
            memory_refused: limits.memory_refused,
        },
        end,
    );
}

/// The export a component provides: the 1.1 interface or its 1.0 predecessor.
enum Export<V11, V10> {
    V11(V11),
    V10(V10),
}

/// The unified world's linker; built once per runtime.
pub(super) fn linker(engine: &Engine) -> Result<Linker<UnifiedState>, ExtensionRuntimeError> {
    let mut linker = Linker::new(engine);
    host_unified::Host_::add_to_linker::<UnifiedState, HasSelf<UnifiedState>>(
        &mut linker,
        |state| state,
    )
    .map_err(runtime_error)?;
    Ok(linker)
}
