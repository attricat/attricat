//! The single mapping from [`RepositoryError`] to the stable error contract
//! shared by the HTTP API and agent tool results: a machine-readable code, a
//! status class, a client-safe message and optional structured details.
//!
//! The status classes follow one rule for write failures: `Conflict` (409)
//! means the current state of other data blocks the write (another record
//! holds the key, a lock, a stale revision), while `Unprocessable` (422) means
//! the submitted content itself fails declared checks or schemas. Check
//! failures carry `details.violations[]`; every other code that has details
//! uses a flat object documented in `docs/api.md`.

use serde::Serialize;
use serde_json::{Map, Value, json};

use super::{CheckViolation, RepositoryError};

macro_rules! error_codes {
    ($($variant:ident = $code:literal,)+) => {
        /// The closed set of machine-readable error codes, including the
        /// HTTP layer's transport codes (authentication, request limits,
        /// files). Serializes as its snake_case wire string, which clients
        /// and agents switch on; `contracts/api-error-codes.json` lists it.
        #[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
        pub enum ErrorCode {
            $($variant,)+
        }

        impl ErrorCode {
            /// Every code, for contract tests and documentation checks.
            pub const ALL: &[Self] = &[$(Self::$variant,)+];

            pub const fn as_str(self) -> &'static str {
                match self {
                    $(Self::$variant => $code,)+
                }
            }
        }
    };
}

