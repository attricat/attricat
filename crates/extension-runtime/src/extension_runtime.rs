//! Sandboxed execution of installed server extension components.
//!
//! Components get no WASI context, filesystem, environment, clocks, sockets, or
//! pre-opened descriptors. The only imports are the versioned WIT functions of
//! the `attricat:host` package in `wit-host`, which evolves additively. Every
//! call is checked against the immutable release manifest and invocation-time
//! grants.

use attricat_domain::states::ArtifactState;
use attricat_domain::states::HandlerAttemptStatus;
use std::{
    collections::{HashMap, HashSet, VecDeque},
    fs::{File, OpenOptions},
    io::Write,
    path::PathBuf,
    sync::{Arc, Mutex, OnceLock},
    time::{Duration, Instant},
};

use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use futures_util::StreamExt;
use metrics::{counter, histogram};
use reqwest::{Client, Method, redirect::Policy};
use url::Url;

use async_trait::async_trait;
use attricat_cache::{LocalRateLimiter, RateLimiter};
use attricat_extension_manifest::extensions::MAX_SERVER_COMPONENT_BYTES;
use attricat_repository::round_trips::measure;
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use thiserror::Error;
use tokio::sync::{OwnedSemaphorePermit, Semaphore, watch};
use uuid::Uuid;
use wasmtime::{
    Engine, Store,
    component::{Component, HasSelf, Linker, Resource, ResourceTable},
};

use crate::{
    attricat_service::AttricatMutationService,
    constants::DEFAULT_LIST_PAGE_SIZE,
    domain_events::DomainEvent,
    extension_installer::{dev_artifact_key, installed_artifact_key},
    extensions::{
        ArtifactKind, EventHandler as ManifestEventHandler, MAX_EXTENSION_IDENTIFIER_BYTES,
    },
    model::{AppendAttributeValues, NewAttributeValue},
    repository::{
        AttricatRepository, ClaimedExtensionOperationRun, ClaimedTask, CoordinatorLeadership,
        DeliveryState, ExtensionAttricatBatch, ExtensionAttricatIntent,
        ExtensionAttricatPageRequest, ExtensionConfigurationScope, ExtensionOperationArtifact,
        ExtensionRuntimeInstallation, HandlerAttemptOutcome, MAX_EXTENSION_ATTRICAT_PAGE_SIZE,
        MAX_EXTENSION_BATCH_INTENTS, MAX_EXTENSION_LOOKUP_VALUE_BYTES, RejectionRecord,
        RepositoryError, SystemRepository, decode_search_cursor,
    },
    storage::{ObjectStore, ObjectStoreError, StoredObject},
    task_queue::TaskKind,
    task_worker::{TaskHandler, TaskHandlerError, TaskOutcome},
};
use attricat_workers::coordinator;

#[cfg(test)]
mod abi_evolution_tests;
mod compilation;
mod component_cache;
mod component_metrics;
pub mod connections;
mod connector_v2;
mod deployment;
mod egress;
mod event_handler;
mod export_host;
mod file_attach;
mod host_state;
mod interactive;
mod network_v2;
mod operation_batch;
mod operation_state;
mod operation_task;
mod outcomes;
mod transfer;
mod unified;
mod webhooks;
pub use compilation::{COMPILE_COMPONENT_COMMAND, ComponentCompiler, run_compile_command};
pub use component_metrics::{
    COMPONENT_DURATION_METRIC, COMPONENT_FUEL_BUCKETS, COMPONENT_FUEL_METRIC,
    COMPONENT_MEMORY_METRIC, COMPONENT_TERMINATIONS_METRIC, ExtensionHook,
};
use component_metrics::{CallEnd, ComponentProbe, ComponentUsage};
pub use deployment::use_web_url;

use unified::host_unified::attricat::host as wit;

use egress::*;
use event_handler::*;
pub use export_host::use_public_file_link_base;
use host_state::*;
pub use network_v2::forget_lowered_budget;
use operation_batch::{BatchError, BatchResult, run_operation_batch};
use operation_state::*;
use operation_task::*;
use outcomes::retry_backoff;
pub use outcomes::{CommandRejection, InvocationFailure, Rejection};
pub use webhooks::{
    KeptPayload, MAX_WEBHOOK_REPLY_BYTES, WEBHOOK_RATE_LIMIT, WEBHOOK_RATE_WINDOW,
    WEBHOOK_RECEIVE_TIMEOUT, WEBHOOK_ROUTE_PREFIX, WebhookOutcome, WebhookReply, WebhookRequest,
    allow_webhook_request, use_webhook_base_url, webhook_path, webhook_url,
};

/// Capability codes the host checks before it serves a call. The manifest's
/// `CAPABILITIES` lists every code an extension may declare.
const ATTRICAT_READ_CAPABILITY: &str = "attricat.read";
const ATTRICAT_WRITE_CAPABILITY: &str = "attricat.write";
const ANNOTATIONS_WRITE_CAPABILITY: &str = "attricat.annotations.write";
const ARTIFACTS_READ_CAPABILITY: &str = "artifacts.read";
const ARTIFACTS_WRITE_CAPABILITY: &str = "artifacts.write";
const CONFIGURATION_WRITE_CAPABILITY: &str = "configuration.write";
const CONNECTIONS_USE_CAPABILITY: &str = "connections.use";
const EXPORT_MAPPINGS_CAPABILITY: &str = "exports.mappings";
const NETWORK_REQUEST_CAPABILITY: &str = "network.request";

