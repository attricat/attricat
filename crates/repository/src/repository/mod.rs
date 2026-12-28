//! Workspace-scoped catalog persistence.
//!
//! # Lock order
//!
//! Transactions that write records take their locks in this order, skipping
//! any they do not need, so concurrent writers cannot deadlock:
//!
//! 1. Workflow execution only: the workflow lifecycle row, then the run row.
//! 2. The workspace relationship lock
//!    ([`AttricatRepository::lock_relationship_cardinality_writes`]), taken
//!    by every write that changes relationship values and by context
//!    reparenting.
//! 3. A legacy extension upsert's lookup lock, or a movement's target key
//!    lock (one per movement of the record being created).
//! 4. Record rows. A transaction that locks several takes them in ID order.
//!    A movement locks its target row, or creates the target, before it
//!    inserts its own record, so the target's counters and unique keys come
//!    before the movement record's (see `movements`). A client write of a
//!    status that applies movements locks the record, its lines and their
//!    existing targets together, in ID order, before the update seam locks
//!    the record (`pre_lock_movement_rows`).
//! 5. Extension annotation namespace locks, in sorted name order.
//!
//! Record writers take the workspace's record-writer advisory lock shared
//! right before their first record row lock (inside `lock_record`,
//! `lock_record_with_generations`, record insertion, batch pre-locking, bulk
//! publication and extension upsert lookups), and the per-family unique-key locks shared while they
//! validate, after their record rows. Record creation and migration lock
//! generated-value counters between the two, ordered by blueprint, attribute
//! code and period; a record batch locks all of its creates' counters before
//! its first operation. Blueprint publication takes the
//! workspace row (by advancing a generation) and then its family's key lock
//! exclusively. Context creation and reparenting take the workspace row
//! first, then (reparenting only) the relationship lock, then the
//! record-writer lock exclusively, which waits for that workspace's
//! in-flight record writers only, and then the family key locks
//! exclusively. Context deletion also takes the workspace row before the
//! context row. Solution-pack blueprint and context steps lock the
//! workspace row before their `attribute_contexts` share lock.
//!
//! The record seams (`create_record_in_transaction`,
//! `update_record_in_transaction`, `delete_record_in_transaction`) take the
//! locks they need themselves; re-taking a lock the transaction already
//! holds is a no-op, so a caller that pre-locks must only respect the order.

use std::{collections::HashSet, sync::Arc};

use crate::activity_metrics::{RecordMutation, RecordMutationTally};

use attricat_cache::{CacheKey, Policy};

use attricat_validation::is_valid_code;
use chrono::DateTime;
use serde_json::{Map, Value};
use sqlx::{PgPool, Postgres, Transaction};
use thiserror::Error;
use uuid::Uuid;

use crate::{
    blueprint_resolver::compile_definition,
    domain_events::{AffectedFactV1, EventSource, EventSourceKind, NewDomainEvent},
    model::{
        AppendAttributeValues, AttachReusableAttribute, Attribute, AttributeContext,
        AttributeValue, AttributeValueHistory, AttributeValueSelector, Blueprint,
        BlueprintRecordPublicationSummary, BlueprintWithAttributes, CreateBlueprint,
        CreateReusableAttribute, CreateReusableAttributeGroup, FormAttributeValue,
        IncomingRelationshipField, IncomingRelationshipItem, IncomingRelationshipSelector,
        IncomingRelationshipsPage, MigrateRecordRequest, MigrationIssue, MigrationIssueKind,
        NewAttributeValue, PublicationChannel, Record, RecordAuditChange, RecordHierarchyItem,
        RecordHierarchyResponse, RecordIdentity, RecordLabel, RecordMigrationPreview,
        RecordPreview, RecordPreviewPage, RecordPublicationStatus, RecordReusableAttribute,
        RelatedRecordPreview, RelationshipMutation, RelationshipTargets,
        RelationshipTreeFacetChildItem, RelationshipTreeFacetChildrenResponse,
        ResolvedRecordPreviewResponse, ReusableAttribute, ReusableAttributeGroup,
        UpdateReusableAttributeGroup,
    },
};
use attricat_domain::permissions::Permission;
use attricat_domain::value_type::ValueType;

/// Decodes a stored code read through a scalar or tuple query, where
/// `#[sqlx(try_from = "String")]` is not available.
pub(crate) fn stored_code<T>(code: String) -> Result<T, RepositoryError>
where
    T: TryFrom<String>,
    T::Error: std::error::Error + Send + Sync + 'static,
{
    T::try_from(code).map_err(|error| sqlx::Error::Decode(Box::new(error)).into())
}

mod account_erasure;
mod agent_settings;
mod agent_usage;
mod agents;
mod audit_events;
mod authorization;
mod avatars;
mod blueprint_connector_jobs;
mod blueprint_records;
pub use blueprint_records::{
    BlueprintRecordEffect, BlueprintRecordLookup, BlueprintRecordOutcome,
    BlueprintRecordPageRequest, BlueprintRecordWrite,
};
mod blueprint_migration_batches;
pub use blueprint_migration_batches::blueprint_migration_task_id;
pub use contexts::MAX_CONTEXT_MOVE_RECORDS;
mod blueprints;
pub(crate) use blueprints::{ATTRIBUTE_COLUMNS, LATEST_PUBLISHED_BY_CODE};
mod batch_memo;
mod bootstrap;
mod catalog_reset;
mod checks;
mod cli_logins;
mod contexts;
mod default_extensions;
mod default_from;
mod demo_workspaces;
mod path_values;
mod suffixes;
pub use default_from::accepted_attribute_value;
mod domain_events;
mod error;
mod error_codes;
mod extension_annotations;
mod extension_attricat_commands;
mod extension_attricat_data;
mod extension_connections;
mod extension_connector_pages;
mod extension_export_state;
mod extension_host_resources;
mod extension_interactive_operations;
mod extension_operation_artifacts;
mod extension_operation_http_transfer;
mod extension_operation_schedules;
mod extension_operation_staging;
mod extension_operations;
mod extension_registries;
mod extension_scoped_configuration;
mod extension_secrets;
mod extension_storage;
mod extension_webhooks;
mod extensions;
mod files;
mod generated_sequences;
mod generations;
mod health;
mod identity_providers;
mod label_paths;
mod leadership;
mod lexicon;
mod members;
mod migration_policy;
mod movements;
pub use movements::MAX_MOVEMENT_LEDGER_PAGE;
mod notifications;
mod oidc_sign_in;
mod operator_workspaces;
mod owned_records;
mod presentation_assets;
mod record_batches;
mod record_commands;
mod record_comments;
mod record_duplication;
mod record_imports;
mod workspace_deletion;
pub use owned_records::{MAX_INCLUDED_OWNED_RECORDS, MAX_OWNED_RECORD_DEPTH};
pub use record_duplication::MAX_OWNED_RECORD_COPIES;
mod record_migration;
mod record_projection;
mod record_publications;
mod record_search;
mod record_values;
mod referenced_locks;
mod references;
pub(crate) mod relationship_paths;
mod retention;
mod retention_holds;
mod reusable_attributes;
mod reverse_hops;
mod roles;
mod rules;
mod saved_views;
mod scope;
mod sealing;
mod search_page;
mod search_scope;
mod sessions;
pub use sessions::{DiscoveredWorkspace, NewPasswordSession, STALE_PASSWORD_CREDENTIAL};
mod sign_in_domains;
pub use sign_in_domains::{MAX_SIGN_IN_DOMAINS_PER_WORKSPACE, email_domain};
mod sign_in_tickets;
pub use sign_in_tickets::{
    AccountWorkspace, NewSignInTicket, SIGN_IN_TICKET, SignInTicket, TicketTwoStep, WorkspaceSwitch,
};
mod two_step;
pub use two_step::{
    RECOVERY_CODE_COUNT, TOTP_DIGITS, TOTP_PERIOD_SECONDS, TotpEnrolment, TwoStepMethod,
    TwoStepRequirement, TwoStepStatus, is_totp_code, totp_code_for, two_step_available,
    use_two_step_credential_key,
};
mod solution_packs;
mod status;
mod structural_constraints;
mod system_annotations;
mod system_tag_facets;
mod system_users;
mod tag_colors;
mod tasks;
mod teams;
mod tokens;
mod upload_intents;
mod usage;
mod users;
mod values;
mod workflow_actions;
mod workflow_runs;
mod workflows;
mod workspace_controls;
mod workspace_exports;
mod workspace_navigation;
mod write_context;

pub(crate) use attricat_validation::system_tags::{NEEDS_ATTENTION_SYSTEM_TAG, SAMPLE_SYSTEM_TAG};

/// Violations named in a summary message; the rest are omitted.
const MAX_SUMMARIZED_VIOLATIONS: usize = 5;

fn summarize_violations(violations: &[CheckViolation]) -> String {
    violations
        .iter()
        .take(MAX_SUMMARIZED_VIOLATIONS)
        .map(|violation| format!("{} ({})", violation.message, violation.code))
        .collect::<Vec<_>>()
        .join("; ")
}