error_codes! {
    AgentTokenBudgetReached = "agent_token_budget_reached",
    AgentsDisabled = "agents_disabled",
    AmbiguousReverseRelationship = "ambiguous_reverse_relationship",
    AnnotationNamespaceAdoptionRequired = "annotation_namespace_adoption_required",
    AnnotationRevisionConflict = "annotation_revision_conflict",
    ApprovalAlreadyDecided = "approval_already_decided",
    AssetObjectIntegrityFailed = "asset_object_integrity_failed",
    AttributeKindMismatch = "attribute_kind_mismatch",
    AttributeNotApplicable = "attribute_not_applicable",
    AttributeValueSchemaMismatch = "attribute_value_schema_mismatch",
    AttributeValueTypeMismatch = "attribute_value_type_mismatch",
    BadGateway = "bad_gateway",
    BadRequest = "bad_request",
    BlueprintMigrationNotSafe = "blueprint_migration_not_safe",
    BlueprintNotPublished = "blueprint_not_published",
    BlueprintArchived = "blueprint_archived",
    BlueprintInUse = "blueprint_in_use",
    BlueprintRevisionUnchanged = "blueprint_revision_unchanged",
    BootstrapWorkspaceProtected = "bootstrap_workspace_protected",
    BulkPublishTooLarge = "bulk_publish_too_large",
    CatalogResetNotConfirmed = "catalog_reset_not_confirmed",
    CliLoginDenied = "cli_login_denied",
    CliLoginExpired = "cli_login_expired",
    CliLoginPending = "cli_login_pending",
    CodeTaken = "code_taken",
    CommentConflict = "comment_conflict",
    Conflict = "conflict",
    ContextCycle = "context_cycle",
    ContextInUse = "context_in_use",
    ContextMoveTooLarge = "context_move_too_large",
    CsrfFailed = "csrf_failed",
    CsvDuplicateKey = "csv_duplicate_key",
    CsvEmpty = "csv_empty",
    CsvExportTooLarge = "csv_export_too_large",
    CsvMalformed = "csv_malformed",
    CsvNotUtf8 = "csv_not_utf8",
    CsvRowEmpty = "csv_row_empty",
    CsvRowTooLong = "csv_row_too_long",
    CsvTargetAmbiguous = "csv_target_ambiguous",
    CsvTargetLookupTooLarge = "csv_target_lookup_too_large",
    CsvTargetNotFound = "csv_target_not_found",
    CsvTooManyColumns = "csv_too_many_columns",
    CsvTooManyRows = "csv_too_many_rows",
    CsvValueInvalid = "csv_value_invalid",
    CurrentPasswordIncorrect = "current_password_incorrect",
    DataQualityFilterForbidden = "data_quality_filter_forbidden",
    DefaultContextOnly = "default_context_only",
    DefaultContextProtected = "default_context_protected",
    DemoSampleAccountsExist = "demo_sample_accounts_exist",
    DisabledInDemo = "disabled_in_demo",
    ExtensionCommandRejected = "extension_command_rejected",
    DuplicateDisabled = "duplicate_disabled",
    DuplicateNeedsUniqueValues = "duplicate_needs_unique_values",
    DuplicateOwnedMovementsApplied = "duplicate_owned_movements_applied",
    DuplicateOwnedRecordsExceeded = "duplicate_owned_records_exceeded",
    DuplicateOwnedRecordsForbidden = "duplicate_owned_records_forbidden",
    DuplicateValueNotAccepted = "duplicate_value_not_accepted",
    // Not an error response: a job a retry could not resync, listed in its
    // `job_errors`.
    ExportJobResyncFailed = "export_job_resync_failed",
    ExtensionAlreadyInstalled = "extension_already_installed",
    ExtensionNotAllowed = "extension_not_allowed",
    ExtensionDestinationMismatch = "extension_destination_mismatch",
    ExtensionDestinationUnapproved = "extension_destination_unapproved",
    ExtensionInputFileUnavailable = "extension_input_file_unavailable",
    ExtensionRunSearchTooLarge = "extension_run_search_too_large",
    FileAttributeReadonly = "file_attribute_readonly",
    FileCardinalityExceeded = "file_cardinality_exceeded",
    FileCountExceeded = "file_count_exceeded",
    FileInfected = "file_infected",
    FileProcessing = "file_processing",
    FileReferencesChanged = "file_references_changed",
    FileScanPending = "file_scan_pending",
    FileStorageLimitReached = "file_storage_limit_reached",
    FileTooLarge = "file_too_large",
    Forbidden = "forbidden",
    GeneratedAttributeReadonly = "generated_attribute_readonly",
    BalanceAttributeReadonly = "balance_attribute_readonly",
    OwnedRecordsReadonly = "owned_records_readonly",
    OwnedRecordMoved = "owned_record_moved",
    OwnedRecordsExceeded = "owned_records_exceeded",
    MovementAttributeReadonly = "movement_attribute_readonly",
    BalanceBelowMinimum = "balance_below_minimum",
    MovementTargetMissing = "movement_target_missing",
    MovementQuantityInvalid = "movement_quantity_invalid",
    MovementFactorInvalid = "movement_factor_invalid",
    MovementImmutable = "movement_immutable",
    MovementTargetKeyImmutable = "movement_target_key_immutable",
    ReferencedValueLocked = "referenced_value_locked",
    MovementRecordUndeletable = "movement_record_undeletable",
    BalanceRecordNotEmpty = "balance_record_not_empty",
    MovementAlreadyReversed = "movement_already_reversed",
    MovementNotApplied = "movement_not_applied",
    MovementLinesLocked = "movement_lines_locked",
    MovementLinesExceeded = "movement_lines_exceeded",
    MovementReversalOfReversal = "movement_reversal_of_reversal",
    MovementReversalMismatch = "movement_reversal_mismatch",
    MovementTargetMismatch = "movement_target_mismatch",
    GeneratedResetChanged = "generated_reset_changed",
    GeneratedSequenceNotRaised = "generated_sequence_not_raised",
    GlobalRelationshipSearchBudgetExceeded = "global_relationship_search_budget_exceeded",
    GlobalRelationshipSearchTimedOut = "global_relationship_search_timed_out",
    HttpsRequired = "https_required",
    IdempotencyKeyReused = "idempotency_key_reused",
    IdentityProviderNotEnabled = "identity_provider_not_enabled",
    IdentityProviderNotVerified = "identity_provider_not_verified",
    InternalError = "internal_error",
    InvalidAnnotationPatch = "invalid_annotation_patch",
    InvalidBlueprintDefinition = "invalid_blueprint_definition",
    InvalidCode = "invalid_code",
    InvalidComment = "invalid_comment",
    InvalidCredentials = "invalid_credentials",
    InvalidDisplayName = "invalid_display_name",
    InvalidEmail = "invalid_email",
    InvalidFile = "invalid_file",
    InvalidFilePolicy = "invalid_file_policy",
    InvalidFileReferences = "invalid_file_references",
    InvalidIdentityProvider = "invalid_identity_provider",
    InvalidInput = "invalid_input",
    InvalidSearchCursor = "invalid_search_cursor",
    InvalidSearchSort = "invalid_search_sort",
    InvalidLoginIdentifier = "invalid_login_identifier",
    InvalidRange = "invalid_range",
    InvalidSignInDomain = "invalid_sign_in_domain",
    InvalidRelationshipMatch = "invalid_relationship_match",
    InvalidRuleDefinition = "invalid_rule_definition",
    InvalidSystemMetadata = "invalid_system_metadata",
    InvalidSystemTags = "invalid_system_tags",
    InvalidWorkflowDefinition = "invalid_workflow_definition",
    InvitationDeliveryFailed = "invitation_delivery_failed",
    InvitationInvalid = "invitation_invalid",
    LastWorkspaceOwner = "last_workspace_owner",
    LoginIdentifierTaken = "login_identifier_taken",
    MigrationNeedsResolution = "migration_needs_resolution",
    MigrationNotApplicable = "migration_not_applicable",
    MigrationTargetChanged = "migration_target_changed",
    NotFound = "not_found",
    NoActiveWorkspace = "no_active_workspace",
    OidcEmailMismatch = "oidc_email_mismatch",
    OidcEmailMissing = "oidc_email_missing",
    OidcIdentityLinkedElsewhere = "oidc_identity_linked_elsewhere",
    OidcIdentityNotLinked = "oidc_identity_not_linked",
    OidcProviderUnavailable = "oidc_provider_unavailable",
    OidcRequestExpired = "oidc_request_expired",
    OidcSignInFailed = "oidc_sign_in_failed",
    PasswordMissingLetter = "password_missing_letter",
    PasswordMissingNumber = "password_missing_number",
    PasswordMissingSymbol = "password_missing_symbol",
    PasswordNotAvailable = "password_not_available",
    PasswordResetInvalid = "password_reset_invalid",
    PasswordSignInDisabled = "password_sign_in_disabled",
    AccountChangeRefused = "account_change_refused",
    AccountBillingContact = "account_billing_contact",
    AccountSoleOwner = "account_sole_owner",
    PasswordTooLong = "password_too_long",
    PasswordTooShort = "password_too_short",
    PasswordUnchanged = "password_unchanged",
    PayloadTooLarge = "payload_too_large",
    ProtectedAnnotationNamespace = "protected_annotation_namespace",
    PublicationChannelDisabled = "publication_channel_disabled",
    PublicationChecksFailed = "publication_checks_failed",
    RateLimited = "rate_limited",
    RecordBlueprintCurrent = "record_blueprint_current",
    RecordCheckFailed = "record_check_failed",
    RecordIdTaken = "record_id_taken",
    RecordImportStateConflict = "record_import_state_conflict",
    RecordLimitReached = "record_limit_reached",
    RecordLocked = "record_locked",
    RecordSchemaMismatch = "record_schema_mismatch",
    RelationshipCardinalityConflict = "relationship_cardinality_conflict",
    RelationshipCycle = "relationship_cycle",
    RelationshipHierarchyViolations = "relationship_hierarchy_violations",
    RelationshipPathSortRequiresSingleResultVersion = "relationship_path_sort_requires_single_result_version",
    RelationshipPathTypeConflict = "relationship_path_type_conflict",
    RelationshipTargetTypeMismatch = "relationship_target_type_mismatch",
    RequestTimeout = "request_timeout",
    ReservedContextCode = "reserved_context_code",
    ReusableAttributeAlreadyAttached = "reusable_attribute_already_attached",
    ReusableAttributeNotPublished = "reusable_attribute_not_published",
    RolePermissionsRequired = "role_permissions_required",
    RuleDryRunRequired = "rule_dry_run_required",
    RuleHasExistingViolations = "rule_has_existing_violations",
    RuleNotEnabled = "rule_not_enabled",
    RuleRevisionUnchanged = "rule_revision_unchanged",
    RuleViolation = "rule_violation",
    SampleAccountTaken = "sample_account_taken",
    SavedSearchNameTaken = "saved_search_name_taken",
    ServiceUnavailable = "service_unavailable",
    SetupModeRequired = "setup_mode_required",
    SignInDomainTaken = "sign_in_domain_taken",
    SignInDomainUnknown = "sign_in_domain_unknown",
    SignInExpired = "sign_in_expired",
    SolutionPackAlreadyUndone = "solution_pack_already_undone",
    SolutionPackApplicationFailed = "solution_pack_application_failed",
    SolutionPackApplicationInvalid = "solution_pack_application_invalid",
    SolutionPackExtensionUnusable = "solution_pack_extension_unusable",
    SolutionPackInstallActive = "solution_pack_install_active",
    SolutionPackInstallBlocked = "solution_pack_install_blocked",
    SolutionPackInstallConflict = "solution_pack_install_conflict",
    // Not an error response: why an install stopped, in its `diagnostic_code`.
    SolutionPackInstallForbidden = "solution_pack_install_forbidden",
    SolutionPackInstallNotStartable = "solution_pack_install_not_startable",
    // Also only in `diagnostic_code`: starting the install again accepts.
    SolutionPackInstallReviewNeeded = "solution_pack_install_review_needed",
    SolutionPackInstallRunning = "solution_pack_install_running",
    SolutionPackNotInCatalog = "solution_pack_not_in_catalog",
    SolutionPackNotOffered = "solution_pack_not_offered",
    SolutionPackPlanExpired = "solution_pack_plan_expired",
    SolutionPackPlanNotReady = "solution_pack_plan_not_ready",
    SolutionPackPlanStale = "solution_pack_plan_stale",
    SolutionPackRegistryUnavailable = "solution_pack_registry_unavailable",
    SolutionPackReleaseMismatch = "solution_pack_release_mismatch",
    SolutionPackUndoBlocked = "solution_pack_undo_blocked",
    SolutionPackUndoChanged = "solution_pack_undo_changed",
    StaleRecord = "stale_record",
    StaleRule = "stale_rule",
    StatusNotLocked = "status_not_locked",
    StatusPreconditionRequired = "status_precondition_required",
    StatusSeparationOfDuties = "status_separation_of_duties",
    StatusTransitionForbidden = "status_transition_forbidden",
    StorageConflict = "storage_conflict",
    StorageQuotaExceeded = "storage_quota_exceeded",
    StorageUnavailable = "storage_unavailable",
    TextLengthInvalid = "text_length_invalid",
    TransitionConditionsUnmet = "transition_conditions_unmet",
    TwoStepAlreadyEnabled = "two_step_already_enabled",
    TwoStepCodeInvalid = "two_step_code_invalid",
    TwoStepEnrollmentRequired = "two_step_enrollment_required",
    TwoStepNotEnabled = "two_step_not_enabled",
    TwoStepRequired = "two_step_required",
    TwoStepUnavailable = "two_step_unavailable",
    Unauthenticated = "unauthenticated",
    UniqueKeyConflict = "unique_key_conflict",
    UniqueKeyDuplicates = "unique_key_duplicates",
    UnsupportedMediaType = "unsupported_media_type",
    WorkflowNotEnabled = "workflow_not_enabled",
    WorkflowNotPublished = "workflow_not_published",
    WorkspaceConflict = "workspace_conflict",
    WorkspaceDeleted = "workspace_deleted",
    WorkspaceDeletionInProgress = "workspace_deletion_in_progress",
    WorkspaceExportNotReady = "workspace_export_not_ready",
    WorkspaceNotDemo = "workspace_not_demo",
    WorkspaceNotSuspended = "workspace_not_suspended",
    WorkspaceOwnerExists = "workspace_owner_exists",
    WorkspaceSuspended = "workspace_suspended",
    WorkspaceSwitchRequiresSignIn = "workspace_switch_requires_sign_in",
}