const MAX_HOST_MESSAGE_BYTES: usize = 16 * 1024;
/// Bounds JSON an extension sends the host: requests, stored values, results.
const MAX_HOST_JSON_BYTES: usize = 64 * 1024;
/// Bounds JSON the host answers an extension with, which can carry a whole
/// blueprint revision.
const MAX_HOST_RESPONSE_JSON_BYTES: usize = 1024 * 1024;
/// The largest `blueprint-records.write` request, for 50 rows with long texts.
const MAX_RECORD_WRITE_JSON_BYTES: usize = 1024 * 1024;
const MAX_CACHED_COMPONENTS: usize = 64;
const MAX_WRITE_VALUES: usize = 100;
/// Values one connector upsert row may write.
const MAX_CONNECTOR_UPSERT_VALUES: usize = 128;
/// Rows one connector catalog page may return; keeps results within the WIT
/// JSON bound even for wide blueprints.
const MAX_CONNECTOR_PAGE_LIMIT: u32 = 16;
/// Enough for a field-notes batch of 25 records, which took about 12 million
/// per record in the example extension. The invocation timeout is the bound on
/// a loop: fuel only ends one sooner.
const DEFAULT_FUEL: u64 = 1_000_000_000;
/// All of one invocation's linear memories together, whatever their number.
const DEFAULT_MAX_MEMORY_BYTES: usize = 32 * 1024 * 1024;
/// How often a running component gives its async worker back to other tasks,
/// in fuel. Without this, components that make no slow host call starve every
/// request sharing the runtime, including health checks.
const FUEL_YIELD_INTERVAL: u64 = 1_000_000;
/// Elements across all of one invocation's tables. Each costs memory the linear
/// memory limit does not see.
const MAX_TABLE_ELEMENTS: usize = 100_000;
const MAX_TABLES: usize = 64;
const MAX_MEMORIES: usize = 8;
const MAX_INSTANCES: usize = 32;
/// Invocations this process runs at once, which with the limits above bounds
/// what extensions can hold together against the documented 2 GiB.
const MAX_CONCURRENT_INVOCATIONS: usize = 16;
/// Half of the above, so one workspace's extensions cannot hold all of it.
pub const MAX_CONCURRENT_WORKSPACE_INVOCATIONS: usize = 8;
/// Compilations at once, each in a process with its own memory limit.
const MAX_CONCURRENT_COMPILATIONS: usize = 1;
/// How long a component that failed to compile stays failed. Each attempt can
/// hold the only compilation for its whole time limit.
const FAILED_COMPILATION_RETRY: Duration = Duration::from_secs(5 * 60);
/// Compiled code the cache keeps, which instances share.
const MAX_CACHED_COMPONENT_BYTES: usize = 256 * 1024 * 1024;
/// What one invocation may write to the process log.
const MAX_INVOCATION_LOG_BYTES: usize = 1024 * 1024;
/// Marks a handler attempt as begun. A process that dies during the attempt
/// leaves this behind, so a component that kills the process still spends its
/// attempts and ends up quarantined.
const INTERRUPTED_ATTEMPT_CODE: &str = "interrupted";
const DEFAULT_INVOCATION_TIMEOUT: Duration = Duration::from_secs(10);
/// The event consumer that feeds enabled extension event handlers.
const WASM_EVENT_CONSUMER: &str = "attricat.extensions.wasm";
/// How long a paused operation run waits before checking whether its pinned
/// release is authorized again.
const PAUSED_OPERATION_RECHECK_DELAY: chrono::TimeDelta = chrono::TimeDelta::seconds(30);
/// How many times in a row a run's batch may ask to wait with a typed retry
/// delay before further waits spend the run's failure budget.
const MAX_RETRY_DEFERRALS: i32 = 100;
/// How soon a batch replays after it rejected one record.
const RECORD_REJECTION_REPLAY_DELAY: chrono::TimeDelta = chrono::TimeDelta::seconds(1);
/// Headers a component may never set on an outbound request.
const RESERVED_REQUEST_HEADERS: [&str; 4] =
    ["host", "content-length", "connection", "transfer-encoding"];
/// Headers the host sets itself on bulk transfers, in addition to
/// [`RESERVED_REQUEST_HEADERS`].
const RESERVED_TRANSFER_HEADERS: [&str; 3] = ["range", "if-match", "idempotency-key"];
const MAX_REQUEST_HEADER_VALUE_BYTES: usize = 8192;
const MAX_IDEMPOTENCY_KEY_BYTES: usize = 512;
const MAX_SECRET_HEADER_PREFIX_BYTES: usize = 512;
const MAX_TRANSFER_SECRET_HEADERS: usize = 4;
const MAX_TRANSFER_KEY_BYTES: usize = 128;
/// The largest byte range one transfer fetch may request.
const MAX_TRANSFER_RANGE_BYTES: u32 = 16 * 1024 * 1024;
const MAX_ETAG_BYTES: usize = 256;
const MAX_MEDIA_TYPE_BYTES: usize = 255;
const EPOCH_TICK_INTERVAL: Duration = Duration::from_millis(10);
const NETWORK_RATE_WINDOW: Duration = Duration::from_secs(60);
const NETWORK_RATE_LIMIT: usize = 60;
/// The network request limiter: per process by default, shared by every
/// replica when the composition root installs a Redis-backed limiter.
static NETWORK_RATE_LIMITER: OnceLock<Arc<dyn RateLimiter>> = OnceLock::new();

/// Installs the process-wide network rate limiter. Call before the runtime
/// serves requests; later calls are ignored.
pub fn use_network_rate_limiter(limiter: Arc<dyn RateLimiter>) {
    let _ = NETWORK_RATE_LIMITER.set(limiter);
}

/// Admits one network request of a release's extension.
async fn allow_network_request(release_id: Uuid, extension_id: &str) -> bool {
    NETWORK_RATE_LIMITER
        .get_or_init(|| Arc::new(LocalRateLimiter::default()))
        .allow(
            &format!("network:{release_id}:{extension_id}"),
            NETWORK_RATE_LIMIT as u32,
            NETWORK_RATE_WINDOW,
        )
        .await
}

#[derive(Clone, Debug)]
pub struct ExtensionRuntimeConfig {
    pub fuel: u64,
    pub max_memory_bytes: usize,
    pub invocation_timeout: Duration,
    pub compiler: ComponentCompiler,
}

impl Default for ExtensionRuntimeConfig {
    fn default() -> Self {
        Self {
            fuel: DEFAULT_FUEL,
            max_memory_bytes: DEFAULT_MAX_MEMORY_BYTES,
            invocation_timeout: DEFAULT_INVOCATION_TIMEOUT,
            compiler: ComponentCompiler::default(),
        }
    }
}