pub use agent_settings::{
    AgentSettings, BulkEditPolicy, DEFAULT_BULK_EDIT_MAX_RECORDS, MAX_BULK_EDIT_MAX_RECORDS,
};
pub use agent_usage::{
    AGENT_BUDGET_WARNING_PERCENTS, AgentModelUsage, AgentUsagePurpose, AgentUsageReport,
    AgentUsageTotals, AgentUserUsage, MAX_AGENT_MONTHLY_TOKEN_BUDGET, ModelCallOutcome,
    ModelCallUsage, USAGE_MONTH_FORMAT, parse_usage_month, usage_month_of,
};
pub use catalog_reset::{
    CATALOG_RESET_AUDIT_KEY, CATALOG_RESET_TABLES, CATALOG_SETTINGS, CatalogResetHandling,
    CatalogResetSummary,
};
pub use checks::{
    CheckSource, CheckTransition, CheckViolation, MAX_REPORTED_VIOLATIONS, PublicationReadiness,
};
pub use cli_logins::{CliLoginRedemption, CliLoginRequest, NewCliLoginRequest, NewCliLoginToken};
pub use demo_workspaces::{
    SAMPLE_ACCOUNT_ROLES, WorkspaceSampleAccount, WorkspaceSampleLogins, sample_account_email,
};
pub use error_codes::{ErrorClass, ErrorCode, ErrorDescription};
pub use identity_providers::{
    IdentityProvider, IdentityProviderInput, IdentityProviderSignIn, SignInOptions,
    use_identity_provider_credential_key,
};
pub use lexicon::{LexiconEntry, LexiconImportMode, LexiconImportSummary};
pub use notifications::{
    MAX_NOTIFICATION_BODY_LENGTH, MAX_NOTIFICATION_TITLE_LENGTH, NOTIFICATION_PAGE_SIZE,
    NewNotification, Notification, NotificationCursor, NotificationSubject,
    NotificationSubjectKind, kinds as notification_kinds, notification_excerpt,
};
pub use oidc_sign_in::{NewOidcLoginRequest, NewOidcSession, OidcIntent, OidcLoginRequest};
pub use operator_workspaces::{
    NewOperatorWorkspace, OperatorWorkspace, OwnerInvitation, OwnerInvitationPolicy,
    is_login_identifier,
};
pub use record_comments::{COMMENT_PAGE_SIZE, RecordComment};
pub use record_imports::{CsvProblem, record_import_task_id};
pub use record_publications::MAX_BULK_PUBLISH_RECORDS;
pub use rules::{FindingSelection, MAX_BULK_ACKNOWLEDGE, RuleFindingFilter, RuleRunFilter};
pub use saved_views::SavedView;
pub use structural_constraints::UniqueKeyDuplicate;
pub use system_tag_facets::{DEFAULT_SYSTEM_TAG_FACET_LIMIT, MAX_SYSTEM_TAG_FACET_LIMIT};
pub use system_users::{SYSTEM_USER_DISPLAY_NAME, system_user_email};
pub use tag_colors::{DEFAULT_TAG_COLORS, MAX_TAG_COLORS, TagColors, TagColorsPatch};
pub use usage::{
    MeterUsage, USAGE_GRACE_OVERAGE_PERCENT, USAGE_GRACE_PERIOD, USAGE_WARNING_PERCENT,
    UsageLimits, UsageMeter, UsageState, WorkspaceUsage, count_file_variant_bytes,
};
pub use workspace_controls::{MAX_EXTENSION_ALLOWLIST_ENTRIES, WorkspaceControls};
pub(crate) use workspace_controls::{extension_allowlist_admits, workspace_admits_installation};
pub use workspace_deletion::{
    DeletionPlan, NOT_OBJECT_KEY_COLUMNS, OBJECT_KEY_SOURCES, ObjectKeys, RowStep,
    WORKSPACE_DELETION_OBJECT_BATCH, WORKSPACE_DELETION_ROW_BATCH, WorkspaceDeletion,
    WorkspaceDeletionError, WorkspaceDeletionLease,
};
pub use workspace_exports::{
    DEFAULT_WORKSPACE_EXPORT_RETENTION_DAYS, MAX_WORKSPACE_EXPORT_RETENTION_DAYS,
    WORKSPACE_EXPORT_EXPIRY_BATCH, WORKSPACE_EXPORT_FORMAT, WORKSPACE_EXPORT_FORMAT_VERSION,
    WORKSPACE_EXPORT_MEDIA_TYPE, WorkspaceExport, WorkspaceExportDownload, WorkspaceExportLimits,
    WorkspaceExportRun, workspace_export_task_id,
};

pub use account_erasure::{
    AccountErasureActor, ErasureWorkspace, SolelyOwnedWorkspace, erased_account_email,
};
pub use agents::{
    AgentRun, AgentRunEvent, AgentToolCall, ApprovalDecision, Conversation, ConversationMessage,
    ConversationScope, ProviderSnapshot,
};
pub use attricat_cache::QueryCache;
pub use attricat_domain::model::{FileMetadata, FileVariantMetadata};
pub use attricat_domain::navigation::MAX_EXPLORE_NAVIGATION_SECTION_CHARS;
pub use audit_events::{AuditEvent, AuditEventFilter, AuditEventPage};
pub use authorization::AuthorizationTargetKind;
pub(crate) use authorization::GrantCodes;
pub use avatars::{AVATAR_VARIANT_KIND, OwnAvatar};
pub use blueprint_connector_jobs::{
    BlueprintConnectorJob, ConnectorRunDetails, ConnectorRunMode, MAX_CONNECTOR_RECORD_FILTER,
};
pub use domain_events::{EventConsumer, EventDelivery, EventPublisher, FailedEventDelivery};
pub use error::{CodedResource, RepositoryError, StatusTransitionDenial};
pub use extension_annotations::{
    ExtensionAnnotationNamespace, ExtensionAnnotationPatch, ExtensionAnnotations,
    MAX_ANNOTATION_PATCH_OPERATIONS,
};
pub use extension_attricat_data::{
    ExtensionAttricatBatch, ExtensionAttricatChangePage, ExtensionAttricatIntent,
    ExtensionAttricatIntentOutcome, ExtensionAttricatIntentStatus, ExtensionAttricatPage,
    ExtensionAttricatPageRequest, MAX_EXTENSION_ATTRICAT_PAGE_SIZE, MAX_EXTENSION_BATCH_INTENTS,
    MAX_EXTENSION_LOOKUP_VALUE_BYTES,
};
pub use extension_connections::{
    ConnectionAccessToken, ConnectionCredentials, ConnectionRefresh, DEVICE_INTERVAL_SECONDS,
    DeviceAuthorization, ExtensionConnection, ExtensionConnectionPatch, IssuedTokens,
    MAX_CONNECTION_ERROR_CHARS, MAX_DEVICE_USER_CODE_CHARS, MAX_DEVICE_VERIFICATION_URI_CHARS,
    NewExtensionConnection, PUBLIC_FILE_LINK_GRANTS, use_extension_credential_key,
};
pub use extension_connector_pages::{
    ConnectorPageV2Request, MAX_EXPANDED_RELATIONSHIPS, MAX_WITHDRAWN_PAGE,
};
pub use extension_export_state::{
    ExportBegin, ExportConnectionLabel, ExportMapping, ExportMappingUpdate, ExportRetryJobError,
    ExportRetryOutcome, ExportRetryRequest, ExportRetrySelection, ExportStatusCount,
    HandlerAttempt, HandlerAttemptOutcome, HandlerFailure, HandlerFailureCursor, MAX_EXPORT_LEASE,
    MAX_EXPORT_MAPPING_PAGE, MAX_EXPORT_RETRY_RECORDS, MappingKey, RejectionRecord,
    record_ids_selection, sorted_record_ids, valid_connection_key,
};
pub use extension_interactive_operations::{
    INITIATOR_ACCESS_REVOKED, InteractiveRun, InteractiveRunArtifact, InteractiveRunFailure,
    InteractiveRunScope, InteractiveRunStatus, MAX_SEARCH_RUN_RECORDS, MAX_SELECTION_LINK_ANCHORS,
    OPERATION_OUTPUT_RETENTION_DAYS, SelectionLink, StartInteractiveOperation,
};
pub use extension_operation_artifacts::{ExtensionOperationArtifact, MAX_OPERATION_ARTIFACT_BYTES};
pub use extension_operation_http_transfer::{
    CompletedHttpInput, DeliveryState, ExchangeState, ExtensionHttpDelivery,
};
pub use extension_operation_schedules::{
    CreateExtensionOperationSchedule, ExtensionOperationSchedule,
};
pub use extension_operations::{
    ClaimedExtensionOperationRun, ExtensionOperationRun, ExtensionRunFailure,
    RUN_DIAGNOSTIC_CODE_FIELD, RUN_DIAGNOSTIC_MESSAGE_FIELD, RUN_REJECTED_ERROR_CODE,
    RunFailureState, StartExtensionOperation, run_diagnostic_parts,
};
pub use extension_registries::ExtensionRegistrySource;
pub use extension_scoped_configuration::ExtensionConfigurationScope;
pub use extension_secrets::{
    ExtensionSecret, MAX_EXTENSION_SECRET_NAME_BYTES, MAX_EXTENSION_SECRET_VALUE_BYTES,
    valid_extension_secret_name,
};
pub use extension_storage::{
    ExtensionStorageEntry, ExtensionStorageError, ExtensionStoragePage,
    MAX_EXTENSION_STORAGE_LIST_LIMIT,
};
pub use extension_webhooks::{
    ExtensionWebhookEndpoint, ExtensionWebhookReceipt, IssuedWebhookEndpoint, KeptWebhookPayload,
    MAX_WEBHOOK_DEDUPE_KEY_BYTES, MAX_WEBHOOK_ENDPOINTS, ResolvedWebhookEndpoint,
    WEBHOOK_RECEIPT_AGGREGATE, WEBHOOK_RECEIPT_RETENTION_DAYS, webhook_token_digest,
};
pub use extensions::{
    ClientExtensionContribution, ExportDestinationDescriptor, ExtensionGrant,
    ExtensionInstallation, ExtensionLifecycleRecord, ExtensionRuntimeInstallation, ExtensionState,
    GRANT_KIND_CAPABILITY, GRANT_KIND_HOST_PERMISSION, InstalledExtension, RecordActionTarget,
    destination_approved, extension_manifest_sha256, required_extension_grants,
};
pub use files::{
    FileObject, FilePolicy, FileScanFence, FileScanTarget, FileTextExtraction, FileTextOutcome,
    FileUploadResult, MalwareScanOutcome, NewUploadedFile, StagedUploadResult, UploadedFile,
};
pub use generations::WorkspaceGenerations;
pub use leadership::CoordinatorLeadership;
pub use members::{WorkspaceInvitation, WorkspaceMember};
pub use presentation_assets::{MAX_PRESENTATION_ASSET_PAGE_SIZE, PresentationAsset};
pub use record_search::{
    RecordMatching, RecordRelationshipFilter, RecordSearchFilter, RecordSearchScope,
    RecordSearchSort, RelationshipFacetHop, RelationshipFilterPath, RelationshipTargetGroups,
    ResolvedRecordFilters, ResolvedTextTerm, ResolvedTreeFacet, ReverseHop, SEARCH_FILTER_EQ_ANY,
    SearchContext, decode_search_cursor,
};
pub use retention::RetentionDays;
pub use retention_holds::FileRetentionHold;
pub use reverse_hops::IncomingRelationshipBlueprint;
pub use roles::{PermissionInfo, WorkspaceGrantTarget, WorkspaceRole};
pub use rules::{ClaimedRuleRun, RuleCandidateResult};
pub use search_page::{
    MAX_LOADED_FILTER_MATCHES, MAX_SYSTEM_TAG_FILTERS, SEARCH_TOTAL_COUNT_CAP, SearchPageRequest,
    SearchPhase,
};
pub use search_scope::{
    MAX_SEARCH_FILTERS, SearchScope, SearchScopeError, SearchScopeRequest, table_linked_paths,
    table_relationship_targets, table_suffix_paths, table_value_paths,
};
pub use solution_packs::SolutionPackCheckResult;
pub use solution_packs::{
    CreateSolutionPackPlanRequest, CurrentSolutionPackApplication, NewSolutionPackInstallPack,
    PlannedExtensionInstall, SolutionPackApplication, SolutionPackApplicationSummary,
    SolutionPackCheckRun, SolutionPackCheckRunSummary, SolutionPackInstall,
    SolutionPackInstallLock, SolutionPackInstallPack, SolutionPackInstallRun, SolutionPackPlan,
    SolutionPackPlanSource, SolutionPackUndoBlocker, SolutionPackUndoBlockerKind,
    SolutionPackUndoPack, SolutionPackUndoPreview, SolutionPackUndoRecords,
    SolutionPackUndoResource,
};
pub use status::{
    ApprovalCause, RECORD_CONTROL_PAGE_SIZE, RecordApproval, StatusTransitionAccess,
    TransitionOperation, UnlockRecordStatus,
};
pub use tasks::{
    BackgroundProcessingStatus, ClaimedTask, TaskError, TaskLease, TaskSummary,
    bounded_task_error_message,
};
pub use teams::{
    DirectoryTeam, DirectoryUser, DirectoryUserProfile, DirectoryUserTeam, Team, WorkspaceDirectory,
};
pub use tokens::{AuthenticatedToken, MAX_TOKEN_LABEL_CHARS, PersonalApiToken};
pub use upload_intents::AbandonedUpload;
pub use users::{UserAccount, UserPreferencesChange};
pub use workflow_runs::{CAUSAL_DEPTH_METADATA_KEY, MAX_WORKFLOW_CAUSAL_DEPTH};
pub use workflow_runs::{ClaimedWorkflowRun, WorkflowActionResult, WorkflowRunTarget};
pub use workflow_runs::{WorkflowRun, WorkflowRunSummary};
pub use workspace_navigation::{
    ConfiguredExploreNavigation, ExploreNavigationEntry, ExploreNavigationItem,
};