impl std::fmt::Display for ErrorCode {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for ErrorCode {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

/// The schema lists every code, so API descriptions stay in step with
/// [`ErrorCode::ALL`].
impl schemars::JsonSchema for ErrorCode {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "ErrorCode".into()
    }

    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        let codes = Self::ALL
            .iter()
            .map(|code| code.as_str())
            .collect::<Vec<_>>();
        schemars::json_schema!({ "type": "string", "enum": codes })
    }
}

/// Transport-neutral severity of a repository error. The HTTP layer maps each
/// class to exactly one status code.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ErrorClass {
    /// 400: the request is malformed, such as a search query the search
    /// syntax rejects or a stale page cursor.
    BadRequest,
    /// 403: the actor may not perform this action.
    Forbidden,
    /// 404: the addressed resource does not exist or is not visible.
    NotFound,
    /// 409: the current state of other data blocks the write.
    Conflict,
    /// 422: the submitted content fails declared checks or validation.
    Unprocessable,
    /// 428: the request needs an optimistic-concurrency precondition.
    PreconditionRequired,
    /// 500: an internal failure; the message never includes the cause.
    Internal,
    /// 503: a dependency such as object storage is unavailable.
    Unavailable,
}

/// The client-facing contract of one repository error.
#[derive(Debug)]
pub struct ErrorDescription {
    pub class: ErrorClass,
    pub code: ErrorCode,
    /// Safe to show to clients and agents; internal failures use a generic
    /// message instead of the underlying cause.
    pub message: String,
    pub details: Option<Value>,
}

impl ErrorDescription {
    fn new(class: ErrorClass, code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            class,
            code,
            message: message.into(),
            details: None,
        }
    }

    fn with_details(mut self, details: Value) -> Self {
        self.details = Some(details);
        self
    }
}

fn check_failure(
    code: ErrorCode,
    message: String,
    violations: &[CheckViolation],
    context: Option<&str>,
) -> ErrorDescription {
    let mut details = json!({ "violations": violations });
    if let Some(context) = context {
        details["context"] = json!(context);
    }
    ErrorDescription::new(ErrorClass::Unprocessable, code, message).with_details(details)
}

impl RepositoryError {
    /// The stable error code clients and agents switch on.
    pub fn code(&self) -> ErrorCode {
        self.describe().code
    }