#[derive(Debug, Error)]
pub enum ExtensionRuntimeError {
    #[error("extension artifact storage failed: {0}")]
    Storage(#[from] ObjectStoreError),
    #[error("extension runtime failed: {0}")]
    Runtime(String),
    #[error("extension host operation denied: {0}")]
    Denied(String),
    /// A 1.3 command refused the request, with a message for its user.
    #[error("extension command rejected the request: {}", .0.code)]
    CommandRejected(CommandRejection),
}

/// How the person a client command serves reads the app. A member is empty
/// when the host does not know it.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Viewer {
    /// The interface language, such as `pl` or `en-GB`.
    pub language: String,
    /// The BCP 47 locale whose conventions format numbers, such as `pl-PL`.
    pub format_locale: String,
    /// The IANA time zone instants are shown in, such as `Europe/Warsaw`.
    pub time_zone: String,
}

impl Viewer {
    /// A viewer of whom only the language is known.
    pub fn speaking(language: &str) -> Self {
        Self {
            language: language.to_owned(),
            ..Self::default()
        }
    }
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
struct ComponentCacheKey {
    installed_release_id: Uuid,
    artifact_id: String,
    /// The development build this key's component was compiled from.
    dev_revision: Option<String>,
}

/// An installed release and the development build replacing its component.
type UnifiedInstanceKey = (Uuid, Option<String>);
type UnifiedInstancePre = wasmtime::component::InstancePre<unified::UnifiedState>;

#[derive(Default)]
struct ComponentCache {
    components: HashMap<ComponentCacheKey, Arc<Component>>,
    lru: VecDeque<ComponentCacheKey>,
    /// When a component last failed to compile.
    failed: HashMap<ComponentCacheKey, Instant>,
    /// Compilations in progress, so concurrent misses share one compile.
    compiling: HashMap<ComponentCacheKey, Arc<tokio::sync::OnceCell<Arc<Component>>>>,
}

/// Limits invocations at once, for the process and for each workspace.
#[derive(Clone)]
struct InvocationGate {
    process: Arc<Semaphore>,
    workspaces: Arc<Mutex<HashMap<Uuid, Arc<Semaphore>>>>,
}

/// Held for as long as an invocation's store exists.
struct InvocationPermit {
    _workspace: OwnedSemaphorePermit,
    _process: OwnedSemaphorePermit,
}

/// What one invocation may hold. Unlike [`wasmtime::StoreLimits`], whose memory
/// limit applies to each linear memory, this counts them together.
#[derive(Clone)]
struct InvocationLimits {
    memory_bytes_left: usize,
    table_elements_left: usize,
    /// Linear memory granted so far. Memories never shrink, so this is the
    /// invocation's peak.
    memory_bytes_granted: usize,
    /// Whether a growth was refused for exceeding the memory limit.
    memory_refused: bool,
}

/// Advances the engine's epoch on a thread of its own. Invocations run on the API's
/// async workers and enough of them can occupy every worker, so a ticker among them
/// would stop just when it is needed.
struct ExtensionEpochTicker {
    // Dropping this ends the thread.
    _shutdown: std::sync::mpsc::Sender<()>,
}

#[derive(Clone)]
pub struct ExtensionRuntime {
    object_store: Arc<dyn ObjectStore>,
    config: ExtensionRuntimeConfig,
    engine: Arc<Engine>,
    _epoch_ticker: Arc<ExtensionEpochTicker>,
    components: Arc<Mutex<ComponentCache>>,
    invocations: InvocationGate,
    compilations: Arc<Semaphore>,
    /// Linking host functions depends only on the engine and the world, so
    /// it is done once per runtime, not per invocation.
    linker: Arc<Linker<unified::UnifiedState>>,
    /// Pre-instantiated unified components by installed release and development
    /// build; linking and type-checking imports is done once for each.
    unified_instances: Arc<Mutex<HashMap<UnifiedInstanceKey, UnifiedInstancePre>>>,
}

impl ExtensionRuntime {
    pub fn new(
        object_store: Arc<dyn ObjectStore>,
        config: ExtensionRuntimeConfig,
    ) -> Result<Self, ExtensionRuntimeError> {
        let engine = compilation::engine()?;
        let linker = Arc::new(unified::linker(&engine)?);
        let engine = Arc::new(engine);
        let epoch_ticker = ExtensionEpochTicker::start(engine.clone())?;
        Ok(Self {
            object_store,
            config,
            engine,
            _epoch_ticker: Arc::new(epoch_ticker),
            components: Arc::new(Mutex::new(ComponentCache::default())),
            linker,
            invocations: InvocationGate::new(),
            compilations: Arc::new(Semaphore::new(MAX_CONCURRENT_COMPILATIONS)),
            unified_instances: Arc::new(Mutex::new(HashMap::new())),
        })
    }

    async fn component(
        &self,
        installation: &ExtensionRuntimeInstallation,
    ) -> Result<Arc<Component>, ExtensionRuntimeError> {
        let artifact = installation
            .manifest
            .artifacts
            .iter()
            .find(|artifact| artifact.kind == ArtifactKind::ServerWasm)
            .ok_or_else(|| {
                ExtensionRuntimeError::Runtime("release has no server_wasm artifact".into())
            })?;
        let key = ComponentCacheKey {
            installed_release_id: installation.installed_release_id,
            artifact_id: artifact.id.clone(),
            dev_revision: installation.dev_server_revision.clone(),
        };
        let object_key = match &installation.dev_server_revision {
            Some(revision) => dev_artifact_key(installation.installed_release_id, revision),
            None => installed_artifact_key(installation.installed_release_id, &artifact.id),
        };
        self.cached_component(&installation.extension_id, key, || async {
            Ok(self.object_store.get(&object_key).await?.bytes)
        })
        .await
    }