#[derive(Clone)]
/// The stable catalog persistence facade. Feature modules add inherent methods
/// here so HTTP handlers and other callers do not depend on storage internals.
pub struct AttricatRepository<S = WorkspaceScope> {
    pub(crate) pool: PgPool,
    workspace_id: S,
    audit_context: Option<AuditContext>,
    event_context: Option<EventCommandContext>,
    task_fence: Option<TaskFence>,
    extension_id: Option<String>,
    /// The signed-in principal whose current access bounds an interactive
    /// extension run. It is rechecked at each host call; selection membership
    /// is never treated as permission.
    authorization_actor: Option<AuthorizationActor>,
    /// Whether that principal's run may create records: a blueprint-scoped
    /// run, whose intents were already confined to its blueprint revision.
    actor_may_create_records: bool,
    /// The status attribute an owner or administrator is unlocking: this
    /// write may leave its locking status for any option, outside the
    /// declared transitions. Set only by `unlock_record_status`.
    status_unlock: Option<String>,
    /// The operation a status change made through this repository belongs
    /// to. Set only by history restoration and blueprint migration.
    transition_operation: TransitionOperation,
    /// Shared by every repository derived from the same composition root.
    pub(crate) cache: QueryCache,
    /// The workspace's generations as read by this request's authentication.
    /// Generation-keyed caches are consulted only when this is known.
    generations: Option<WorkspaceGenerations>,
    /// Record mutations staged by the write in progress, counted once its
    /// transaction commits. Set by [`Self::tracking_record_mutations`].
    staged_record_mutations: Option<Arc<RecordMutationTally>>,
    /// What the operations of the record batch in progress share. Set by
    /// [`Self::with_batch_memo`].
    batch_memo: Option<Arc<batch_memo::BatchMemo>>,
    /// A duplicate is creating copies of a record and the records that are
    /// part of it together, so the owner copy's status does not lock the
    /// owned copies being created under it. Set by
    /// [`Self::copying_owned_records`].
    copying_owned_records: bool,
    /// A malware scanner checks new uploads: they wait as
    /// [`FileStatus::Scanning`](attricat_domain::states::FileStatus::Scanning)
    /// until the file worker finds them clean. Set by the composition root
    /// with [`Self::with_upload_scanning`] and kept by derived repositories.
    upload_scanning: bool,
    /// Records this write creates still count toward the workspace's record
    /// limit but are not refused by it: they are a side effect of editing,
    /// which a limit never blocks. Set by [`Self::editing_past_usage_limits`].
    editing_past_usage_limits: bool,
}

/// A user, and optionally the personal API token, that initiated an
/// interactive extension run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AuthorizationActor {
    pub user_id: Uuid,
    pub token_id: Option<Uuid>,
}

/// Workspace data methods exist only on this scope; it cannot be absent.
#[derive(Clone, Copy)]
pub struct WorkspaceScope(Uuid);

/// Authentication, bootstrap and queue coordination have no implicit tenant.
#[derive(Clone, Copy)]
pub struct SystemScope;

/// A process-level repository has no implicit workspace and cannot read
/// workspace data until explicitly scoped.
///
/// ```compile_fail
/// # use attricat_repository::repository::AttricatRepository;
/// # async fn example(pool: sqlx::PgPool) {
/// AttricatRepository::system(pool).list_contexts().await;
/// # }
/// ```
pub type SystemRepository = AttricatRepository<SystemScope>;

mod scope_sealed {
    pub trait Sealed {}
}
impl scope_sealed::Sealed for WorkspaceScope {}
impl scope_sealed::Sealed for SystemScope {}

pub trait RepositoryScope: scope_sealed::Sealed + Clone + Send + Sync {
    #[doc(hidden)]
    fn audit_workspace(&self) -> Option<Uuid>;
}
impl RepositoryScope for WorkspaceScope {
    fn audit_workspace(&self) -> Option<Uuid> {
        Some(self.0)
    }
}
impl RepositoryScope for SystemScope {
    fn audit_workspace(&self) -> Option<Uuid> {
        None
    }
}

#[derive(Clone)]
pub struct TaskFence {
    pub task_id: Uuid,
    pub lease_owner: String,
    pub lease_token: Uuid,
}

#[derive(Clone)]
pub struct EventCommandContext {
    pub correlation_id: Uuid,
    pub causation_id: Uuid,
    pub handler_name: String,
    pub initiating_actor_user_id: Option<Uuid>,
    pub initiating_actor_token_id: Option<Uuid>,
    pub workflow_causal_depth: usize,
    pub workflow_root_trigger_event_id: Uuid,
}

/// Server-derived request metadata written with the same transaction as a
/// successful mutation. Requests denied before a repository mutation are not
/// audited.
#[derive(Clone)]
pub struct AuditContext {
    pub actor_user_id: Option<Uuid>,
    pub actor_token_id: Option<Uuid>,
    pub request_id: Uuid,
    pub correlation_id: Uuid,
    pub action: String,
    pub authorization_scope: Value,
    pub target: Value,
    pub metadata: Value,
    pub agent: Option<AgentAuditAttribution>,
}

#[derive(Clone)]
pub struct AuditEventChange {
    pub record_id: Uuid,
    pub attribute_id: Uuid,
    pub attribute_code: String,
    pub context_id: Option<Uuid>,
    pub context_code: Option<String>,
    pub relationship_target_record_id: Option<Uuid>,
    pub change_kind: &'static str,
    pub before_value: Option<Value>,
    pub after_value: Option<Value>,
    /// Set when core supplied the value; see
    /// [`attricat_events::FACT_ORIGIN_DEFAULT_FROM`].
    pub origin: Option<&'static str>,
}