    /// Maps this error to its stable code, status class, client-safe message
    /// and structured details. This is the only place codes are assigned.
    pub fn describe(&self) -> ErrorDescription {
        use ErrorClass::{
            BadRequest, Conflict, Forbidden, Internal, NotFound, PreconditionRequired, Unavailable,
            Unprocessable,
        };
        use ErrorCode as Code;
        let message = self.to_string();
        let plain = |class, code| ErrorDescription::new(class, code, message.clone());
        // A failure about one attribute names it in its details.
        let about_attribute = |class, code, attribute: &str| {
            plain(class, code).with_details(json!({ "attribute": attribute }))
        };
        match self {
            Self::RecordCheckFailed(violations) => {
                check_failure(Code::RecordCheckFailed, message, violations, None)
            }
            Self::TransitionConditionsUnmet(violations) => {
                check_failure(Code::TransitionConditionsUnmet, message, violations, None)
            }
            Self::RuleViolation(violations) => {
                check_failure(Code::RuleViolation, message, violations, None)
            }
            Self::PublicationChecksFailed {
                context,
                violations,
            } => check_failure(
                Code::PublicationChecksFailed,
                message,
                violations,
                Some(context),
            ),
            Self::RuleDryRunRequired => plain(Conflict, Code::RuleDryRunRequired),
            Self::RuleDryRunTruncated(count) => plain(Conflict, Code::RuleDryRunRequired)
                .with_details(json!({ "truncated": true, "existing_violations": count })),
            Self::RuleHasExistingViolations(count) => {
                plain(Conflict, Code::RuleHasExistingViolations)
                    .with_details(json!({ "existing_violations": count }))
            }
            Self::StaleRecord => plain(Conflict, Code::StaleRecord),
            Self::StatusPreconditionRequired => {
                plain(PreconditionRequired, Code::StatusPreconditionRequired)
            }
            Self::StatusTransitionForbidden(denial) => {
                plain(Forbidden, Code::StatusTransitionForbidden).with_details(json!({
                    "attribute": denial.attribute,
                    "context": denial.context,
                    "from": denial.from,
                    "to": denial.to,
                    "reason": denial.reason,
                }))
            }
            Self::StatusSeparationOfDuties {
                attribute,
                context,
                edge,
            } => plain(Forbidden, Code::StatusSeparationOfDuties).with_details(json!({
                "attribute": attribute,
                "context": context,
                "edge": edge,
            })),
            Self::StatusNotLocked {
                attribute,
                context,
                status,
            } => plain(Conflict, Code::StatusNotLocked).with_details(json!({
                "attribute": attribute,
                "context": context,
                "status": status,
            })),
            Self::InvalidComment => plain(Unprocessable, Code::InvalidComment)
                .with_details(json!({ "max": super::record_comments::MAX_COMMENT_LENGTH })),
            Self::ReusableAttributeNotPublished => {
                plain(Unprocessable, Code::ReusableAttributeNotPublished)
            }
            Self::ReservedContextCode => plain(Unprocessable, Code::ReservedContextCode),
            Self::InvalidCode => plain(Unprocessable, Code::InvalidCode),
            Self::DefaultContextProtected => plain(Unprocessable, Code::DefaultContextProtected),
            Self::ContextCycle => plain(Unprocessable, Code::ContextCycle),
            Self::ContextMoveTooLarge { max } => {
                plain(Unprocessable, Code::ContextMoveTooLarge).with_details(json!({ "max": max }))
            }
            Self::ContextInUse => plain(Unprocessable, Code::ContextInUse),
            Self::LastWorkspaceOwner => plain(Conflict, Code::LastWorkspaceOwner),
            Self::AccountSoleOwner(workspaces) => plain(Conflict, Code::AccountSoleOwner)
                .with_details(json!({
                    "workspaces": workspaces,
                    "workspace_names": super::SolelyOwnedWorkspace::names(workspaces),
                })),
            Self::AccountBillingContact(workspaces) => plain(Conflict, Code::AccountBillingContact)
                .with_details(json!({
                    "workspaces": workspaces,
                    "workspace_names": super::ErasureWorkspace::names(workspaces),
                })),
            Self::RolePermissionsRequired => plain(Unprocessable, Code::RolePermissionsRequired),
            Self::SavedSearchNameTaken => plain(Conflict, Code::SavedSearchNameTaken),
            Self::CatalogResetNotConfirmed => plain(Unprocessable, Code::CatalogResetNotConfirmed),
            Self::DefaultContextOnly => plain(Unprocessable, Code::DefaultContextOnly),
            Self::RecordLocked {
                attribute,
                context,
                status,
            } => plain(Conflict, Code::RecordLocked).with_details(json!({
                "attribute": attribute,
                "context": context,
                "status": status,
            })),
            Self::InvalidRetentionHold(_)
            | Self::InvalidRecordBatch(_)
            | Self::InvalidReusableAttributeCode
            | Self::InvalidLexiconEntry(_)
            | Self::InvalidReusableAttributeDefinition(_)
            | Self::InvalidPreview
            | Self::PreviewExpansionLimit
            | Self::InvalidHierarchyRelationship
            | Self::InvalidAgentState(_)
            | Self::InvalidExtension(_)
            | Self::InvalidExtensionTransition(_)
            | Self::InvalidDomainEvent(_)
            | Self::InvalidSolutionPackPlan(_)
            | Self::InvalidTeam(_)
            | Self::InvalidAgentSettings(_)
            | Self::InvalidWorkspaceControls(_)
            | Self::InvalidTagColors(_)
            | Self::InvalidExploreNavigation(_)
            | Self::InvalidPublicationChannel(_)
            | Self::InvalidContextData
            | Self::InvalidContext
            | Self::InvalidGeneratedSequence(_)
            | Self::InvalidAttributeSelector
            | Self::InvalidPage(_)
            | Self::InvalidRecordImport(_) => plain(Unprocessable, Code::InvalidInput),
            Self::NotFound(_) => plain(NotFound, Code::NotFound),
            Self::ActorNotAuthorized | Self::TokenPermissionsUnavailable => ErrorDescription::new(
                Forbidden,
                Code::Forbidden,
                "you are not authorized to perform this action",
            ),
            Self::ReservedAnnotationNamespace(_) | Self::InvalidAnnotationPatch(_) => {
                plain(Unprocessable, Code::InvalidAnnotationPatch)
            }
            Self::AnnotationNamespaceAdoptionRequired(_) => {
                plain(Conflict, Code::AnnotationNamespaceAdoptionRequired)
            }
            Self::ProtectedAnnotationNamespace(_) => {
                plain(Conflict, Code::ProtectedAnnotationNamespace)
            }
            Self::AnnotationRevisionConflict { expected, actual } => {
                plain(Conflict, Code::AnnotationRevisionConflict)
                    .with_details(json!({ "expected": expected, "actual": actual }))
            }
            Self::IdempotencyKeyReused => plain(Conflict, Code::IdempotencyKeyReused),
            Self::CommentConflict => plain(Conflict, Code::CommentConflict),
            Self::InvitationInvalid => plain(Unprocessable, Code::InvitationInvalid),
            Self::InvalidLoginIdentifier => plain(Unprocessable, Code::InvalidLoginIdentifier),
            Self::LoginIdentifierTaken => plain(Conflict, Code::LoginIdentifierTaken),
            Self::WorkspaceConflict => plain(Conflict, Code::WorkspaceConflict),
            Self::WorkspaceOwnerExists => plain(Conflict, Code::WorkspaceOwnerExists),
            Self::AgentTokenBudgetReached {
                budget_tokens,
                used_tokens,
            } => plain(Conflict, Code::AgentTokenBudgetReached).with_details(json!({
                "budget_tokens": budget_tokens,
                "used_tokens": used_tokens,
            })),
            Self::WorkspaceSuspended => plain(Forbidden, Code::WorkspaceSuspended),
            Self::WorkspaceExportNotReady(status) => plain(Conflict, Code::WorkspaceExportNotReady)
                .with_details(json!({ "status": status })),
            Self::WorkspaceExportStorage(_) => plain(Unavailable, Code::StorageUnavailable),
            Self::WorkspaceExportWriter(_) => plain(Internal, Code::InternalError),
            Self::WorkspaceNotSuspended => plain(Conflict, Code::WorkspaceNotSuspended),
            Self::WorkspaceNotDemo => plain(Conflict, Code::WorkspaceNotDemo),
            Self::DemoSampleAccountsExist => plain(Conflict, Code::DemoSampleAccountsExist),
            Self::SampleAccountTaken(email) => {
                plain(Conflict, Code::SampleAccountTaken).with_details(json!({ "email": email }))
            }
            Self::SolutionPackInstallRunning(install_id) => {
                plain(Conflict, Code::SolutionPackInstallRunning)
                    .with_details(json!({ "install_id": install_id }))
            }
            Self::WorkspaceDeletionInProgress => plain(Conflict, Code::WorkspaceDeletionInProgress),
            Self::WorkspaceDeleted => plain(Conflict, Code::WorkspaceDeleted),
            Self::BootstrapWorkspaceProtected => plain(Conflict, Code::BootstrapWorkspaceProtected),
            Self::RecordLimitReached(limit) => plain(Conflict, Code::RecordLimitReached)
                .with_details(json!({
                    "used": limit.used,
                    "limit": limit.limit,
                    "allowed": limit.allowed,
                    "grace_ends_at": limit.grace_ends_at,
                })),
            Self::FileStorageLimitReached(limit) => plain(Conflict, Code::FileStorageLimitReached)
                .with_details(json!({
                    "used_bytes": limit.used,
                    "limit_bytes": limit.limit,
                    "allowed_bytes": limit.allowed,
                    "upload_bytes": limit.requested,
                    "grace_ends_at": limit.grace_ends_at,
                })),
            Self::PasswordSignInDisabled => plain(Forbidden, Code::PasswordSignInDisabled),
            Self::AccountChangeRefused => plain(Forbidden, Code::AccountChangeRefused),
            Self::TwoStepUnavailable => plain(Unavailable, Code::TwoStepUnavailable),
            Self::TwoStepAlreadyEnabled => plain(Conflict, Code::TwoStepAlreadyEnabled),
            Self::TwoStepNotEnabled => plain(Conflict, Code::TwoStepNotEnabled),
            Self::TwoStepCodeInvalid => plain(Unprocessable, Code::TwoStepCodeInvalid),
            Self::TwoStepRequired => plain(Conflict, Code::TwoStepRequired),
            Self::NoActiveWorkspace => plain(Forbidden, Code::NoActiveWorkspace),
            Self::WorkspaceSwitchNeedsSignIn => {
                plain(Conflict, Code::WorkspaceSwitchRequiresSignIn)
            }
            Self::SignInDomainTaken => plain(Conflict, Code::SignInDomainTaken),
            Self::InvalidSignInDomain => plain(Unprocessable, Code::InvalidSignInDomain),
            Self::IdentityLinkedElsewhere => plain(Conflict, Code::OidcIdentityLinkedElsewhere),
            Self::InvitationEmailMismatch => plain(Unprocessable, Code::OidcEmailMismatch),
            Self::IdentityProviderSecretRequired => {
                plain(Unprocessable, Code::InvalidIdentityProvider)
            }
            Self::IdentityProviderNotVerified => plain(Conflict, Code::IdentityProviderNotVerified),
            Self::IdentityProviderNotEnabled => plain(Conflict, Code::IdentityProviderNotEnabled),
            Self::IdentityProviderKeyMissing => ErrorDescription::new(
                Unavailable,
                Code::ServiceUnavailable,
                "identity providers are not available on this deployment",
            ),
            Self::ExtensionCredentialKeyMissing => ErrorDescription::new(
                Unavailable,
                Code::ServiceUnavailable,
                "extension connections and secrets are not available on this deployment",
            ),
            Self::AttributeNotApplicable => plain(Unprocessable, Code::AttributeNotApplicable),
            Self::InvalidFilePolicy => plain(Unprocessable, Code::InvalidFilePolicy),
            Self::InvalidSystemMetadata => plain(Unprocessable, Code::InvalidSystemMetadata),
            Self::InvalidSystemTags => plain(Unprocessable, Code::InvalidSystemTags),
            Self::FileAttributeReadonly => plain(Unprocessable, Code::FileAttributeReadonly),
            Self::GeneratedAttributeReadonly { attribute } => {
                about_attribute(Unprocessable, Code::GeneratedAttributeReadonly, attribute)
            }
            Self::BalanceAttributeReadonly { attribute } => {
                about_attribute(Unprocessable, Code::BalanceAttributeReadonly, attribute)
            }
            Self::OwnedRecordsReadonly { attribute } => {
                about_attribute(Unprocessable, Code::OwnedRecordsReadonly, attribute)
            }
            Self::OwnedRecordMoved { attribute } => {
                about_attribute(Conflict, Code::OwnedRecordMoved, attribute)
            }
            Self::OwnedRecordsExceeded { max_records } => {
                plain(Unprocessable, Code::OwnedRecordsExceeded)
                    .with_details(json!({ "max_records": max_records }))
            }
            Self::MovementAttributeReadonly { attribute } => {
                about_attribute(Unprocessable, Code::MovementAttributeReadonly, attribute)
            }
            Self::BalanceBelowMinimum(shortage) => {
                let super::error::BalanceShortage {
                    attribute,
                    record_id,
                    available,
                    requested,
                    minimum,
                    reserved,
                } = shortage.as_ref();
                let mut details = json!({
                    "attribute": attribute,
                    "record_id": record_id,
                    "available": available.normalize().to_string(),
                    "requested": requested.normalize().to_string(),
                    "minimum": minimum.normalize().to_string(),
                });
                if let Some(reserved) = reserved {
                    details["reserved"] = json!(reserved.normalize().to_string());
                }
                plain(Conflict, Code::BalanceBelowMinimum).with_details(details)
            }
            Self::MovementTargetMissing { blueprint, key } => {
                plain(Conflict, Code::MovementTargetMissing)
                    .with_details(json!({ "blueprint": blueprint, "key": key }))
            }
            Self::MovementQuantityInvalid { attribute } => {
                about_attribute(Unprocessable, Code::MovementQuantityInvalid, attribute)
            }
            Self::MovementFactorInvalid { attribute } => {
                about_attribute(Conflict, Code::MovementFactorInvalid, attribute)
            }
            Self::MovementImmutable { attribute } => {
                about_attribute(Conflict, Code::MovementImmutable, attribute)
            }
            Self::MovementTargetKeyImmutable { attribute } => {
                about_attribute(Conflict, Code::MovementTargetKeyImmutable, attribute)
            }
            Self::ReferencedValueLocked { attribute } => {
                about_attribute(Conflict, Code::ReferencedValueLocked, attribute)
            }
            Self::MovementRecordUndeletable => plain(Conflict, Code::MovementRecordUndeletable),
            Self::BalanceRecordNotEmpty { attribute, balance } => {
                plain(Conflict, Code::BalanceRecordNotEmpty).with_details(json!({
                    "attribute": attribute,
                    "balance": balance.normalize().to_string(),
                }))
            }
            Self::MovementAlreadyReversed {
                record_id,
                reversed_by,
            } => plain(Conflict, Code::MovementAlreadyReversed).with_details(json!({
                "record_id": record_id,
                "reversed_by": reversed_by,
            })),
            Self::MovementNotApplied { record_id } => plain(Conflict, Code::MovementNotApplied)
                .with_details(json!({ "record_id": record_id })),
            Self::MovementLinesLocked { order_id } => plain(Conflict, Code::MovementLinesLocked)
                .with_details(json!({ "order_id": order_id })),
            Self::MovementLinesExceeded { limit } => {
                plain(Unprocessable, Code::MovementLinesExceeded)
                    .with_details(json!({ "limit": limit }))
            }
            Self::MovementReversalOfReversal { record_id } => {
                plain(Conflict, Code::MovementReversalOfReversal)
                    .with_details(json!({ "record_id": record_id }))
            }
            Self::MovementReversalMismatch { attribute } => {
                about_attribute(Unprocessable, Code::MovementReversalMismatch, attribute)
            }
            Self::MovementTargetMismatch {
                attribute,
                key_attribute,
                record_id,
            } => plain(Unprocessable, Code::MovementTargetMismatch).with_details(json!({
                "attribute": attribute,
                "key_attribute": key_attribute,
                "record_id": record_id,
            })),
            Self::GeneratedResetChanged {
                attribute,
                previous,
                requested,
            } => plain(Conflict, Code::GeneratedResetChanged).with_details(json!({
                "attribute": attribute,
                "previous": previous.as_str(),
                "requested": requested.as_str(),
            })),
            Self::GeneratedSequenceNotRaised { current, requested } => {
                plain(Conflict, Code::GeneratedSequenceNotRaised)
                    .with_details(json!({ "current": current, "requested": requested }))
            }
            Self::FileReferencesChanged => plain(Conflict, Code::FileReferencesChanged),
            Self::InvalidFileReferences => plain(Unprocessable, Code::InvalidFileReferences),
            Self::FileCardinality => plain(Unprocessable, Code::FileCardinalityExceeded),
            Self::FileScanPending { file_id } => {
                plain(Conflict, Code::FileScanPending).with_details(json!({ "file_id": file_id }))
            }
            Self::FileInfected { file_id } => {
                plain(Unprocessable, Code::FileInfected).with_details(json!({ "file_id": file_id }))
            }
            Self::AttributeKindMismatch => plain(Unprocessable, Code::AttributeKindMismatch),
            Self::AttributeValueTypeMismatch => {
                plain(Unprocessable, Code::AttributeValueTypeMismatch)
            }
            Self::AttributeValueSchemaMismatch {
                attribute,
                instance_path,
                ..
            } => plain(Unprocessable, Code::AttributeValueSchemaMismatch).with_details(json!({
                "attribute": attribute,
                "instance_path": instance_path,
            })),
            Self::RecordSchemaMismatch {
                context,
                instance_path,
                ..
            } => plain(Unprocessable, Code::RecordSchemaMismatch).with_details(json!({
                "context": context,
                "instance_path": instance_path,
            })),
            Self::RecordBlueprintCurrent => plain(Conflict, Code::RecordBlueprintCurrent),
            Self::MigrationTargetChanged => plain(Conflict, Code::MigrationTargetChanged),
            Self::MigrationNotApplicable => plain(Unprocessable, Code::MigrationNotApplicable),
            Self::BlueprintMigrationNotSafe => plain(Conflict, Code::BlueprintMigrationNotSafe),
            Self::MigrationNeedsResolution(_) => {
                plain(Unprocessable, Code::MigrationNeedsResolution)
            }
            Self::SolutionPackAssetStorageUnavailable => ErrorDescription::new(
                Unavailable,
                Code::StorageUnavailable,
                "object storage is unavailable",
            ),
            Self::SolutionPackPlanNotReady => plain(Conflict, Code::SolutionPackPlanNotReady),
            Self::SolutionPackPlanExpired => plain(Conflict, Code::SolutionPackPlanExpired),
            Self::SolutionPackPlanStale => plain(Conflict, Code::SolutionPackPlanStale),
            Self::SolutionPackAssetObjectIntegrityFailed => {
                plain(Unprocessable, Code::AssetObjectIntegrityFailed)
            }
            Self::SolutionPackApplicationInvalid => {
                plain(Conflict, Code::SolutionPackApplicationInvalid)
            }
            Self::SolutionPackApplicationFailed(_) => {
                plain(Conflict, Code::SolutionPackApplicationFailed)
            }
            Self::SolutionPackNotInCatalog { pack_id } => {
                plain(Unprocessable, Code::SolutionPackNotInCatalog)
                    .with_details(json!({ "pack_id": pack_id }))
            }
            Self::SolutionPackInstallConflict {
                install_id,
                pack_id,
                include_sample_data,
            } => plain(Conflict, Code::SolutionPackInstallConflict).with_details(json!({
                "install_id": install_id,
                "pack_id": pack_id,
                "include_sample_data": include_sample_data,
            })),
            Self::SolutionPackInstallBlocked { plan_id, findings } => {
                plain(Conflict, Code::SolutionPackInstallBlocked).with_details(json!({
                    "plan_id": plan_id,
                    "findings": findings,
                }))
            }
            Self::SolutionPackRegistryUnavailable => {
                plain(Unavailable, Code::SolutionPackRegistryUnavailable)
            }
            Self::SolutionPackNotOffered { pack_id } => {
                plain(Conflict, Code::SolutionPackNotOffered)
                    .with_details(json!({ "pack_id": pack_id }))
            }
            Self::SolutionPackReleaseMismatch { pack_id } => {
                plain(Conflict, Code::SolutionPackReleaseMismatch)
                    .with_details(json!({ "pack_id": pack_id }))
            }
            Self::SolutionPackExtensionUnusable(_) => {
                plain(Conflict, Code::SolutionPackExtensionUnusable)
            }
            Self::SolutionPackAlreadyUndone => plain(Conflict, Code::SolutionPackAlreadyUndone),
            Self::SolutionPackUndoBlocked(kinds) => plain(Conflict, Code::SolutionPackUndoBlocked)
                .with_details(json!({ "blockers": kinds })),
            Self::SolutionPackUndoChanged => plain(Conflict, Code::SolutionPackUndoChanged),
            Self::SolutionPackInstallActive => plain(Conflict, Code::SolutionPackInstallActive),
            Self::SolutionPackInstallNotStartable => {
                plain(Conflict, Code::SolutionPackInstallNotStartable)
            }
            Self::SolutionPackInstallReviewNeeded { pack_id } => {
                plain(Conflict, Code::SolutionPackInstallReviewNeeded)
                    .with_details(json!({ "pack_id": pack_id }))
            }
            Self::SolutionPackInstallForbidden => {
                plain(Forbidden, Code::SolutionPackInstallForbidden)
            }
            Self::InvalidStoredAttributeValue => ErrorDescription::new(
                Internal,
                Code::InternalError,
                "stored attribute value is invalid",
            ),
            Self::RelationshipTargetTypeMismatch => {
                plain(Unprocessable, Code::RelationshipTargetTypeMismatch)
            }
            Self::RecordBatchOperationFailed {
                index,
                record_id,
                source,
            } => {
                // Keep the failing operation's own class and code so clients
                // recover exactly as for the single-record request.
                let mut inner = source.describe();
                inner.message = format!("operation {index}: {}", inner.message);
                let mut details = match inner.details.take() {
                    Some(Value::Object(details)) => details,
                    _ => Map::new(),
                };
                details.insert("operation_index".to_owned(), json!(index));
                details.insert("record_id".to_owned(), json!(record_id));
                inner.details = Some(Value::Object(details));
                inner
            }
            Self::DuplicateNeedsUniqueValues {
                blueprint_code,
                attributes,
            } => plain(Unprocessable, Code::DuplicateNeedsUniqueValues).with_details(json!({
                "blueprint_code": blueprint_code,
                "attributes": attributes,
            })),
            Self::DuplicateDisabled { blueprint_code } => {
                plain(Unprocessable, Code::DuplicateDisabled)
                    .with_details(json!({ "blueprint_code": blueprint_code }))
            }
            Self::DuplicateValueNotAccepted { attribute_code } => {
                plain(Unprocessable, Code::DuplicateValueNotAccepted)
                    .with_details(json!({ "attribute_code": attribute_code }))
            }
            Self::DuplicateOwnedRecordsForbidden { blueprint_codes } => {
                plain(Forbidden, Code::DuplicateOwnedRecordsForbidden)
                    .with_details(json!({ "blueprint_codes": blueprint_codes }))
            }
            Self::DuplicateOwnedMovementsApplied { blueprint_codes } => {
                plain(Conflict, Code::DuplicateOwnedMovementsApplied)
                    .with_details(json!({ "blueprint_codes": blueprint_codes }))
            }
            Self::DuplicateOwnedRecordsExceeded {
                max_records,
                max_depth,
            } => plain(Unprocessable, Code::DuplicateOwnedRecordsExceeded).with_details(json!({
                "max_records": max_records,
                "max_depth": max_depth,
            })),
            Self::CsvUnreadable(problem) => {
                use super::record_imports::CsvProblem;
                let (code, details) = match problem {
                    CsvProblem::NotUtf8 => (Code::CsvNotUtf8, None),
                    CsvProblem::Empty => (Code::CsvEmpty, None),
                    CsvProblem::Malformed { line } => {
                        (Code::CsvMalformed, Some(json!({ "line": line })))
                    }
                    CsvProblem::RowTooLong { row, columns } => (
                        Code::CsvRowTooLong,
                        Some(json!({ "row": row, "columns": columns })),
                    ),
                    CsvProblem::TooManyRows { max } => {
                        (Code::CsvTooManyRows, Some(json!({ "max": max })))
                    }
                    CsvProblem::TooManyColumns { max } => {
                        (Code::CsvTooManyColumns, Some(json!({ "max": max })))
                    }
                };
                let described = plain(Unprocessable, code);
                match details {
                    Some(details) => described.with_details(details),
                    None => described,
                }
            }
            Self::ExtensionRunSearchTooLarge { max } => {
                plain(Unprocessable, Code::ExtensionRunSearchTooLarge)
                    .with_details(json!({ "max": max }))
            }
            Self::CsvExportTooLarge { max } => {
                plain(Unprocessable, Code::CsvExportTooLarge).with_details(json!({ "max": max }))
            }
            Self::RecordImportState(status) => plain(Conflict, Code::RecordImportStateConflict)
                .with_details(json!({ "status": status })),
            Self::RecordIdTaken(record_id) => {
                plain(Conflict, Code::RecordIdTaken).with_details(json!({ "record_id": record_id }))
            }
            Self::UniqueKeyConflict {
                key,
                context,
                values,
                conflicting_record_id,
            } => plain(Conflict, Code::UniqueKeyConflict).with_details(json!({
                "key": key,
                "context": context,
                "values": values,
                "conflicting_record_id": conflicting_record_id,
            })),
            Self::UniqueKeyDuplicates { duplicates, total } => {
                plain(Conflict, Code::UniqueKeyDuplicates).with_details(json!({
                    "duplicates": duplicates,
                    "total": total,
                }))
            }
            Self::RelationshipCycle { attribute, path } => plain(Conflict, Code::RelationshipCycle)
                .with_details(json!({ "attribute": attribute, "path": path })),
            Self::RelationshipHierarchyViolations {
                attribute,
                cycles,
                multiple_parents,
            } => plain(Conflict, Code::RelationshipHierarchyViolations).with_details(json!({
                "attribute": attribute,
                "cycles": cycles,
                "multiple_parents": multiple_parents,
            })),
            Self::RelationshipCardinalityConflict {
                attribute,
                context_id,
                source_record_id,
                target_record_id,
                conflicting_source_record_id,
            } => plain(Conflict, Code::RelationshipCardinalityConflict).with_details(json!({
                "attribute": attribute,
                "context_id": context_id,
                "source_record_id": source_record_id,
                "target_record_id": target_record_id,
                "conflicting_source_record_id": conflicting_source_record_id,
            })),
            Self::PublicationChannelDisabled => {
                plain(Unprocessable, Code::PublicationChannelDisabled)
            }
            Self::BulkPublishTooLarge { max } => {
                plain(Unprocessable, Code::BulkPublishTooLarge).with_details(json!({ "max": max }))
            }
            Self::PublicationActorRequired => plain(Internal, Code::InternalError),
            // `reason` is the message without its "invalid … definition"
            // prefix, so a translation can supply its own.
            Self::RelationshipPathConflict(error) => {
                plain(Unprocessable, Code::RelationshipPathTypeConflict).with_details(json!(error))
            }
            Self::AmbiguousReverseRelationship {
                path,
                blueprint,
                target,
                relationships,
            } => plain(BadRequest, Code::AmbiguousReverseRelationship).with_details(json!({
                "path": path,
                "blueprint": blueprint,
                "target": target,
                "relationships": relationships,
            })),
            Self::InvalidRelationshipMatch {
                field,
                value,
                allowed,
            } => plain(BadRequest, Code::InvalidRelationshipMatch).with_details(json!({
                "field": field,
                "value": value,
                "allowed": allowed,
            })),
            Self::InvalidBlueprintDefinition(reason) => {
                plain(Unprocessable, Code::InvalidBlueprintDefinition)
                    .with_details(json!({ "reason": reason }))
            }
            Self::InvalidWorkflowDefinition(reason) => {
                plain(Unprocessable, Code::InvalidWorkflowDefinition)
                    .with_details(json!({ "reason": reason }))
            }
            Self::InvalidRuleDefinition(reason) => {
                plain(Unprocessable, Code::InvalidRuleDefinition)
                    .with_details(json!({ "reason": reason }))
            }
            Self::ExtensionAlreadyInstalled => plain(Conflict, Code::ExtensionAlreadyInstalled),
            Self::ExtensionNotAllowed(extension_id) => plain(Forbidden, Code::ExtensionNotAllowed)
                .with_details(json!({ "extension_id": extension_id })),
            Self::AgentsDisabled => plain(Forbidden, Code::AgentsDisabled),
            Self::ExtensionInputFileUnavailable => {
                plain(Conflict, Code::ExtensionInputFileUnavailable)
            }
            Self::ExtensionDestinationMismatch {
                host_permission_id,
                destination,
            } => plain(Unprocessable, Code::ExtensionDestinationMismatch).with_details(json!({
                "host_permission_id": host_permission_id,
                "destination": destination,
            })),
            Self::ExtensionDestinationUnapproved {
                host_permission_id,
                destination,
            } => plain(Conflict, Code::ExtensionDestinationUnapproved).with_details(json!({
                "host_permission_id": host_permission_id,
                "destination": destination,
            })),
            Self::ExportMappingConflict(_) => plain(Conflict, Code::Conflict),
            Self::CodeTaken(resource) => {
                plain(Conflict, Code::CodeTaken).with_details(json!({ "resource": resource }))
            }
            Self::ApprovalAlreadyDecided => plain(Conflict, Code::ApprovalAlreadyDecided),
            Self::ReusableAttributeAlreadyAttached => {
                plain(Conflict, Code::ReusableAttributeAlreadyAttached)
            }
            Self::BlueprintRevisionUnchanged { version } => {
                plain(Conflict, Code::BlueprintRevisionUnchanged)
                    .with_details(json!({ "version": version }))
            }
            Self::RuleRevisionUnchanged { version } => plain(Conflict, Code::RuleRevisionUnchanged)
                .with_details(json!({ "version": version })),
            Self::StaleRule { version } => {
                plain(Conflict, Code::StaleRule).with_details(json!({ "version": version }))
            }
            Self::BlueprintNotPublished => plain(Unprocessable, Code::BlueprintNotPublished),
            Self::BlueprintArchived(blueprint) => plain(Conflict, Code::BlueprintArchived)
                .with_details(json!({ "blueprint": blueprint })),
            Self::BlueprintInUse(blueprints) => plain(Conflict, Code::BlueprintInUse)
                .with_details(json!({ "blueprints": blueprints })),
            Self::WorkflowNotPublished => plain(Unprocessable, Code::WorkflowNotPublished),
            Self::WorkflowNotEnabled => plain(Unprocessable, Code::WorkflowNotEnabled),
            Self::RuleNotEnabled => plain(Unprocessable, Code::RuleNotEnabled),
            Self::Database(sqlx::Error::Database(database_error))
                if database_error.is_unique_violation() =>
            {
                ErrorDescription::new(
                    Conflict,
                    Code::Conflict,
                    "a record with the same unique value already exists",
                )
            }
            Self::BootstrapWorkspaceNotActive | Self::InvalidBootstrapPassword(_) => {
                ErrorDescription::new(
                    Internal,
                    Code::InternalError,
                    "bootstrap configuration is invalid",
                )
            }
            Self::RelationshipSearchBudgetExceeded { .. } => ErrorDescription::new(
                Unprocessable,
                Code::GlobalRelationshipSearchBudgetExceeded,
                "global relationship search exceeded its request budget; refine the query",
            ),
            Self::RelationshipSearchTimedOut => ErrorDescription::new(
                Unprocessable,
                Code::GlobalRelationshipSearchTimedOut,
                "global relationship search exceeded its database time limit; refine the query",
            ),
            Self::InvalidSearchQuery(_) => plain(BadRequest, Code::InvalidInput),
            Self::InvalidSearchCursor(_) => plain(BadRequest, Code::InvalidSearchCursor),
            Self::SearchInvariant(_) => {
                ErrorDescription::new(Internal, Code::InternalError, "search operation failed")
            }
            Self::Task(_) => {
                ErrorDescription::new(Internal, Code::InternalError, "task queue operation failed")
            }
            // Nothing was written, and the same request can succeed in a moment.
            error @ Self::Database(_) if error.is_deadlock() => ErrorDescription::new(
                Unavailable,
                Code::ServiceUnavailable,
                "the change conflicted with another one; try again",
            ),
            error @ Self::Database(_) if error.is_unstorable_text() => ErrorDescription::new(
                Unprocessable,
                Code::InvalidInput,
                "text must not contain NUL characters",
            ),
            Self::Database(_) => {
                ErrorDescription::new(Internal, Code::InternalError, "database operation failed")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{ErrorClass, ErrorCode, RepositoryError};
    use crate::repository::{CheckSource, CheckViolation, StatusTransitionDenial};
    use serde_json::json;
    use uuid::Uuid;

    fn violation() -> CheckViolation {
        CheckViolation {
            source: CheckSource::RecordCheck,
            code: "has-owner".into(),
            message: "An owner is required".into(),
            contexts: vec!["default".into()],
            attributes: vec!["owner".into()],
            severity: None,
            transition: None,
            evidence: json!({}),
        }
    }

    #[test]
    fn batch_failures_keep_the_operation_code_and_details() {
        let record_id = Uuid::new_v4();
        let described = RepositoryError::RecordBatchOperationFailed {
            index: 2,
            record_id: Some(record_id),
            source: Box::new(RepositoryError::RecordCheckFailed(vec![violation()])),
        }
        .describe();
        assert_eq!(described.class, ErrorClass::Unprocessable);
        assert_eq!(described.code, ErrorCode::RecordCheckFailed);
        assert!(
            described
                .message
                .starts_with("operation 2: record checks failed")
        );
        let details = described.details.unwrap();
        assert_eq!(details["operation_index"], 2);
        assert_eq!(details["record_id"], json!(record_id));
        assert_eq!(details["violations"][0]["code"], "has-owner");
    }

    #[test]
    fn record_controls_carry_structured_details() {
        let locked = RepositoryError::RecordLocked {
            attribute: "title".into(),
            context: "default".into(),
            status: "approved".into(),
        }
        .describe();
        assert_eq!(
            (locked.class, locked.code),
            (ErrorClass::Conflict, ErrorCode::RecordLocked)
        );
        assert_eq!(
            locked.details,
            Some(json!({"attribute":"title","context":"default","status":"approved"}))
        );

        let forbidden =
            RepositoryError::StatusTransitionForbidden(Box::new(StatusTransitionDenial {
                attribute: "status".into(),
                context: "default".into(),
                from: "draft".into(),
                to: "approved".into(),
                reason: "requires approver".into(),
            }))
            .describe();
        assert_eq!(forbidden.class, ErrorClass::Forbidden);
        assert_eq!(forbidden.details.unwrap()["to"], "approved");

        let duties = RepositoryError::StatusSeparationOfDuties {
            attribute: "status".into(),
            context: "default".into(),
            edge: "submit".into(),
        };
        assert_eq!(duties.code(), ErrorCode::StatusSeparationOfDuties);
        assert_eq!(duties.describe().details.unwrap()["edge"], "submit");
    }

    #[test]
    fn internal_failures_hide_their_cause() {
        let described = RepositoryError::Database(sqlx::Error::PoolTimedOut).describe();
        assert_eq!(described.class, ErrorClass::Internal);
        assert_eq!(described.message, "database operation failed");
    }

    #[test]
    fn codes_are_unique_snake_case_wire_strings() {
        let mut seen = std::collections::HashSet::new();
        for code in ErrorCode::ALL {
            let wire = code.as_str();
            assert!(seen.insert(wire), "duplicate code {wire}");
            assert!(
                wire.bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_'),
                "{wire} is not snake_case"
            );
            assert_eq!(serde_json::to_value(code).unwrap(), json!(wire));
        }
    }

    const CONTRACT: &str = "contracts/api-error-codes.json";
    const UPDATE_CONTRACTS: &str = "UPDATE_CONTRACTS";

    /// Clients translate errors by code, so they check their translations
    /// against this list.
    #[test]
    fn error_code_contract_is_current() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .ancestors()
            .nth(2)
            .unwrap()
            .join(CONTRACT);
        let mut codes = ErrorCode::ALL
            .iter()
            .map(|code| code.as_str())
            .collect::<Vec<_>>();
        codes.sort_unstable();
        let mut rendered = serde_json::to_string_pretty(&json!({ "codes": codes })).unwrap();
        rendered.push('\n');
        if std::env::var_os(UPDATE_CONTRACTS).is_some() {
            std::fs::write(&path, rendered).unwrap();
            return;
        }
        assert!(
            std::fs::read_to_string(&path).unwrap_or_default() == rendered,
            "{CONTRACT} is stale; run `just contracts`"
        );
    }
}