    /// Returns the compiled component for `key`, a component of `extension`,
    /// compiling the bytes from `load` on a miss. Concurrent misses share one
    /// compilation.
    async fn cached_component<Load, Loading, Bytes>(
        &self,
        extension: &str,
        key: ComponentCacheKey,
        load: Load,
    ) -> Result<Arc<Component>, ExtensionRuntimeError>
    where
        Load: FnOnce() -> Loading,
        Loading: std::future::Future<Output = Result<Bytes, ExtensionRuntimeError>>,
        Bytes: AsRef<[u8]> + Send + 'static,
    {
        let compiling = {
            let mut cache = self
                .components
                .lock()
                .expect("component cache is not poisoned");
            if let Some(component) = cache.get(&key) {
                counter!(
                    "attricat_extension_component_cache_total",
                    "extension" => extension.to_owned(),
                    "outcome" => "hit"
                )
                .increment(1);
                return Ok(component);
            }
            if cache.failed_recently(&key) {
                return Err(ExtensionRuntimeError::Runtime(
                    "component failed to compile recently".into(),
                ));
            }
            cache.compiling.entry(key.clone()).or_default().clone()
        };
        let compiled = compiling
            .get_or_try_init(|| async {
                let permit = self
                    .compilations
                    .clone()
                    .acquire_owned()
                    .await
                    .map_err(|_| {
                        ExtensionRuntimeError::Runtime("compilation gate closed".into())
                    })?;
                // A compilation abandoned by its request may have just finished.
                if let Some(component) = self
                    .components
                    .lock()
                    .expect("component cache is not poisoned")
                    .get(&key)
                {
                    return Ok(component);
                }
                let bytes = load().await?;
                if bytes.as_ref().len() > MAX_SERVER_COMPONENT_BYTES {
                    return Err(ExtensionRuntimeError::Runtime(format!(
                        "component is larger than {MAX_SERVER_COMPONENT_BYTES} bytes"
                    )));
                }
                // A task of its own, holding the permit: if the request goes away
                // the compilation still runs to the end and is kept, rather than
                // leaving it running unseen while another one starts.
                let runtime = self.clone();
                let key = key.clone();
                let extension = extension.to_owned();
                tokio::spawn(async move {
                    let _permit = permit;
                    let component = compilation::compile(
                        &runtime.config.compiler,
                        runtime.engine.clone(),
                        bytes,
                    )
                    .await;
                    match component {
                        Ok(component) => {
                            counter!(
                                "attricat_extension_component_cache_total",
                                "extension" => extension,
                                "outcome" => "miss"
                            )
                            .increment(1);
                            Ok(runtime.remember_component(key, Arc::new(component)))
                        }
                        Err(error) => {
                            runtime
                                .components
                                .lock()
                                .expect("component cache is not poisoned")
                                .failed
                                .insert(key, Instant::now());
                            Err(error)
                        }
                    }
                })
                .await
                .map_err(|error| {
                    ExtensionRuntimeError::Runtime(format!("component compilation failed: {error}"))
                })?
            })
            .await
            .cloned();
        let mut cache = self
            .components
            .lock()
            .expect("component cache is not poisoned");
        // A failed compile leaves the cell empty; dropping it lets a later
        // call retry. Only the caller's own cell is removed.
        if cache
            .compiling
            .get(&key)
            .is_some_and(|cell| Arc::ptr_eq(cell, &compiling))
        {
            cache.compiling.remove(&key);
        }
        compiled
    }

    fn remember_component(
        &self,
        key: ComponentCacheKey,
        component: Arc<Component>,
    ) -> Arc<Component> {
        let (component, evicted) = self
            .components
            .lock()
            .expect("component cache is not poisoned")
            .insert(key, component);
        // Linked instances keep their component's code alive.
        if evicted {
            self.unified_instances
                .lock()
                .expect("unified instance cache is not poisoned")
                .clear();
        }
        component
    }
}

/// Quarantines an installation after a component fault. A concurrent
/// invocation may have quarantined it first; that is not an error.
async fn quarantine_after_fault(
    repository: &AttricatRepository,
    extension_id: &str,
) -> Result<(), RepositoryError> {
    match repository
        .quarantine_extension(extension_id, "runtime_failure")
        .await
    {
        Ok(_) | Err(RepositoryError::InvalidExtensionTransition(_)) => Ok(()),
        Err(error) => Err(error),
    }
}

/// What a 1.1 handler learns about the delivery it handles.
#[derive(Clone, Copy, Debug)]
pub(crate) struct EventDeliveryAttempt {
    pub sequence: i64,
    pub record_revision: Option<i64>,
    pub attempt: u32,
}

/// The most attempts of one handler for one event before its retries are
/// exhausted and the delivery is recorded as failed.
const MAX_HANDLER_ATTEMPTS: i32 = 10;

fn operation_task_error(error: impl ToString) -> TaskHandlerError {
    TaskHandlerError {
        code: "operation",
        message: error.to_string(),
    }
}

/// Keeps the whole error chain: the outermost context of a trap says only that
/// a component failed, and the reason, such as running out of fuel, is below it.
fn runtime_error(error: impl std::fmt::Display) -> ExtensionRuntimeError {
    ExtensionRuntimeError::Runtime(format!("{error:#}"))
}

/// A temporary file removed when this is dropped, including when a lost lease or
/// shutdown drops the future using it. Each can hold up to a large artifact.
struct TempFile(PathBuf);

impl Drop for TempFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Time an invocation has spent waiting on outbound requests. A stalled destination
/// says nothing about the component: the request times out by its own rule and the
/// component decides what to do, so that wait doesn't count against its deadline.
#[derive(Clone, Default)]
struct NetworkWait(Arc<std::sync::atomic::AtomicU64>);

impl NetworkWait {
    async fn around<F: std::future::Future>(&self, request: F) -> F::Output {
        let started = Instant::now();
        let output = request.await;
        self.0.fetch_add(
            u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
            std::sync::atomic::Ordering::Relaxed,
        );
        output
    }

    fn total(&self) -> Duration {
        Duration::from_millis(self.0.load(std::sync::atomic::Ordering::Relaxed))
    }
}

/// Ends the invocation after `timeout` and otherwise hands its worker back at every
/// epoch tick. Fuel can't do this alone, because the host's copying of a guest's
/// strings costs almost none: without this, a few guests looping on host calls hold
/// every worker and the API stops answering.
fn limit_invocation_time<T: 'static>(
    store: &mut Store<T>,
    timeout: Duration,
    network_wait: NetworkWait,
) {
    const TICKS_BETWEEN_YIELDS: u64 = 1;
    let deadline = Instant::now() + timeout;
    store.epoch_deadline_callback(move |_| {
        if Instant::now() >= deadline + network_wait.total() {
            return Err(wasmtime::Trap::Interrupt.into());
        }
        Ok(wasmtime::UpdateDeadline::Yield(TICKS_BETWEEN_YIELDS))
    });
    store.set_epoch_deadline(TICKS_BETWEEN_YIELDS);
}