/// Durable executor and approval provenance for an agent mutation. This is
/// stored in normalized audit columns, not reconstructed from metadata.
#[derive(Clone)]
pub struct AgentAuditAttribution {
    pub run_id: Uuid,
    pub conversation_id: Uuid,
    pub tool_call_id: Uuid,
    pub tool_name: String,
    pub approval_decision: Option<String>,
    pub approved_by_user_id: Option<Uuid>,
}

pub(super) async fn lock_workspace_resource_code(
    transaction: &mut Transaction<'_, Postgres>,
    workspace_id: Uuid,
    code: &str,
) -> Result<(), RepositoryError> {
    let lock_key = format!("{workspace_id}:{code}");
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(lock_key)
        .execute(&mut **transaction)
        .await?;
    Ok(())
}

pub(super) async fn workspace_resource_code_matches(
    transaction: &mut Transaction<'_, Postgres>,
    workspace_id: Uuid,
    code: &str,
) -> Result<Vec<(String, Uuid)>, RepositoryError> {
    Ok(sqlx::query_as::<_, (String, Uuid)>(
        "SELECT 'blueprint'::text,id FROM blueprints WHERE workspace_id=$1 AND code=$2 UNION ALL SELECT 'context'::text,id FROM attribute_contexts WHERE workspace_id=$1 AND code=$2",
    )
    .bind(workspace_id)
    .bind(code)
    .fetch_all(&mut **transaction)
    .await?)
}

impl AttricatRepository {
    #[cfg(test)]
    const DEFAULT_WORKSPACE_ID: Uuid = Uuid::from_u128(0x00000000000040008000000000000002);

    /// The workspace this repository is scoped to.
    pub fn workspace_id(&self) -> Uuid {
        self.workspace_id.0
    }

    /// Creates a repository that is scoped to a workspace at construction.
    /// Request handlers and task handlers should use this constructor (or a
    /// scope derived with [`Self::for_workspace`]).
    pub fn new(pool: PgPool, workspace_id: Uuid) -> Self {
        AttricatRepository::system(pool).for_workspace(workspace_id)
    }

    /// Creates the deliberately unscoped session/maintenance repository.
    ///
    /// This is reserved for bootstrap, authentication/session lookup, and task
    /// queue claiming. It must not be placed in a request extension or passed
    /// to a task handler that accesses workspace-owned data.
    pub fn system(pool: PgPool) -> SystemRepository {
        AttricatRepository {
            pool,
            workspace_id: SystemScope,
            audit_context: None,
            event_context: None,
            task_fence: None,
            extension_id: None,
            authorization_actor: None,
            actor_may_create_records: false,
            status_unlock: None,
            transition_operation: TransitionOperation::Edit,
            cache: QueryCache::default(),
            generations: None,
            staged_record_mutations: None,
            batch_memo: None,
            copying_owned_records: false,
            upload_scanning: false,
            editing_past_usage_limits: false,
        }
    }

    pub fn for_event_handler(
        &self,
        event: &crate::domain_events::DomainEvent,
        handler_name: &str,
    ) -> Self {
        let initiating_actor_user_id =
            event_metadata_uuid(event, INITIATING_ACTOR_USER_ID_METADATA_KEY);
        let initiating_actor_token_id =
            event_metadata_uuid(event, INITIATING_ACTOR_TOKEN_ID_METADATA_KEY);
        let mut repository = self.clone();
        repository.event_context = Some(EventCommandContext {
            correlation_id: event.correlation_id,
            causation_id: event.id,
            handler_name: handler_name.to_owned(),
            initiating_actor_user_id,
            initiating_actor_token_id,
            workflow_causal_depth: event
                .metadata
                .get(workflow_runs::CAUSAL_DEPTH_METADATA_KEY)
                .and_then(Value::as_u64)
                .filter(|depth| *depth <= workflow_runs::MAX_WORKFLOW_CAUSAL_DEPTH as u64)
                .unwrap_or(0) as usize,
            workflow_root_trigger_event_id: event
                .metadata
                .get(workflow_runs::ROOT_TRIGGER_EVENT_METADATA_KEY)
                .and_then(Value::as_str)
                .and_then(|id| id.parse().ok())
                .unwrap_or(event.id),
        });
        // Background mutations must retain audit evidence even though there is
        // no HTTP request audit middleware. The original initiating actor is
        // recovered from the durable event envelope, never supplied by a worker.
        if repository.audit_context.is_none() {
            repository.audit_context = Some(AuditContext {
                actor_user_id: initiating_actor_user_id,
                actor_token_id: initiating_actor_token_id,
                request_id: Uuid::new_v4(),
                correlation_id: event.correlation_id,
                action: format!("{}.execute", handler_name),
                authorization_scope: serde_json::json!({"worker": handler_name}),
                target: serde_json::json!({"trigger_event_id": event.id}),
                metadata: serde_json::json!({"trigger_event_id": event.id, "causation_id": event.id, "worker_source": handler_name}),
                agent: None,
            });
        }
        // What this handler writes belongs to the workflow chain that caused the
        // event, so a workflow and another handler that keep triggering each
        // other still reach the causal depth limit.
        if let Some(metadata) = repository
            .audit_context
            .as_mut()
            .and_then(|audit| audit.metadata.as_object_mut())
        {
            metadata.extend(workflow_chain_metadata(&event.metadata));
        }
        repository
    }

    /// Attaches the shared task lease to all extension-triggered mutations.
    /// Every commit re-checks this token in its own transaction, so a stale
    /// delivery cannot write catalog facts after a reclaim.
    pub fn for_event_delivery_task(
        &self,
        event: &crate::domain_events::DomainEvent,
        handler_name: &str,
        task: &ClaimedTask,
    ) -> Self {
        self.for_event_handler(event, handler_name).for_task(task)
    }

    /// Attaches a claimed task's lease to every subsequent write. Each commit
    /// re-checks the exact token in its own transaction, so a reclaimed
    /// execution (agent run, workflow action, rule checkpoint, extension
    /// operation, blueprint migration batch) cannot persist anything.
    pub fn for_task(&self, task: &ClaimedTask) -> Self {
        let mut repository = self.clone();
        repository.task_fence = Some(TaskFence {
            task_id: task.id,
            lease_owner: task.lease_owner.clone(),
            lease_token: task.lease_token,
        });
        repository
    }

    /// Adds immutable workflow run provenance to the worker audit/event context.
    pub fn for_workflow_run(
        &self,
        workflow_id: Uuid,
        revision: i64,
        run_id: Uuid,
        action_index: usize,
    ) -> Self {
        let mut repository = self.clone();
        if let Some(audit) = repository.audit_context.as_mut() {
            // Event sources include the immutable workflow UUID (`workflow:<id>`),
            // but audit action identifiers deliberately use the constrained,
            // stable operation name rather than a namespaced source identifier.
            audit.action = WORKFLOW_AUDIT_ACTION.to_owned();
            audit.metadata = serde_json::json!({
                "workflow_id": workflow_id,
                "workflow_revision": revision,
                "workflow_run_id": run_id,
                "trigger_event_id": repository.event_context.as_ref().map(|context| context.causation_id),
                "action_index": action_index,
                "workflow_causal_depth": repository.event_context.as_ref().map(|context| context.workflow_causal_depth + 1).unwrap_or(1),
                "workflow_root_trigger_event_id": repository.event_context.as_ref().map(|context| context.workflow_root_trigger_event_id),
            });
            audit.target = serde_json::json!({"workflow_id": workflow_id, "workflow_revision": revision, "run_id": run_id, "trigger_event_id": repository.event_context.as_ref().map(|context| context.causation_id), "action_index": action_index});
        }
        repository
    }

    /// Marks a mutation as extension-originated. Event-handler invocations
    /// retain their triggering correlation and causation; browser commands keep
    /// the authenticated request correlation and have no causation ID.
    pub fn for_extension(&self, extension_id: &str) -> Self {
        let mut repository = self.clone();
        repository.extension_id = Some(extension_id.to_owned());
        // Browser commands retain their authenticated request audit context.
        // Event deliveries have no browser request, so synthesize durable plugin
        // audit provenance before an extension can mutate catalog state.
        if repository.audit_context.is_none() {
            repository.audit_context = Some(AuditContext {
                actor_user_id: repository
                    .event_context
                    .as_ref()
                    .and_then(|context| context.initiating_actor_user_id),
                actor_token_id: repository
                    .event_context
                    .as_ref()
                    .and_then(|context| context.initiating_actor_token_id),
                request_id: Uuid::new_v4(),
                correlation_id: repository
                    .event_context
                    .as_ref()
                    .map(|context| context.correlation_id)
                    .unwrap_or_else(Uuid::new_v4),
                action: "attricat.extensions.attribute_values.write".to_owned(),
                authorization_scope: serde_json::json!({
                    "capability": "attricat.write",
                    "extension_id": extension_id,
                }),
                target: serde_json::json!({ "type": "extension", "id": extension_id }),
                metadata: serde_json::json!({ "extension_id": extension_id }),
                agent: None,
            });
        }
        // A handler already has worker audit provenance, but extension identity
        // is still required to attribute that handler's catalog mutations.
        if let Some(audit) = repository.audit_context.as_mut()
            && let Some(metadata) = audit.metadata.as_object_mut()
        {
            metadata.insert(
                "extension_id".to_owned(),
                Value::String(extension_id.to_owned()),
            );
        }
        repository
    }
}

/// Why a record's publications are reconciled when one of its mutations is
/// staged, and the reason recorded when that withdraws them.
const RECORD_CHANGED_REASON: &str = "record_changed";

/// The audit action of every workflow action's mutation.
pub(super) const WORKFLOW_AUDIT_ACTION: &str = "workflow.execute";

/// Event metadata keys naming the user, and the personal API token, whose
/// request started the chain of events a handler is reacting to.
pub(super) const INITIATING_ACTOR_USER_ID_METADATA_KEY: &str = "initiating_actor_user_id";
pub(super) const INITIATING_ACTOR_TOKEN_ID_METADATA_KEY: &str = "initiating_actor_token_id";

fn event_metadata_uuid(event: &crate::domain_events::DomainEvent, key: &str) -> Option<Uuid> {
    event.metadata.get(key)?.as_str()?.parse().ok()
}

/// The part of an event's metadata that places it in a chain of workflow runs.
fn workflow_chain_metadata(metadata: &Value) -> Map<String, Value> {
    [
        workflow_runs::CAUSAL_DEPTH_METADATA_KEY,
        workflow_runs::ROOT_TRIGGER_EVENT_METADATA_KEY,
    ]
    .into_iter()
    .filter_map(|key| Some((key.to_owned(), metadata.get(key)?.clone())))
    .collect()
}

fn event_metadata(audit: Option<&AuditContext>, is_worker: bool) -> Value {
    let mut metadata = Value::Object(Map::new());
    add_initiating_actor_metadata(&mut metadata, audit);
    if is_worker
        && let (Some(target), Some(source)) = (
            metadata.as_object_mut(),
            audit.map(|context| &context.metadata),
        )
        && let Some(source) = source.as_object()
    {
        target.extend(source.clone());
    }
    metadata
}

fn add_initiating_actor_metadata(metadata: &mut Value, audit: Option<&AuditContext>) {
    let Some(metadata) = metadata.as_object_mut() else {
        return;
    };
    if let Some(actor_user_id) = audit.and_then(|context| context.actor_user_id) {
        metadata.insert(
            INITIATING_ACTOR_USER_ID_METADATA_KEY.to_owned(),
            Value::String(actor_user_id.to_string()),
        );
    }
    if let Some(actor_token_id) = audit.and_then(|context| context.actor_token_id) {
        metadata.insert(
            INITIATING_ACTOR_TOKEN_ID_METADATA_KEY.to_owned(),
            Value::String(actor_token_id.to_string()),
        );
    }
}

/// Inserts audit events, and the changes each carries, with one statement
/// for the events and one for all their changes.
async fn insert_audit_events(
    transaction: &mut Transaction<'_, Postgres>,
    events: &[batch_memo::StagedAuditEvent],
) -> Result<(), RepositoryError> {
    if events.is_empty() {
        return Ok(());
    }
    let column = |field: fn(&batch_memo::StagedAuditEvent) -> Value| -> Vec<Value> {
        events.iter().map(field).collect()
    };
    sqlx::query(
        "INSERT INTO audit_events (id, workspace_id, actor_user_id, actor_token_id, request_id, correlation_id, action, authorization_scope, target, outcome, metadata, executor_type, agent_run_id, agent_conversation_id, agent_tool_call_id, agent_tool_name, approval_decision, approved_by_user_id) \
         SELECT e.id, e.workspace_id, e.actor_user_id, e.actor_token_id, e.request_id, e.correlation_id, e.action, e.authorization_scope, e.target, 'success', e.metadata, e.executor_type, e.agent_run_id, e.agent_conversation_id, e.agent_tool_call_id, e.agent_tool_name, e.approval_decision, e.approved_by_user_id \
         FROM UNNEST($1::uuid[], $2::uuid[], $3::uuid[], $4::uuid[], $5::uuid[], $6::uuid[], $7::text[], $8::jsonb[], $9::jsonb[], $10::jsonb[], $11::text[], $12::uuid[], $13::uuid[], $14::uuid[], $15::text[], $16::text[], $17::uuid[]) \
         WITH ORDINALITY AS e(id, workspace_id, actor_user_id, actor_token_id, request_id, correlation_id, action, authorization_scope, target, metadata, executor_type, agent_run_id, agent_conversation_id, agent_tool_call_id, agent_tool_name, approval_decision, approved_by_user_id, position) \
         ORDER BY e.position",
    )
    .bind(events.iter().map(|event| event.id).collect::<Vec<_>>())
    .bind(events.iter().map(|event| event.workspace_id).collect::<Vec<_>>())
    .bind(events.iter().map(|event| event.actor_user_id).collect::<Vec<_>>())
    .bind(events.iter().map(|event| event.actor_token_id).collect::<Vec<_>>())
    .bind(events.iter().map(|event| event.request_id).collect::<Vec<_>>())
    .bind(events.iter().map(|event| event.correlation_id).collect::<Vec<_>>())
    .bind(events.iter().map(|event| event.action.as_str()).collect::<Vec<_>>())
    .bind(column(|event| event.authorization_scope.clone()))
    .bind(column(|event| event.target.clone()))
    .bind(column(|event| event.metadata.clone()))
    .bind(events.iter().map(|event| event.executor_type).collect::<Vec<_>>())
    .bind(events.iter().map(|event| event.agent_run_id).collect::<Vec<_>>())
    .bind(events.iter().map(|event| event.agent_conversation_id).collect::<Vec<_>>())
    .bind(events.iter().map(|event| event.agent_tool_call_id).collect::<Vec<_>>())
    .bind(events.iter().map(|event| event.agent_tool_name.as_deref()).collect::<Vec<_>>())
    .bind(events.iter().map(|event| event.approval_decision.as_deref()).collect::<Vec<_>>())
    .bind(events.iter().map(|event| event.approved_by_user_id).collect::<Vec<_>>())
    .execute(&mut **transaction)
    .await?;
    let changes: Vec<(Uuid, Uuid, &AuditEventChange)> = events
        .iter()
        .flat_map(|event| {
            event
                .changes
                .iter()
                .map(|change| (event.id, event.workspace_id, change))
        })
        .collect();
    if changes.is_empty() {
        return Ok(());
    }
    sqlx::query("INSERT INTO audit_event_changes (id, audit_event_id, workspace_id, record_id, attribute_id, attribute_code, context_id, context_code, change_kind, before_value, after_value, origin) SELECT id, audit_event_id, workspace_id, record_id, attribute_id, attribute_code, context_id, context_code, change_kind, before_value, after_value, origin FROM UNNEST($1::uuid[], $2::uuid[], $3::uuid[], $4::uuid[], $5::uuid[], $6::text[], $7::uuid[], $8::text[], $9::text[], $10::jsonb[], $11::jsonb[], $12::text[]) AS change(id, audit_event_id, workspace_id, record_id, attribute_id, attribute_code, context_id, context_code, change_kind, before_value, after_value, origin)")
        .bind(changes.iter().map(|_| Uuid::new_v4()).collect::<Vec<_>>())
        .bind(changes.iter().map(|(event, ..)| *event).collect::<Vec<_>>())
        .bind(changes.iter().map(|(_, workspace, _)| *workspace).collect::<Vec<_>>())
        .bind(changes.iter().map(|(.., change)| change.record_id).collect::<Vec<_>>())
        .bind(changes.iter().map(|(.., change)| change.attribute_id).collect::<Vec<_>>())
        .bind(changes.iter().map(|(.., change)| change.attribute_code.as_str()).collect::<Vec<_>>())
        .bind(changes.iter().map(|(.., change)| change.context_id).collect::<Vec<_>>())
        .bind(changes.iter().map(|(.., change)| change.context_code.as_deref()).collect::<Vec<_>>())
        .bind(changes.iter().map(|(.., change)| change.change_kind).collect::<Vec<_>>())
        .bind(changes.iter().map(|(.., change)| change.before_value.clone()).collect::<Vec<_>>())
        .bind(changes.iter().map(|(.., change)| change.after_value.clone()).collect::<Vec<_>>())
        .bind(changes.iter().map(|(.., change)| change.origin).collect::<Vec<_>>())
        .execute(&mut **transaction)
        .await?;
    Ok(())
}

fn system_audit_context(action: &str, target: Value, metadata: Value) -> AuditContext {
    AuditContext {
        actor_user_id: None,
        actor_token_id: None,
        request_id: Uuid::new_v4(),
        correlation_id: Uuid::new_v4(),
        action: action.to_owned(),
        authorization_scope: serde_json::json!({"type": "workspace"}),
        target,
        metadata,
        agent: None,
    }
}

impl<S> AttricatRepository<S> {
    /// Uses `cache` for this repository and every repository derived from it.
    /// The composition root shares one cache across requests and workers.
    pub fn with_cache(mut self, cache: QueryCache) -> Self {
        self.cache = cache;
        self
    }

    pub fn cache(&self) -> &QueryCache {
        &self.cache
    }

    /// Holds every new upload of this repository, and of every repository
    /// derived from it, for a malware scan before it can be used.
    pub fn with_upload_scanning(mut self, enabled: bool) -> Self {
        self.upload_scanning = enabled;
        self
    }

    /// Whether new uploads wait for a malware scan.
    pub fn upload_scanning(&self) -> bool {
        self.upload_scanning
    }

    /// Records the workspace generations this request's authentication read.
    pub fn with_generations(mut self, generations: Option<WorkspaceGenerations>) -> Self {
        self.generations = generations;
        self
    }