const MAX_ARTIFACT_CHUNK_BYTES: usize = 64 * 1024;
/// The largest part of an input one `read-range` answers.
const MAX_ARTIFACT_RANGE_BYTES: usize = 4 * 1024 * 1024;
/// Chunks one batch may append to an output.
const MAX_OUTPUT_CHUNKS_PER_BATCH: u32 = 64;
/// Sets a batch's key apart from the number of a further chunk of that batch.
const OUTPUT_CHUNK_SEPARATOR: char = '/';

pub struct InputArtifactStream {
    artifact: ExtensionOperationArtifact,
    offset: i64,
}

pub struct OutputArtifactStream {
    artifact: ExtensionOperationArtifact,
    path: PathBuf,
    hasher: Sha256,
}

/// A run that ends without finishing its artifact, by timing out for example,
/// must not leave the file behind: `/tmp` is usually a memory-backed tmpfs.
impl Drop for OutputArtifactStream {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

struct OperationState {
    installation: ExtensionRuntimeInstallation,
    repository: AttricatRepository,
    object_store: Arc<dyn ObjectStore>,
    run_id: Uuid,
    batch_key: String,
    artifacts: ResourceTable,
    /// The run's scope, loaded on first use.
    run_facts: Arc<tokio::sync::OnceCell<transfer::RunFacts>>,
    network_wait: NetworkWait,
    /// Records this invocation already found linked from its run selection,
    /// so reading one again does not repeat the walk.
    linked_records: HashSet<Uuid>,
}

#[derive(Clone)]
struct HostState {
    installation: ExtensionRuntimeInstallation,
    repository: AttricatRepository,
    limits: InvocationLimits,
    log_bytes_left: usize,
    /// The invocation that holds the export leases it takes, so its own
    /// rejection of a record settles the revision it leased.
    lease_holder: Option<String>,
    /// The operation run of a batch invocation, whose scope bounds the
    /// records it may reach.
    run_id: Option<Uuid>,
    /// The run's scope, loaded on first use.
    run_facts: Arc<tokio::sync::OnceCell<transfer::RunFacts>>,
    network_wait: NetworkWait,
    /// Set while the component answers a webhook request, which reaches only
    /// read operations.
    receiving_webhook: bool,
    /// The person a client command serves, read through the `viewer` import.
    viewer: Option<Viewer>,
    /// The entry point the host called, for metrics. The host state an
    /// operation run's own interfaces build is always a run's.
    hook: ExtensionHook,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EventEmit {
    contract_id: String,
    aggregate_kind: String,
    aggregate_id: String,
    payload: Value,
}

/// The answer to a single-record read.
#[derive(serde::Serialize)]
struct RecordRead {
    record: crate::model::Record,
    blueprint: crate::model::BlueprintWithAttributes,
    direct_values: Vec<crate::model::AttributeValue>,
    resolved_values: Option<crate::model::ResolvedRecordPreviewResponse>,
}

#[derive(Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
enum AttricatReadRequest {
    Page {
        blueprint_id: String,
        blueprint_version: i64,
        context_id: Option<String>,
        publication_context_id: Option<String>,
        cursor: Option<String>,
        limit: u32,
    },
    Changes {
        blueprint_id: String,
        blueprint_version: i64,
        cursor: Option<String>,
        limit: u32,
    },
    Lookup {
        blueprint_id: String,
        blueprint_version: i64,
        attribute_id: String,
        value: String,
    },
    /// One record, as the typed `api.read` returns it, for operation runs,
    /// which cannot call `api.read`. With a context, its values resolved
    /// through the fallback chain too.
    Record {
        record_id: String,
        context_id: Option<String>,
    },
    /// The latest published revision of a blueprint with its attributes, or
    /// `null`, so configuration can name a blueprint by code.
    Blueprint { code: String },
    /// A context by code, or `null`.
    Context { code: String },
    /// A record's movement history after a sequence, as
    /// `GET /records/{id}/movements` returns it.
    Movements {
        record_id: String,
        after: Option<i64>,
        limit: u32,
    },
    /// The live records whose named relationship fields link to a record,
    /// such as an order's lines, as
    /// `POST /records/{id}/incoming-relationships` returns them.
    Incoming {
        record_id: String,
        relationships: Vec<crate::model::IncomingRelationshipSelector>,
        cursor: Option<String>,
        limit: u32,
    },
}

#[derive(Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
enum AttricatCommandRequest {
    Batch {
        batch: crate::repository::ExtensionAttricatBatch,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StorageGet {
    key: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StorageSet {
    key: String,
    value: Value,
    expected_revision: Option<i64>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StorageDelete {
    key: String,
    expected_revision: Option<i64>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StorageList {
    prefix: Option<String>,
    cursor: Option<String>,
    limit: Option<u32>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SecretGet {
    name: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SecretHeader {
    secret: String,
    header: String,
    #[serde(default)]
    prefix: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NetworkRequest {
    host_permission_id: String,
    method: String,
    url: String,
    #[serde(default)]
    headers: Option<HashMap<String, String>>,
    #[serde(default)]
    secret_headers: Option<Vec<SecretHeader>>,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    idempotency_key: Option<String>,
}

/// Shared-task executor for release-pinned checkpointed operations. The
/// checkpoint is committed under the task lease only after WASM returns; a
/// crash before that transaction repeats the batch, so operation components
/// must make each batch idempotent using the durable checkpoint.
pub struct ExtensionOperationTaskHandler {
    repository: SystemRepository,
    runtime: ExtensionRuntime,
}
/// Shared-task executor for enabled extension event handlers. A component can
/// finish before its task acknowledgement, so extensions remain at-least-once
/// and must stay idempotent.
pub struct WasmExtensionTaskHandler {
    repository: SystemRepository,
    runtime: ExtensionRuntime,
}

/// The result of delivering one event to its handlers.
#[derive(Default)]
struct EventDispatch {
    /// The earliest time a retrying or debouncing handler is due.
    resume_at: Option<chrono::DateTime<chrono::Utc>>,
    /// Whether any handler took the event, so outcomes may be stored.
    handled: bool,
}

/// How one handler's delivery ended.
enum HandlerStep {
    /// Invoked successfully just now.
    Completed,
    /// Already settled, rejected, retrying later, debouncing or superseded.
    Settled,
    /// The component faulted and its installation was quarantined.
    Faulted(Box<dyn std::error::Error + Send + Sync>),
}

/// How often the coordinator runs its operation storage, schedule and
/// connector sweeps per workspace.
const COORDINATOR_SWEEP_INTERVAL: Duration = Duration::from_secs(5);

/// What the coordinator remembers about one workspace between ticks.
#[derive(Default)]
struct CoordinatedWorkspace {
    /// The consumer row exists; it is never removed afterwards.
    registered: bool,
    last_sweep: Option<Instant>,
}

/// Intake is only a producer/coordinator. It registers at the high-water mark
/// and atomically creates delivery/task pairs for subsequently supported event
/// versions; execution is exclusively owned by `WasmExtensionTaskHandler`.
pub fn start_event_delivery_coordinator(
    repository: SystemRepository,
    object_store: Arc<dyn ObjectStore>,
    mut shutdown: watch::Receiver<()>,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut workspaces: HashMap<Uuid, CoordinatedWorkspace> = HashMap::new();
        // Only one replica runs intake and sweeps; the others stand by.
        let mut leadership = CoordinatorLeadership::new("extension_intake");
        loop {
            if !leadership.is_leader(&repository).await {
                tokio::select! {
                    _ = tokio::time::sleep(coordinator::STANDBY_POLL) => continue,
                    _ = shutdown.changed() => return,
                }
            }
            measure("worker:extension_coordinator", async {
                // One statement finds the workspaces with events to take in,
                // so idle workspaces cost nothing between sweeps. When the
                // question fails, every workspace takes its events in.
                let unread = repository
                    .workspaces_with_unread_events(WASM_EVENT_CONSUMER)
                    .await
                    .map_err(|error| {
                        tracing::error!(%error, "finding workspaces with unread extension events failed");
                    })
                    .ok();
                // Likewise for the periodic sweep.
                let with_operations = repository
                    .workspaces_with_extension_operations()
                    .await
                    .map_err(|error| {
                        tracing::error!(%error, "extension operation sweep failed");
                    })
                    .ok();
                for workspace_id in repository
                    .polled_workspace_ids()
                    .await
                    .map(|workspaces| workspaces.as_ref().clone())
                    .unwrap_or_default()
                {
                    let state = workspaces.entry(workspace_id).or_default();
                    let result = coordinate_workspace(
                        &repository,
                        &object_store,
                        workspace_id,
                        state,
                        Pending {
                            events: unread
                                .as_ref()
                                .is_none_or(|workspaces| workspaces.contains(&workspace_id)),
                            operations: with_operations
                                .as_ref()
                                .is_none_or(|workspaces| workspaces.contains(&workspace_id)),
                        },
                    )
                    .await;
                    if let Err(error) = result {
                        tracing::error!(%error, "extension event-delivery intake failed");
                    }
                }
            })
            .await;
            tokio::select! {
                _ = tokio::time::sleep(coordinator::IDLE_POLL) => {},
                _ = shutdown.changed() => return,
            }
        }
    })
}

const _: () = assert!(MAX_ARTIFACT_CHUNK_BYTES <= MAX_HOST_JSON_BYTES);

#[cfg(test)]
#[allow(clippy::items_after_test_module)]
mod tests {
    use wasmtime::ResourceLimiter as _;

    #[test]
    fn memory_is_limited_across_all_of_an_invocations_memories() {
        const MIB: usize = 1024 * 1024;
        let mut limits = super::InvocationLimits::new(32 * MIB, 0);
        assert!(limits.memory_growing(0, 20 * MIB, None).unwrap());
        assert!(!limits.memory_refused);
        // A second memory draws on the same budget, and shrinking gives none back.
        assert!(!limits.memory_growing(0, 20 * MIB, None).unwrap());
        assert!(limits.memory_refused);
        assert!(limits.memory_growing(0, 12 * MIB, None).unwrap());
        assert!(!limits.memory_growing(12 * MIB, 12 * MIB + 1, None).unwrap());
        // The peak is what was granted, across every memory.
        assert_eq!(limits.memory_bytes_granted, 32 * MIB);
    }

    #[test]
    fn table_elements_are_limited_across_all_of_an_invocations_tables() {
        let mut limits = super::InvocationLimits::new(0, super::MAX_TABLE_ELEMENTS);
        assert!(
            limits
                .table_growing(0, super::MAX_TABLE_ELEMENTS, None)
                .unwrap()
        );
        assert!(!limits.table_growing(0, 1, None).unwrap());
    }

    /// `(module (func (export "spin") (loop (br 0))))`
    const SPINNING_MODULE: &[u8] = &[
        0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00, // header
        0x01, 0x04, 0x01, 0x60, 0x00, 0x00, // type: () -> ()
        0x03, 0x02, 0x01, 0x00, // one function of that type
        0x07, 0x08, 0x01, 0x04, b's', b'p', b'i', b'n', 0x00, 0x00, // its export
        0x0a, 0x09, 0x01, 0x07, 0x00, 0x03, 0x40, 0x0c, 0x00, 0x0b, 0x0b, // its body
    ];

    #[tokio::test]
    async fn time_spent_on_outbound_requests_does_not_count_against_the_deadline() {
        use super::{
            Arc, Duration, ExtensionEpochTicker, Instant, NetworkWait, Store, compilation,
            limit_invocation_time,
        };
        const TIMEOUT: Duration = Duration::from_millis(100);
        const REQUEST: Duration = Duration::from_millis(400);
        let engine = Arc::new(compilation::engine().unwrap());
        let _ticker = ExtensionEpochTicker::start(engine.clone()).unwrap();
        let module = wasmtime::Module::new(&engine, SPINNING_MODULE).unwrap();
        let mut store = Store::new(&engine, ());
        store.set_fuel(u64::MAX).unwrap();
        let network_wait = NetworkWait::default();
        limit_invocation_time(&mut store, TIMEOUT, network_wait.clone());
        network_wait.around(tokio::time::sleep(REQUEST)).await;
        let instance = wasmtime::Instance::new_async(&mut store, &module, &[])
            .await
            .unwrap();
        let spin = instance
            .get_typed_func::<(), ()>(&mut store, "spin")
            .unwrap();
        let spinning = Instant::now();
        let error = spin.call_async(&mut store, ()).await.unwrap_err();
        // The guest still gets its whole allowance after the request returned.
        assert!(spinning.elapsed() >= TIMEOUT / 2);
        assert_eq!(
            error.downcast_ref::<wasmtime::Trap>(),
            Some(&wasmtime::Trap::Interrupt)
        );
    }

    /// One worker is the worst case: a guest that kept it would stop both the rest of
    /// the API and, were the ticker a task, its own timeout.
    #[tokio::test(flavor = "current_thread")]
    async fn a_spinning_guest_shares_its_worker_and_still_times_out() {
        use super::{
            Arc, Duration, ExtensionEpochTicker, Instant, NetworkWait, Store, compilation,
            limit_invocation_time,
        };
        const TIMEOUT: Duration = Duration::from_millis(200);
        let engine = Arc::new(compilation::engine().unwrap());
        let _ticker = ExtensionEpochTicker::start(engine.clone()).unwrap();
        let module = wasmtime::Module::new(&engine, SPINNING_MODULE).unwrap();
        let mut store = Store::new(&engine, ());
        store.set_fuel(u64::MAX).unwrap();
        limit_invocation_time(&mut store, TIMEOUT, NetworkWait::default());
        let instance = wasmtime::Instance::new_async(&mut store, &module, &[])
            .await
            .unwrap();
        let spin = instance
            .get_typed_func::<(), ()>(&mut store, "spin")
            .unwrap();

        let other_work = tokio::spawn(async {
            for _ in 0..10 {
                tokio::task::yield_now().await;
            }
            Instant::now()
        });
        let error = spin.call_async(&mut store, ()).await.unwrap_err();
        let finished = Instant::now();

        assert_eq!(
            error.downcast_ref::<wasmtime::Trap>(),
            Some(&wasmtime::Trap::Interrupt)
        );
        assert!(other_work.await.unwrap() < finished);
    }

    #[tokio::test]
    async fn one_workspace_cannot_take_every_invocation() {
        let gate = super::InvocationGate::new();
        let busy = uuid::Uuid::new_v4();
        let mut held = Vec::new();
        for _ in 0..super::MAX_CONCURRENT_WORKSPACE_INVOCATIONS {
            held.push(gate.enter(busy).await.unwrap());
        }
        let wait = std::time::Duration::from_millis(50);
        assert!(tokio::time::timeout(wait, gate.enter(busy)).await.is_err());
        assert!(
            tokio::time::timeout(wait, gate.enter(uuid::Uuid::new_v4()))
                .await
                .is_ok()
        );
        held.pop();
        assert!(tokio::time::timeout(wait, gate.enter(busy)).await.is_ok());
    }

    use sha2::{Digest, Sha256};
    use uuid::Uuid;

    use super::{
        MAX_ARTIFACT_CHUNK_BYTES, NETWORK_RATE_LIMIT, allow_network_request, output_batch_key,
        parse_bounded_json, require_operation_batch_key, to_configuration_scope, transfer_url,
        valid_secret_name, wit,
    };

    /// The smallest valid component: the component-model binary header.
    const EMPTY_COMPONENT: &[u8] = b"\0asm\x0d\x00\x01\x00";
    /// The extension the cached test components belong to.
    const TEST_EXTENSION: &str = "acme.cache";

    fn runtime() -> super::ExtensionRuntime {
        super::ExtensionRuntime::new(
            std::sync::Arc::new(crate::storage::FakeObjectStore::available()),
            super::ExtensionRuntimeConfig::default(),
        )
        .unwrap()
    }

    fn cache_key() -> super::ComponentCacheKey {
        super::ComponentCacheKey {
            installed_release_id: Uuid::new_v4(),
            artifact_id: "server".into(),
            dev_revision: None,
        }
    }

    #[tokio::test]
    async fn concurrent_component_misses_share_one_compilation() {
        let runtime = runtime();
        let key = cache_key();
        let loads = std::sync::atomic::AtomicUsize::new(0);
        let load = || async {
            loads.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            Ok(EMPTY_COMPONENT)
        };
        let (first, second) = tokio::join!(
            runtime.cached_component(TEST_EXTENSION, key.clone(), load),
            runtime.cached_component(TEST_EXTENSION, key.clone(), load),
        );
        assert!(std::sync::Arc::ptr_eq(&first.unwrap(), &second.unwrap()));
        assert_eq!(loads.load(std::sync::atomic::Ordering::SeqCst), 1);
        // Later calls are cache hits and leave no compilation behind.
        runtime
            .cached_component(TEST_EXTENSION, key, load)
            .await
            .unwrap();
        assert_eq!(loads.load(std::sync::atomic::Ordering::SeqCst), 1);
        assert!(runtime.components.lock().unwrap().compiling.is_empty());
    }

    #[tokio::test]
    async fn a_failed_component_compilation_is_retried_only_after_a_while() {
        let runtime = runtime();
        let key = cache_key();
        let invalid: &[u8] = b"not a component";
        assert!(
            runtime
                .cached_component(TEST_EXTENSION, key.clone(), || async { Ok(invalid) })
                .await
                .is_err()
        );
        assert!(runtime.components.lock().unwrap().compiling.is_empty());
        let error = runtime
            .cached_component(TEST_EXTENSION, key.clone(), || async {
                Ok(EMPTY_COMPONENT)
            })
            .await
            .err()
            .unwrap();
        assert!(error.to_string().contains("failed to compile recently"));
        runtime.components.lock().unwrap().failed.clear();
        runtime
            .cached_component(TEST_EXTENSION, key, || async { Ok(EMPTY_COMPONENT) })
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn a_component_that_could_not_be_read_is_retried_at_once() {
        let runtime = runtime();
        let key = cache_key();
        assert!(
            runtime
                .cached_component(TEST_EXTENSION, key.clone(), || async {
                    Err::<&[u8], _>(super::ExtensionRuntimeError::Runtime("store outage".into()))
                })
                .await
                .is_err()
        );
        runtime
            .cached_component(TEST_EXTENSION, key, || async { Ok(EMPTY_COMPONENT) })
            .await
            .unwrap();
    }

    #[test]
    fn bulk_transfer_denies_plaintext_urls_credentials_and_queries() {
        assert!(transfer_url("https://example.com/v1/data").is_ok());
        for url in [
            "http://example.com/v1/data",
            "https://user:pass@example.com/v1/",
            "https://example.com/v1/?secret=x",
            "https://example.com/v1/#fragment",
        ] {
            assert!(transfer_url(url).is_err());
        }
    }

    #[test]
    fn connector_batches_must_use_the_current_durable_key() {
        assert!(require_operation_batch_key("run:0", "run:0").is_ok());
        assert!(require_operation_batch_key("run:1", "run:0").is_err());
        assert!(require_operation_batch_key("other:0", "run:0").is_err());
        assert!(require_operation_batch_key("", "").is_err());
        assert_eq!(output_batch_key("run:0"), Ok("run:0"));
        assert_eq!(output_batch_key("run:0/63"), Ok("run:0"));
        for key in ["run:0/", "run:0/0", "run:0/64", "run:0/01", "run:0/1/2"] {
            assert!(output_batch_key(key).is_err(), "{key}");
        }
    }

    #[test]
    fn artifact_stream_contract_keeps_chunks_and_checksums_bounded() {
        assert_eq!(MAX_ARTIFACT_CHUNK_BYTES, 64 * 1024);
        assert_eq!(
            hex::encode(Sha256::digest(b"bounded output")),
            "d047501029296dac4c1be5e22f05ff7229244184357ac63424d75339009a77e3"
        );
    }

    #[tokio::test]
    async fn network_rate_limit_is_release_scoped_and_failed_calls_do_not_share_a_bucket() {
        let release = Uuid::new_v4();
        for _ in 0..NETWORK_RATE_LIMIT {
            assert!(allow_network_request(release, "acme.extension").await);
        }
        assert!(!allow_network_request(release, "acme.extension").await);
        assert!(allow_network_request(Uuid::new_v4(), "acme.extension").await);
        assert!(allow_network_request(release, "acme.other").await);
    }

    #[test]
    fn secret_names_are_bounded_stable_identifiers() {
        assert!(valid_secret_name("destination-token_1").is_ok());
        assert!(valid_secret_name("").is_err());
        assert!(valid_secret_name("contains space").is_err());
        assert!(valid_secret_name(&"x".repeat(129)).is_err());
    }

    #[test]
    fn typed_api_inputs_reject_oversized_json_and_invalid_scopes() {
        assert!(parse_bounded_json(&"x".repeat(65_537), "value").is_err());
        assert!(parse_bounded_json("{", "value").is_err());
        assert!(
            to_configuration_scope(wit::api::ConfigurationScope {
                kind: wit::api::ConfigurationScopeKind::Attribute,
                blueprint_id: "not-a-uuid".into(),
                blueprint_version: 1,
                attribute_id: Some("also-not-a-uuid".into()),
            })
            .is_err()
        );
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ConnectorUpsertBatch {
    blueprint_id: Uuid,
    blueprint_version: u64,
    context_id: Uuid,
    run_id: Uuid,
    batch_key: String,
    intents: Vec<ConnectorUpsertIntent>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ConnectorUpsertIntent {
    row: u64,
    business_key: String,
    key: String,
    values: HashMap<String, Value>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TransferFetch {
    host_permission_id: String,
    url: String,
    transfer_key: String,
    offset: u64,
    max_bytes: u32,
    #[serde(default)]
    etag: Option<String>,
    #[serde(default)]
    secret_headers: Vec<SecretHeader>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TransferDelivery {
    host_permission_id: String,
    url: String,
    method: String,
    artifact_id: Uuid,
    delivery_key: String,
    #[serde(default)]
    secret_headers: Vec<SecretHeader>,
}

/// Development-only egress overrides, so the broker can reach a local mock of
/// a marketplace: hostnames resolved to fixed (possibly private) addresses
/// and an extra trusted root certificate. Never configured in production;
/// the composition root installs it only with `ATTRICAT_DEVTOOLS`.
#[derive(Clone, Debug, Default)]
pub struct DevelopmentEgress {
    /// `(host pattern, address)`; a pattern is an exact host or `*.suffix`.
    pub resolve: Vec<(String, std::net::SocketAddr)>,
    /// PEM certificates trusted in addition to the system roots.
    pub extra_root_certificates_pem: Vec<u8>,
}

static DEVELOPMENT_EGRESS: OnceLock<DevelopmentEgress> = OnceLock::new();

/// PEM certificate authorities trusted for approved private destinations
/// (`EXTENSION_PRIVATE_EGRESS_CA_FILE`), never for public hosts.
static PRIVATE_EGRESS_ROOT_CERTIFICATES: OnceLock<Vec<reqwest::Certificate>> = OnceLock::new();

/// Installs the certificate authorities of private destinations, refusing
/// a bundle without a valid certificate. Call before the runtime serves
/// requests; later calls are ignored.
pub fn use_private_egress_certificates(pem: Vec<u8>) -> Result<(), String> {
    match reqwest::Certificate::from_pem_bundle(&pem) {
        Ok(certificates) if !certificates.is_empty() => {
            let _ = PRIVATE_EGRESS_ROOT_CERTIFICATES.set(certificates);
            Ok(())
        }
        _ => Err("expected a PEM bundle of one or more certificates".into()),
    }
}

/// Installs development egress overrides. Call before the runtime serves
/// requests; later calls are ignored.
pub fn use_development_egress(egress: DevelopmentEgress) {
    let _ = DEVELOPMENT_EGRESS.set(egress);
}