    pub fn generations(&self) -> Option<WorkspaceGenerations> {
        self.generations
    }
}

impl AttricatRepository {
    pub fn with_audit_context(mut self, audit_context: AuditContext) -> Self {
        self.audit_context = Some(audit_context);
        self
    }

    /// Returns a copy that audits a domain-named workspace action. A request
    /// context keeps its actor and request identifiers; without one, the event
    /// is attributed to the system. `metadata` fields are merged over the
    /// request's metadata.
    pub(crate) fn with_workspace_audit_action(
        &self,
        action: &str,
        target: Value,
        metadata: Value,
    ) -> Self {
        let audit = match self.audit_context.clone() {
            Some(mut audit) => {
                audit.action = action.to_owned();
                audit.target = target;
                if let (Some(existing), Value::Object(fields)) =
                    (audit.metadata.as_object_mut(), metadata)
                {
                    existing.extend(fields);
                }
                audit
            }
            None => system_audit_context(action, target, metadata),
        };
        let mut repository = self.clone();
        repository.audit_context = Some(audit);
        repository
    }

    /// Returns a copy that audits as-is under a request context, or as the
    /// system with the given action when no request is attached.
    pub(crate) fn with_system_audit_fallback(
        &self,
        action: &str,
        target: Value,
        metadata: Value,
    ) -> Self {
        let mut repository = self.clone();
        if repository.audit_context.is_none() {
            repository.audit_context = Some(system_audit_context(action, target, metadata));
        }
        repository
    }

    /// Bounds subsequent user-initiated operations and related-record reads
    /// by this principal's current grants and personal-token permissions.
    pub fn with_authorization_actor(mut self, actor: AuthorizationActor) -> Self {
        self.authorization_actor = Some(actor);
        self
    }

    pub fn authorization_actor(&self) -> Option<AuthorizationActor> {
        self.authorization_actor
    }

    /// Whether `record_id` is in a set [`Self::actor_readable_record_ids`]
    /// returned; without an actor (`None`) every record is.
    pub(crate) fn actor_may_read(readable: &Option<HashSet<Uuid>>, record_id: &Uuid) -> bool {
        readable
            .as_ref()
            .is_none_or(|readable| readable.contains(record_id))
    }

    /// Filters related-record hydration without changing unrestricted system
    /// reads. The caller still authorizes the root record separately.
    pub(crate) async fn actor_readable_record_ids(
        &self,
        record_ids: &[Uuid],
    ) -> Result<Option<HashSet<Uuid>>, RepositoryError> {
        let Some(actor) = self.authorization_actor else {
            return Ok(None);
        };
        let mut connection = self.pool.acquire().await?;
        Self::principal_record_ids_on(
            &mut connection,
            actor,
            self.workspace_id.0,
            Permission::RecordsRead,
            record_ids,
        )
        .await
        .map(Some)
    }

    /// Rechecks the interactive actor's live membership, grant scope and token
    /// permission for every record; see [`Self::ensure_principal_may`].
    /// Repositories without an actor are governed by their caller's
    /// authorization and are not restricted here.
    pub(crate) async fn ensure_actor_may(
        &self,
        connection: &mut sqlx::PgConnection,
        permission: Permission,
        record_ids: &[Uuid],
    ) -> Result<(), RepositoryError> {
        let Some(actor) = self.authorization_actor else {
            return Ok(());
        };
        // A batch's principal keeps the access it was found to have, and one
        // with a workspace grant (which covers every record) is asked once.
        if let Some(memo) = self.batch_memo() {
            if memo.all_permitted(permission, record_ids) {
                return Ok(());
            }
            const WORKSPACE_GRANT_MEMO: &str = "workspace_grant";
            let workspace_wide = match memo.cached::<bool>(WORKSPACE_GRANT_MEMO, &permission) {
                Some(workspace_wide) => workspace_wide,
                None => {
                    let workspace_wide = Self::principal_may_on(
                        connection,
                        actor,
                        self.workspace_id.0,
                        permission,
                        None,
                        None,
                    )
                    .await?;
                    memo.cache(WORKSPACE_GRANT_MEMO, &permission, workspace_wide);
                    workspace_wide
                }
            };
            if workspace_wide {
                return Ok(());
            }
        }
        self.ensure_principal_may(connection, actor, permission, record_ids)
            .await?;
        if let Some(memo) = self.batch_memo() {
            memo.permit(permission, record_ids);
        }
        Ok(())
    }

    /// Checks, in one query, that a principal's current grants and, for a
    /// token, its live token permission cover every record. A workspace
    /// grant authorizes IDs that do not exist, so callers still verify
    /// existence themselves.
    pub(crate) async fn ensure_principal_may(
        &self,
        connection: &mut sqlx::PgConnection,
        actor: AuthorizationActor,
        permission: Permission,
        record_ids: &[Uuid],
    ) -> Result<(), RepositoryError> {
        let permitted = Self::principal_record_ids_on(
            connection,
            actor,
            self.workspace_id.0,
            permission,
            record_ids,
        )
        .await?;
        if record_ids.iter().all(|id| permitted.contains(id)) {
            Ok(())
        } else {
            Err(RepositoryError::ActorNotAuthorized)
        }
    }

    /// Commits a catalog mutation, its audit evidence, and an outbox event as
    /// one database transaction. Callers retain control of event vocabulary.
    pub(crate) async fn commit_mutation_with_event(
        &self,
        mut transaction: Transaction<'_, Postgres>,
        event: crate::domain_events::NewDomainEvent,
    ) -> Result<(), RepositoryError> {
        self.ensure_task_fence(&mut transaction).await?;
        self.write_audit_event(&mut transaction).await?;
        self.enqueue_event(&mut transaction, event).await?;
        transaction.commit().await?;
        Ok(())
    }

    /// Appends a declared extension event through the durable outbox, for a
    /// host call that has just refreshed its authorized installation snapshot.
    pub async fn emit_extension_event_with(
        &self,
        installation: &ExtensionRuntimeInstallation,
        contract_id: &str,
        aggregate_kind: &str,
        aggregate_id: Uuid,
        payload: Value,
    ) -> Result<(), RepositoryError> {
        let extension_id = installation.extension_id.as_str();
        let contract = installation
            .manifest
            .event_contracts
            .exports
            .iter()
            .find(|item| item.id == contract_id)
            .ok_or_else(|| {
                RepositoryError::InvalidExtension(
                    "event contract is not declared by this release".into(),
                )
            })?;
        let bytes = serde_json::to_vec(&payload).map_err(|_| {
            RepositoryError::InvalidExtension("event payload cannot be serialized".into())
        })?;
        if bytes.len() > contract.max_payload_bytes as usize {
            return Err(RepositoryError::InvalidExtension(
                "event payload exceeds contract limit".into(),
            ));
        }
        crate::extensions::validate_schema(&contract.schema, &payload)
            .map_err(|error| RepositoryError::InvalidExtension(error.to_string()))?;
        let repository = self.for_extension(extension_id);
        let mut event =
            repository.core_event(&contract.event_type, aggregate_kind, aggregate_id, payload);
        let chain = workflow_chain_metadata(&event.metadata);
        event.metadata = serde_json::json!({"event_contract": contract_id, "event_contract_version": contract.version});
        if let Some(metadata) = event.metadata.as_object_mut() {
            metadata.extend(chain);
        }
        let transaction = repository.pool.begin().await?;
        repository
            .commit_mutation_with_event(transaction, event)
            .await
    }

    pub(crate) fn core_event(
        &self,
        event_type: &str,
        aggregate_kind: &str,
        aggregate_id: Uuid,
        payload: Value,
    ) -> NewDomainEvent {
        NewDomainEvent {
            event_type: event_type.to_owned(),
            aggregate_kind: aggregate_kind.to_owned(),
            aggregate_id,
            correlation_id: self
                .event_context
                .as_ref()
                .map(|context| context.correlation_id)
                .or_else(|| {
                    self.audit_context
                        .as_ref()
                        .map(|audit| audit.correlation_id)
                })
                .unwrap_or_else(Uuid::new_v4),
            causation_id: self
                .event_context
                .as_ref()
                .map(|context| context.causation_id),
            source: EventSource {
                kind: if self.extension_id.is_some() {
                    EventSourceKind::Plugin
                } else if self.event_context.is_some() {
                    EventSourceKind::Worker
                } else {
                    EventSourceKind::Api
                },
                name: self
                    .extension_id
                    .as_ref()
                    .map(|extension_id| format!("extension:{extension_id}"))
                    .or_else(|| {
                        self.event_context
                            .as_ref()
                            .map(|context| context.handler_name.clone())
                    })
                    .unwrap_or_else(|| "attricat_api".to_owned()),
            },
            metadata: event_metadata(self.audit_context.as_ref(), self.event_context.is_some()),
            payload,
        }
    }

    pub(crate) fn affected_facts(changes: &[AuditEventChange]) -> Vec<AffectedFactV1> {
        changes
            .iter()
            .map(|change| AffectedFactV1 {
                attribute_id: change.attribute_id,
                attribute_code: change.attribute_code.clone(),
                context_id: change.context_id,
                context_code: change.context_code.clone(),
                relationship_target_record_id: change.relationship_target_record_id,
                change_kind: change.change_kind.to_owned(),
                before_value: change.before_value.clone(),
                after_value: change.after_value.clone(),
                origin: change.origin.map(str::to_owned),
            })
            .collect()
    }

    pub(crate) async fn commit_record_mutation(
        &self,
        transaction: Transaction<'_, Postgres>,
        changes: Vec<AuditEventChange>,
        event: NewDomainEvent,
    ) -> Result<(), RepositoryError> {
        let mutation = RecordMutation::for_event_type(&event.event_type);
        self.commit_record_mutation_as(transaction, changes, event, mutation)
            .await
    }

    /// [`Self::commit_record_mutation`], counting the record as `mutation`
    /// rather than as what its event announces. Counts every other mutation
    /// staged in the transaction too, when this repository tracks them.
    pub(crate) async fn commit_record_mutation_as(
        &self,
        mut transaction: Transaction<'_, Postgres>,
        changes: Vec<AuditEventChange>,
        event: NewDomainEvent,
        mutation: RecordMutation,
    ) -> Result<(), RepositoryError> {
        self.stage_record_mutation_as(&mut transaction, changes, event, mutation)
            .await?;
        transaction.commit().await?;
        if self.staged_record_mutations.is_some() {
            self.count_committed_record_mutations();
        } else {
            mutation.committed(self.workspace_id.0, 1);
        }
        Ok(())
    }

    /// This repository, counting the record mutations it stages until
    /// [`Self::count_committed_record_mutations`]. A write whose transaction
    /// stages through [`Self::stage_record_mutation`] and commits it itself
    /// derives the repository it writes with from this.
    pub(crate) fn tracking_record_mutations(&self) -> Self {
        let mut repository = self.clone();
        repository.staged_record_mutations = Some(Arc::default());
        repository
    }

    /// This repository, running the operations of one record batch that
    /// share a memo; see [`batch_memo`].
    pub(crate) fn with_batch_memo(&self) -> Self {
        let mut repository = self.clone();
        repository.batch_memo = Some(Arc::default());
        repository
    }

    /// This repository, creating a duplicate's copies: records created under
    /// a copied owner are not refused by the owner copy's locking status.
    pub(crate) fn copying_owned_records(&self) -> Self {
        let mut repository = self.clone();
        repository.copying_owned_records = true;
        repository
    }

    /// This repository, making an edit whose side effects create records,
    /// such as a status change whose movement creates its missing target.
    /// The usage limit never blocks an edit, so it does not refuse them.
    pub(crate) fn editing_past_usage_limits(&self) -> Self {
        let mut repository = self.clone();
        repository.editing_past_usage_limits = true;
        repository
    }

    /// Counts what this repository staged, after its transaction committed.
    pub(crate) fn count_committed_record_mutations(&self) {
        if let Some(tally) = &self.staged_record_mutations {
            tally.committed(self.workspace_id.0);
        }
    }

    pub(in crate::repository) async fn stage_record_mutation(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        changes: Vec<AuditEventChange>,
        event: NewDomainEvent,
    ) -> Result<(), RepositoryError> {
        let mutation = RecordMutation::for_event_type(&event.event_type);
        self.stage_record_mutation_as(transaction, changes, event, mutation)
            .await
    }

    async fn stage_record_mutation_as(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        changes: Vec<AuditEventChange>,
        mut event: NewDomainEvent,
        mutation: RecordMutation,
    ) -> Result<(), RepositoryError> {
        if let Some(tally) = &self.staged_record_mutations {
            tally.stage(mutation);
        }
        self.ensure_task_fence(transaction).await?;
        let retained = self
            .reconcile_record_publication(transaction, event.aggregate_id, RECORD_CHANGED_REASON)
            .await?;
        let publication_metadata = match retained {
            Some(retained) => serde_json::json!({
                "disposition": "retained",
                "role_code": retained.role_code,
                "withdrawn_context_ids": retained.withdrawn_context_ids,
            }),
            None => serde_json::json!({
                "disposition": "withdrawn",
                "reason": RECORD_CHANGED_REASON,
            }),
        };
        event.metadata["publication"] = publication_metadata.clone();
        if let Some(memo) = self.batch_memo_on(transaction) {
            // Written with the batch's other operations' rows before it
            // commits; checked now, so a failure still names this operation.
            if let Some(mut audit) =
                self.audit_event_row(Some(("publication", publication_metadata)))?
            {
                audit.changes = changes;
                memo.stage_audit_event(audit);
            }
            add_initiating_actor_metadata(&mut event.metadata, self.audit_context.as_ref());
            event
                .validate()
                .map_err(RepositoryError::InvalidDomainEvent)?;
            memo.stage_domain_event(event);
            return Ok(());
        }
        if let Some(audit_event_id) = self
            .write_audit_event_with_publication_metadata(transaction, Some(publication_metadata))
            .await?
            && !changes.is_empty()
        {
            let mut ids = Vec::with_capacity(changes.len());
            let mut record_ids = Vec::with_capacity(changes.len());
            let mut attribute_ids = Vec::with_capacity(changes.len());
            let mut attribute_codes = Vec::with_capacity(changes.len());
            let mut context_ids = Vec::with_capacity(changes.len());
            let mut context_codes = Vec::with_capacity(changes.len());
            let mut change_kinds = Vec::with_capacity(changes.len());
            let mut before_values = Vec::with_capacity(changes.len());
            let mut after_values = Vec::with_capacity(changes.len());
            let mut origins = Vec::with_capacity(changes.len());
            for change in changes {
                ids.push(Uuid::new_v4());
                record_ids.push(change.record_id);
                attribute_ids.push(change.attribute_id);
                attribute_codes.push(change.attribute_code);
                context_ids.push(change.context_id);
                context_codes.push(change.context_code);
                change_kinds.push(change.change_kind);
                before_values.push(change.before_value);
                after_values.push(change.after_value);
                origins.push(change.origin);
            }
            sqlx::query("INSERT INTO audit_event_changes (id, audit_event_id, workspace_id, record_id, attribute_id, attribute_code, context_id, context_code, change_kind, before_value, after_value, origin) SELECT id, $2, $3, record_id, attribute_id, attribute_code, context_id, context_code, change_kind, before_value, after_value, origin FROM UNNEST($1::uuid[], $4::uuid[], $5::uuid[], $6::text[], $7::uuid[], $8::text[], $9::text[], $10::jsonb[], $11::jsonb[], $12::text[]) AS change(id, record_id, attribute_id, attribute_code, context_id, context_code, change_kind, before_value, after_value, origin)")
                .bind(ids)
                .bind(audit_event_id)
                .bind(self.workspace_id.0)
                .bind(record_ids)
                .bind(attribute_ids)
                .bind(attribute_codes)
                .bind(context_ids)
                .bind(context_codes)
                .bind(change_kinds)
                .bind(before_values)
                .bind(after_values)
                .bind(origins)
                .execute(&mut **transaction)
                .await?;
        }
        self.enqueue_event(transaction, event).await?;
        Ok(())
    }
}

pub fn validate_code(value: &str) -> Result<(), RepositoryError> {
    if is_valid_code(value) {
        Ok(())
    } else {
        Err(RepositoryError::InvalidCode)
    }
}

/// Reusable attributes are the only attribute selectors containing a colon;
/// both parts retain the catalog code grammar so local and reusable names
/// cannot collide accidentally.
pub fn validate_attribute_selector_code(value: &str) -> Result<(), RepositoryError> {
    if is_valid_code(value)
        || value
            .split_once(':')
            .is_some_and(|(namespace, code)| is_valid_code(namespace) && is_valid_code(code))
    {
        Ok(())
    } else {
        Err(RepositoryError::InvalidCode)
    }
}

impl<S: RepositoryScope> AttricatRepository<S> {
    /// The batch memo for catalog reads, which hold for the whole batch.
    pub(super) fn batch_memo(&self) -> Option<&batch_memo::BatchMemo> {
        self.batch_memo.as_deref()
    }

    /// The batch memo, when `connection` is the batch's own: locks, the
    /// task fence and staged rows belong to its transaction.
    pub(super) fn batch_memo_on(
        &self,
        connection: &sqlx::PgConnection,
    ) -> Option<&batch_memo::BatchMemo> {
        self.batch_memo
            .as_deref()
            .filter(|memo| memo.owns(connection))
    }

    /// Explicit provisioning/repair boundary, never part of a catalog read.
    pub async fn initialize_workspace(&self, workspace_id: Uuid) -> Result<(), RepositoryError> {
        // Creating the default context advances the context generation.
        sqlx::query(
            r#"WITH inserted AS (
                   INSERT INTO attribute_contexts (id, workspace_id, code, data, parent_id)
                   SELECT $1, id, 'default', '{}'::jsonb, NULL
                   FROM workspaces
                   WHERE id = $2 AND deleted_at IS NULL
                   ON CONFLICT (workspace_id, code) DO NOTHING
                   RETURNING workspace_id
               )
               UPDATE workspaces SET contexts_generation = contexts_generation + 1
               WHERE id IN (SELECT workspace_id FROM inserted)"#,
        )
        .bind(Uuid::new_v4())
        .bind(workspace_id)
        .execute(&self.pool)
        .await?;
        self.ensure_workspace_system_user(workspace_id).await?;
        self.reconcile_needs_attention_tags(workspace_id).await?;
        let scoped = AttricatRepository::new(self.pool.clone(), workspace_id);
        // Counts the workspace's usage before anything is checked against it,
        // and repairs counts a crash or an older version left behind.
        scoped.reconcile_usage().await?;
        for consumer in [
            attricat_events::RULES_EVENT_CONSUMER,
            attricat_events::WORKFLOWS_EVENT_CONSUMER,
        ] {
            scoped.ensure_event_consumer(consumer).await?;
        }
        Ok(())
    }

    /// Inserts the request audit row before committing a mutation. An audit
    /// insertion error aborts the surrounding transaction, so success cannot
    /// be returned without durable audit evidence.
    async fn write_audit_event(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
    ) -> Result<Option<Uuid>, RepositoryError> {
        self.write_audit_event_with_publication_metadata(transaction, None)
            .await
    }

    pub(crate) async fn write_audit_event_with_publication_metadata(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        publication_metadata: Option<Value>,
    ) -> Result<Option<Uuid>, RepositoryError> {
        self.write_audit_event_with_metadata(
            transaction,
            publication_metadata.map(|metadata| ("publication", metadata)),
        )
        .await
    }

    /// Writes the request's audit event with one extra metadata entry.
    async fn write_audit_event_with_metadata(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        extra_metadata: Option<(&str, Value)>,
    ) -> Result<Option<Uuid>, RepositoryError> {
        let Some(row) = self.audit_event_row(extra_metadata)? else {
            return Ok(None);
        };
        insert_audit_events(transaction, std::slice::from_ref(&row)).await?;
        Ok(Some(row.id))
    }

    /// The request's audit event with one extra metadata entry, as written.
    fn audit_event_row(
        &self,
        extra_metadata: Option<(&str, Value)>,
    ) -> Result<Option<batch_memo::StagedAuditEvent>, RepositoryError> {
        let Some(audit) = &self.audit_context else {
            return Ok(None);
        };
        let agent = audit.agent.as_ref();
        let mut metadata = audit.metadata.clone();
        if let Some((key, value)) = extra_metadata {
            let metadata = metadata
                .as_object_mut()
                .expect("audit metadata is an object");
            metadata.insert(key.to_owned(), value);
        }
        Ok(Some(batch_memo::StagedAuditEvent {
            id: Uuid::new_v4(),
            workspace_id: self
                .workspace_id
                .audit_workspace()
                .ok_or(RepositoryError::NotFound("audit workspace"))?,
            actor_user_id: audit.actor_user_id,
            actor_token_id: audit.actor_token_id,
            request_id: audit.request_id,
            correlation_id: audit.correlation_id,
            action: audit.action.clone(),
            authorization_scope: audit.authorization_scope.clone(),
            target: audit.target.clone(),
            metadata,
            executor_type: if agent.is_some() { "agent" } else { "human" },
            agent_run_id: agent.map(|agent| agent.run_id),
            agent_conversation_id: agent.map(|agent| agent.conversation_id),
            agent_tool_call_id: agent.map(|agent| agent.tool_call_id),
            agent_tool_name: agent.map(|agent| agent.tool_name.clone()),
            approval_decision: agent.and_then(|agent| agent.approval_decision.clone()),
            approved_by_user_id: agent.and_then(|agent| agent.approved_by_user_id),
            changes: Vec::new(),
        }))
    }

    pub(crate) async fn ensure_task_fence(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
    ) -> Result<(), RepositoryError> {
        let Some(fence) = &self.task_fence else {
            return Ok(());
        };
        // The first check's row lock fences the rest of the batch.
        if self
            .batch_memo_on(transaction)
            .is_some_and(batch_memo::BatchMemo::fenced)
        {
            return Ok(());
        }
        // Locking the current envelope makes this check a fence for every
        // subsequent domain write in this transaction. A reclaimer cannot
        // replace the token until this transaction commits or rolls back.
        // no-workspace-filter: fenced by the id and lease token of a task this worker claimed
        let valid: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM tasks t WHERE t.id = $1 AND t.status = 'leased' AND t.lease_owner = $2 AND t.lease_token = $3 AND t.lease_until > clock_timestamp() FOR KEY SHARE OF t)")
            .bind(fence.task_id).bind(&fence.lease_owner).bind(fence.lease_token)
            .fetch_one(&mut **transaction).await?;
        if valid {
            Ok(())
        } else {
            Err(RepositoryError::Task(TaskError::LeaseLost))
        }
    }

    pub(crate) async fn commit_mutation(
        &self,
        mut transaction: Transaction<'_, Postgres>,
    ) -> Result<(), RepositoryError> {
        self.ensure_task_fence(&mut transaction).await?;
        self.write_audit_event(&mut transaction).await?;
        transaction.commit().await?;
        Ok(())
    }

    /// [`Self::commit_mutation`], recording `value` under `key` in the audit
    /// event's metadata.
    pub(crate) async fn commit_mutation_with_audit_metadata(
        &self,
        mut transaction: Transaction<'_, Postgres>,
        key: &str,
        value: Value,
    ) -> Result<(), RepositoryError> {
        self.ensure_task_fence(&mut transaction).await?;
        self.write_audit_event_with_metadata(&mut transaction, Some((key, value)))
            .await?;
        transaction.commit().await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use sqlx::postgres::PgPoolOptions;

    use super::*;

    #[test]
    fn reusable_attribute_selectors_require_a_qualified_code() {
        assert!(validate_attribute_selector_code("weight").is_ok());
        assert!(validate_attribute_selector_code("acme:weight").is_ok());
        assert!(validate_attribute_selector_code("acme:weight:metric").is_err());
        assert!(validate_attribute_selector_code("acme weight").is_err());
    }

    #[tokio::test]
    async fn handler_commands_preserve_event_lineage() {
        let repository = AttricatRepository::system(
            PgPoolOptions::new()
                .connect_lazy("postgres://postgres:postgres@localhost/attricat")
                .unwrap(),
        );
        let initiating_actor_user_id = Uuid::new_v4();
        let initiating_actor_token_id = Uuid::new_v4();
        let trigger = crate::domain_events::DomainEvent {
            id: Uuid::new_v4(),
            sequence: 1,
            workspace_id: Uuid::new_v4(),
            occurred_at: chrono::Utc::now(),
            event_type: "context.created.v1".to_owned(),
            aggregate_kind: "context".to_owned(),
            aggregate_id: Uuid::new_v4(),
            correlation_id: Uuid::new_v4(),
            causation_id: None,
            source_kind: "api".to_owned(),
            source_name: "attricat_api".to_owned(),
            metadata: serde_json::json!({
                "initiating_actor_user_id": initiating_actor_user_id.to_string(),
                "initiating_actor_token_id": initiating_actor_token_id.to_string(),
            }),
            payload: serde_json::json!({}),
        };
        let repository = repository.for_workspace(trigger.workspace_id);
        let event = repository
            .for_event_handler(&trigger, "attricat.computed_fields")
            .core_event(
                "context.updated.v1",
                "context",
                trigger.aggregate_id,
                serde_json::json!({}),
            );
        assert_eq!(event.correlation_id, trigger.correlation_id);
        assert_eq!(event.causation_id, Some(trigger.id));
        assert_eq!(event.source.kind.as_str(), "worker");
        assert_eq!(event.source.name, "attricat.computed_fields");
        let extension_event = repository
            .for_event_handler(&trigger, "attricat.extensions.wasm")
            .for_extension("acme.computed")
            .core_event(
                "context.updated.v1",
                "context",
                trigger.aggregate_id,
                serde_json::json!({}),
            );
        assert_eq!(extension_event.correlation_id, trigger.correlation_id);
        assert_eq!(extension_event.causation_id, Some(trigger.id));
        assert_eq!(extension_event.source.kind.as_str(), "plugin");
        assert_eq!(extension_event.source.name, "extension:acme.computed");
        assert_eq!(
            extension_event.metadata["initiating_actor_user_id"],
            initiating_actor_user_id.to_string()
        );
        assert!(extension_event.validate().is_ok());
        let extension_repository = repository
            .for_event_handler(&trigger, "attricat.extensions.wasm")
            .for_extension("acme.computed");
        let audit = extension_repository.audit_context.as_ref().unwrap();
        assert_eq!(audit.correlation_id, trigger.correlation_id);
        assert_eq!(audit.actor_user_id, Some(initiating_actor_user_id));
        assert_eq!(audit.actor_token_id, Some(initiating_actor_token_id));
        assert_eq!(audit.action, "attricat.extensions.wasm.execute");
        assert_eq!(audit.metadata["extension_id"], "acme.computed");

        let command_event = repository.for_extension("acme.computed").core_event(
            "context.updated.v1",
            "context",
            trigger.aggregate_id,
            serde_json::json!({}),
        );
        assert_eq!(command_event.causation_id, None);
        assert_eq!(command_event.source.kind.as_str(), "plugin");
        assert_eq!(command_event.source.name, "extension:acme.computed");
        assert!(command_event.validate().is_ok());

        // An event a workflow caused keeps its place in the chain when an
        // extension reacts to it, so the causal depth limit still applies.
        let mut caused_by_workflow = trigger.clone();
        let root_trigger_event_id = Uuid::new_v4().to_string();
        caused_by_workflow.metadata = serde_json::json!({
            "workflow_causal_depth": 3,
            "workflow_root_trigger_event_id": root_trigger_event_id,
        });
        let reaction = repository
            .for_event_handler(&caused_by_workflow, "attricat.extensions.wasm")
            .for_extension("acme.computed")
            .core_event(
                "context.updated.v1",
                "context",
                trigger.aggregate_id,
                serde_json::json!({}),
            );
        assert_eq!(reaction.metadata["workflow_causal_depth"], 3);
        assert_eq!(
            reaction.metadata["workflow_root_trigger_event_id"],
            root_trigger_event_id
        );
        assert!(
            extension_event
                .metadata
                .get("workflow_causal_depth")
                .is_none()
        );
    }
}
