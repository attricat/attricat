//! Repository failures. [`super::error_codes`] maps each to its stable API code.
use super::*;

attricat_domain::code_enum! {
    /// What owns a code that must be unique in its workspace, reported as
    /// `details.resource` of `code_taken`.
    pub enum CodedResource (UnknownCodedResource: "coded resource") {
        Blueprint => "blueprint",
        Context => "context",
        Workflow => "workflow",
        Rule => "rule",
        Team => "team",
        ReusableAttribute => "reusable_attribute",
        ReusableAttributeGroup => "reusable_attribute_group",
        /// An extension connection, named by its connection key.
        Connection => "connection",
        /// An extension webhook endpoint, named by its endpoint name.
        WebhookEndpoint => "webhook_endpoint",
    }
}

/// Why a status transition was refused to its actor.
#[derive(Debug)]
pub struct StatusTransitionDenial {
    pub attribute: String,
    pub context: String,
    pub from: String,
    pub to: String,
    pub reason: String,
}

#[derive(Debug, Error)]
pub enum RepositoryError {
    #[error(
        "comment must contain 1 to {} characters and no null characters",
        record_comments::MAX_COMMENT_LENGTH
    )]
    InvalidComment,
    #[error("comment changed; reload before saving again")]
    CommentConflict,
    #[error("record changed since it was loaded; refresh before saving")]
    StaleRecord,
    #[error("status edits require expected_updated_at from the record form")]
    StatusPreconditionRequired,
    #[error(
        "status transition of '{}' from {} to {} is not permitted (context: {}): {}",
        .0.attribute, .0.from, .0.to, .0.context, .0.reason
    )]
    StatusTransitionForbidden(Box<StatusTransitionDenial>),
    #[error(
        "status transition of '{attribute}' must be made by someone other than the user who made the '{edge}' transition (context: {context})"
    )]
    StatusSeparationOfDuties {
        attribute: String,
        context: String,
        edge: String,
    },
    #[error("'{attribute}' is '{status}', which does not lock the record (context: {context})")]
    StatusNotLocked {
        attribute: String,
        context: String,
        status: String,
    },
    #[error(
        "'{attribute}' is locked while the record is '{status}' (context: {context}); use a permitted correction transition first"
    )]
    RecordLocked {
        attribute: String,
        context: String,
        status: String,
    },
    #[error("invalid retention hold: {0}")]
    InvalidRetentionHold(String),
    #[error("{0} was not found")]
    NotFound(&'static str),
    #[error("the initiating user is no longer authorized for this record")]
    ActorNotAuthorized,
    #[error("annotation namespace '{0}' is reserved")]
    ReservedAnnotationNamespace(String),
    #[error(
        "annotation namespace '{0}' contains existing annotations; an operator must adopt it before the extension can write"
    )]
    AnnotationNamespaceAdoptionRequired(String),
    #[error(
        "annotations in extension namespace '{0}' can only be changed by that extension or an operator repair"
    )]
    ProtectedAnnotationNamespace(String),
    #[error("extension annotations changed; expected revision {expected}, found {actual}")]
    AnnotationRevisionConflict { expected: i64, actual: i64 },
    #[error("invalid extension annotation patch: {0}")]
    InvalidAnnotationPatch(String),
    #[error("idempotency key was already used with a different request")]
    IdempotencyKeyReused,
    #[error(transparent)]
    InvalidLexiconEntry(#[from] attricat_lexicon::EntryError),
    #[error("ATTRICAT_WORKSPACE_ID does not identify an active workspace")]
    BootstrapWorkspaceNotActive,
    #[error("invalid bootstrap password: {0}")]
    InvalidBootstrapPassword(String),
    #[error("the invitation is invalid, expired, revoked, already accepted, or for another email")]
    InvitationInvalid,
    #[error("the login identifier must be a lowercase domain-like name of 3 to 253 characters")]
    InvalidLoginIdentifier,
    #[error("the login identifier is already in use")]
    LoginIdentifierTaken,
    #[error("the workspace already exists with different values")]
    WorkspaceConflict,
    #[error("the workspace already has an active owner")]
    WorkspaceOwnerExists,
    #[error(
        "the workspace used its monthly agent token budget ({used_tokens} of {budget_tokens} tokens)"
    )]
    AgentTokenBudgetReached {
        budget_tokens: i64,
        used_tokens: i64,
    },
    #[error("this workspace is suspended")]
    WorkspaceSuspended,
    #[error("the workspace export is {0}, not ready to download")]
    WorkspaceExportNotReady(attricat_domain::states::WorkspaceExportStatus),
    #[error("object storage failed while writing a workspace export: {0}")]
    WorkspaceExportStorage(String),
    #[error("a workspace export could not be written: {0}")]
    WorkspaceExportWriter(String),
    #[error("only a suspended workspace can be deleted; suspend it first")]
    WorkspaceNotSuspended,
    #[error("the workspace is being deleted")]
    WorkspaceDeletionInProgress,
    #[error("a workspace with this ID was deleted; IDs are not reused")]
    WorkspaceDeleted,
    #[error("the deployment's bootstrap workspace cannot be deleted")]
    BootstrapWorkspaceProtected,
    #[error(
        "the workspace has {} of the {} records its limit allows, so no more records can be created",
        .0.used,
        .0.allowed
    )]
    RecordLimitReached(Box<UsageLimitReached>),
    #[error(
        "the workspace stores {} of the {} file bytes its limit allows, so this upload of {} bytes is refused",
        .0.used,
        .0.allowed,
        .0.requested
    )]
    FileStorageLimitReached(Box<UsageLimitReached>),
    #[error("this workspace signs in through its identity provider")]
    PasswordSignInDisabled,
    #[error("this sign-in cannot change an account that also belongs to other workspaces")]
    AccountChangeRefused,
    #[error("two-step login is not available on this deployment")]
    TwoStepUnavailable,
    #[error("two-step login is already turned on")]
    TwoStepAlreadyEnabled,
    #[error("two-step login is not turned on")]
    TwoStepNotEnabled,
    #[error("the two-step login code is wrong or was already used")]
    TwoStepCodeInvalid,
    #[error("a workspace you belong to requires two-step login")]
    TwoStepRequired,
    #[error("the account is not an active member of any workspace")]
    NoActiveWorkspace,
    #[error("sign in to that workspace to switch to it")]
    WorkspaceSwitchNeedsSignIn,
    #[error("the sign-in domain is already routed to another workspace")]
    SignInDomainTaken,
    #[error("each sign-in domain must be a lowercase domain name of 3 to 253 characters")]
    InvalidSignInDomain,
    #[error("this identity is already linked to another account")]
    IdentityLinkedElsewhere,
    #[error("the signed-in identity's email does not match the invitation")]
    InvitationEmailMismatch,
    #[error("a new identity provider needs a client secret")]
    IdentityProviderSecretRequired,
    #[error("complete a test sign-in before enabling the identity provider")]
    IdentityProviderNotVerified,
    #[error("enable the identity provider before restricting password sign-in")]
    IdentityProviderNotEnabled,
    #[error("identity providers need identity_provider_credential_key to be configured correctly")]
    IdentityProviderKeyMissing,
    #[error("extension connections and secrets need extension_credential_key to be configured")]
    ExtensionCredentialKeyMissing,
    #[error("the context code 'default' is reserved")]
    ReservedContextCode,
    #[error("code must contain only ASCII letters, numbers, hyphens, and underscores")]
    InvalidCode,
    #[error("context data must be a JSON object")]
    InvalidContextData,
    #[error(
        "system metadata must be a JSON object no larger than {} KiB",
        system_annotations::MAX_SYSTEM_METADATA_BYTES / 1024
    )]
    InvalidSystemMetadata,
    #[error(
        "system tags must contain at most {} unique, non-blank strings no longer than {} bytes",
        system_annotations::MAX_SYSTEM_TAGS,
        system_annotations::MAX_SYSTEM_TAG_BYTES
    )]
    InvalidSystemTags,
    #[error("context was not found")]
    InvalidContext,
    #[error("the default context cannot be changed or deleted")]
    DefaultContextProtected,
    #[error("a context cannot be its own descendant")]
    ContextCycle,
    #[error("a context cannot move in a workspace with more than {max} records")]
    ContextMoveTooLarge { max: usize },
    #[error("a context with descendants, active values or active extension runs cannot be deleted")]
    ContextInUse,
    #[error("the workspace's last owner cannot be removed; transfer ownership first")]
    LastWorkspaceOwner,
    /// Erasing the account would leave these workspaces without an owner.
    #[error(
        "the account is the only owner of {}; transfer ownership or have the workspace deleted first",
        super::SolelyOwnedWorkspace::names(.0)
    )]
    AccountSoleOwner(Vec<super::SolelyOwnedWorkspace>),
    #[error(
        "the account is the billing contact of {}; hand billing over to someone else or close the billing account first",
        super::ErasureWorkspace::names(.0)
    )]
    AccountBillingContact(Vec<super::ErasureWorkspace>),
    #[error("a role needs at least one permission")]
    RolePermissionsRequired,
    #[error("a saved search with this name already exists")]
    SavedSearchNameTaken,
    #[error("confirm the catalog reset with the workspace's login identifier")]
    CatalogResetNotConfirmed,
    #[error("attribute can only be edited in the default context")]
    DefaultContextOnly,
    #[error("attribute does not belong to the record blueprint version")]
    AttributeNotApplicable,
    #[error(
        "reusable attribute namespace and code must each contain only ASCII letters, numbers, hyphens, and underscores"
    )]
    InvalidReusableAttributeCode,
    #[error("invalid reusable attribute definition: {0}")]
    InvalidReusableAttributeDefinition(String),
    #[error(
        "reusable attribute revisions must be published before they can be attached or added to a group"
    )]
    ReusableAttributeNotPublished,
    #[error("the record already has an attachment for this reusable attribute definition")]
    ReusableAttributeAlreadyAttached,
    #[error("file attribute policy is invalid")]
    InvalidFilePolicy,
    #[error("file attribute is read-only")]
    FileAttributeReadonly,
    #[error(
        "attribute '{attribute}' is generated when the record is created and cannot be written"
    )]
    GeneratedAttributeReadonly { attribute: String },
    #[error("attribute '{attribute}' is a balance that only movement records change")]
    BalanceAttributeReadonly { attribute: String },
    #[error(
        "attribute '{attribute}' lists the records that are part of this one and cannot be written; write those records instead"
    )]
    OwnedRecordsReadonly { attribute: String },
    #[error(
        "relationship '{attribute}' makes the record part of the record it links to and cannot move it to another"
    )]
    OwnedRecordMoved { attribute: String },
    #[error("the record owns more than {max_records} records, more than one read includes")]
    OwnedRecordsExceeded { max_records: usize },
    #[error("attribute '{attribute}' is set by the record's movement and cannot be written")]
    MovementAttributeReadonly { attribute: String },
    #[error(
        "the movement would leave balance '{}' at {} on record {}, below its minimum {}",
        .0.attribute,
        .0.available - .0.requested,
        .0.record_id,
        .0.minimum
    )]
    BalanceBelowMinimum(Box<BalanceShortage>),
    #[error("no '{blueprint}' record has the movement's '{key}' key values")]
    MovementTargetMissing { blueprint: String, key: String },
    #[error("movement quantity '{attribute}' must be a number greater than zero")]
    MovementQuantityInvalid { attribute: String },
    #[error(
        "movement factor '{attribute}' of the linked record must be a number greater than zero"
    )]
    MovementFactorInvalid { attribute: String },
    #[error(
        "attribute '{attribute}' was applied by the record's movement and cannot change; reverse the record instead"
    )]
    MovementImmutable { attribute: String },
    #[error(
        "attribute '{attribute}' is part of the key movements find this record by and cannot change"
    )]
    MovementTargetKeyImmutable { attribute: String },
    #[error("attribute '{attribute}' cannot change because other records link to this record")]
    ReferencedValueLocked { attribute: String },
    #[error("a movement record cannot be deleted; reverse it instead")]
    MovementRecordUndeletable,
    #[error("the record still holds {balance} in balance '{attribute}' and cannot be deleted")]
    BalanceRecordNotEmpty {
        attribute: String,
        balance: rust_decimal::Decimal,
    },
    #[error("record {record_id} has no applied movement to reverse")]
    MovementNotApplied { record_id: Uuid },
    #[error("record {order_id} already applied its lines' movements, so its lines cannot change")]
    MovementLinesLocked { order_id: Uuid },
    #[error("a transition applies the movements of at most {limit} lines")]
    MovementLinesExceeded { limit: usize },
    #[error("record {record_id} is already reversed by record {reversed_by}")]
    MovementAlreadyReversed { record_id: Uuid, reversed_by: Uuid },
    #[error("record {record_id} reverses another record and cannot itself be reversed")]
    MovementReversalOfReversal { record_id: Uuid },
    #[error("attribute '{attribute}' of a reversal must match the record it reverses")]
    MovementReversalMismatch { attribute: String },
    #[error(
        "attribute '{attribute}' does not match '{key_attribute}' of the picked movement target {record_id}"
    )]
    MovementTargetMismatch {
        attribute: String,
        key_attribute: String,
        record_id: Uuid,
    },
    #[error(
        "the sequence's next value is already {current}; it can only be raised, not set to {requested}"
    )]
    GeneratedSequenceNotRaised { current: i64, requested: i64 },
    /// Counters are keyed by period, so a new `reset` would restart numbering
    /// and hand out numbers that earlier revisions already issued.
    #[error(
        "generated attribute '{attribute}' resets {previous} in an earlier revision and cannot reset {requested}"
    )]
    GeneratedResetChanged {
        attribute: String,
        previous: attricat_domain::attribute_options::SequenceReset,
        requested: attricat_domain::attribute_options::SequenceReset,
    },
    #[error("invalid generated sequence request: {0}")]
    InvalidGeneratedSequence(String),
    #[error("file references changed; refresh and try again")]
    FileReferencesChanged,
    #[error("file references must be unique existing attachments in an allowed order")]
    InvalidFileReferences,
    #[error("file count is incompatible with the attribute cardinality")]
    FileCardinality,
    /// The file waits for its malware scan; nothing may use it until the
    /// scanner finds it clean.
    #[error("the file is still being checked for malware; try again shortly")]
    FileScanPending { file_id: Uuid },
    /// The malware scanner found the file infected; it is never served.
    #[error("the file was rejected because malware was found in it")]
    FileInfected { file_id: Uuid },
    #[error("provide exactly one of attribute_id or attribute_code")]
    InvalidAttributeSelector,
    #[error("invalid page: {0}")]
    InvalidPage(String),
    #[error("attribute kind does not match the supplied value")]
    AttributeKindMismatch,
    #[error("value does not match the attribute type")]
    AttributeValueTypeMismatch,
    #[error(
        "value for attribute '{attribute}' does not match its schema at '{instance_path}': {message}"
    )]
    AttributeValueSchemaMismatch {
        attribute: String,
        instance_path: String,
        message: String,
    },
    #[error(
        "resolved record values for context '{context}' do not match the record schema at '{instance_path}': {message}"
    )]
    RecordSchemaMismatch {
        context: String,
        instance_path: String,
        message: String,
    },
    #[error("record checks failed: {}", summarize_violations(.0))]
    RecordCheckFailed(Vec<CheckViolation>),
    #[error("status transition conditions are not met: {}", summarize_violations(.0))]
    TransitionConditionsUnmet(Vec<CheckViolation>),
    #[error("enforcing rules are violated: {}", summarize_violations(.0))]
    RuleViolation(Vec<CheckViolation>),
    #[error("publication to '{context}' is blocked by failing checks: {}", summarize_violations(.violations))]
    PublicationChecksFailed {
        context: String,
        violations: Vec<CheckViolation>,
    },
    #[error("an enforcing rule needs a completed dry run of this revision before it is enabled")]
    RuleDryRunRequired,
    #[error(
        "the latest dry run stopped at its candidate limit before checking every record; enable with accept_existing_violations to accept the records it did not check"
    )]
    RuleDryRunTruncated(i64),
    #[error(
        "the latest dry run found {0} existing violations; fix them or enable with accept_existing_violations"
    )]
    RuleHasExistingViolations(i64),
    #[error("stored attribute value does not match its attribute type")]
    InvalidStoredAttributeValue,
    #[error("relationship target does not match the attribute target blueprint")]
    RelationshipTargetTypeMismatch,
    #[error("one-to-one relationship cardinality conflict for '{attribute}'")]
    RelationshipCardinalityConflict {
        attribute: String,
        context_id: Option<Uuid>,
        source_record_id: Uuid,
        target_record_id: Uuid,
        conflicting_source_record_id: Option<Uuid>,
    },
    #[error(
        "unique key '{key}' already has values {values} on record {conflicting_record_id} in context '{context}'"
    )]
    UniqueKeyConflict {
        key: String,
        context: String,
        /// Boxed: a `Value` keeps its key order, which would make every
        /// `RepositoryError` this variant's size.
        values: Box<Value>,
        conflicting_record_id: Uuid,
    },
    #[error(
        "{total} unique key value(s) are already shared by more than one record; resolve the duplicates first: {}",
        structural_constraints::describe_duplicates(.duplicates)
    )]
    UniqueKeyDuplicates {
        duplicates: Vec<UniqueKeyDuplicate>,
        total: usize,
    },
    #[error(
        "relationship '{attribute}' would create a cycle: {}",
        .path.iter().map(Uuid::to_string).collect::<Vec<_>>().join(" -> ")
    )]
    RelationshipCycle { attribute: String, path: Vec<Uuid> },
    #[error(
        "existing '{attribute}' relationships contain {} cycle(s) and {} records with more than one parent; resolve them before publishing: {}",
        .cycles.len(),
        .multiple_parents.len(),
        structural_constraints::describe_hierarchy_violations(.cycles, .multiple_parents)
    )]
    RelationshipHierarchyViolations {
        attribute: String,
        cycles: Vec<Vec<Uuid>>,
        multiple_parents: Vec<Uuid>,
    },
    #[error("invalid record batch: {0}")]
    InvalidRecordBatch(String),
    #[error("record {0} already exists")]
    RecordIdTaken(Uuid),
    #[error("{0}")]
    CsvUnreadable(super::record_imports::CsvProblem),
    #[error("the search finds more than {max} records; narrow it to export them")]
    CsvExportTooLarge { max: usize },
    #[error("the search finds more than {max} records; narrow it first")]
    ExtensionRunSearchTooLarge { max: usize },
    #[error("invalid record import: {0}")]
    InvalidRecordImport(String),
    #[error("the import is {0}, so it cannot do that now")]
    RecordImportState(attricat_domain::model::RecordImportStatus),
    #[error(
        "a copy of a {blueprint_code} record leaves out unique key values that the record schema requires: {}; create the record instead",
        .attributes.join(", ")
    )]
    DuplicateNeedsUniqueValues {
        /// The blueprint of the record, or of an owned record, that cannot
        /// be copied.
        blueprint_code: String,
        attributes: Vec<String>,
    },
    #[error("records of blueprint {blueprint_code} cannot be duplicated: it declares no duplicate")]
    DuplicateDisabled { blueprint_code: String },
    #[error(
        "a duplicate takes values only for the unique key attributes its copy leaves out, not for {attribute_code}"
    )]
    DuplicateValueNotAccepted { attribute_code: String },
    #[error(
        "the duplicate would copy owned records the caller cannot read: {}",
        .blueprint_codes.join(", ")
    )]
    DuplicateOwnedRecordsForbidden { blueprint_codes: Vec<String> },
    #[error(
        "copying these owned records would post their movements again, or leave them posted without one: {}",
        .blueprint_codes.join(", ")
    )]
    DuplicateOwnedMovementsApplied { blueprint_codes: Vec<String> },
    #[error(
        "a duplicate copies at most {max_records} owned records, at most {max_depth} levels deep"
    )]
    DuplicateOwnedRecordsExceeded {
        max_records: usize,
        max_depth: usize,
    },
    #[error("batch operation {index} failed; no changes were applied: {source}")]
    RecordBatchOperationFailed {
        index: usize,
        record_id: Option<Uuid>,
        source: Box<RepositoryError>,
    },
    #[error("record preview must be a JSON object organized by context")]
    InvalidPreview,
    #[error(
        "record relationship preview exceeds the expansion limit; reduce relationship depth or item limit"
    )]
    PreviewExpansionLimit,
    #[error("hierarchy field must be a self-targeting relationship")]
    InvalidHierarchyRelationship,
    #[error("invalid blueprint definition: {0}")]
    InvalidBlueprintDefinition(String),
    /// A search query term, selector or path the search syntax rejects.
    #[error("{0}")]
    InvalidSearchQuery(String),
    /// A page cursor that is malformed or belongs to another sort; the client
    /// should search again from the first page.
    #[error("{0}")]
    InvalidSearchCursor(String),
    /// A search plan broke an invariant its resolution guarantees.
    #[error("search invariant failed: {0}")]
    SearchInvariant(String),
    /// The target blueprints a relationship path passes through declare one
    /// of its segments with different value types or targets.
    #[error("{0}")]
    RelationshipPathConflict(attricat_validation::relationship_path::PathConflict),
    /// A search or filter path reaches back from the searched blueprint
    /// through `blueprint`, which has several relationships to it, so the
    /// path does not say which one to follow.
    #[error(
        "'{path}' is ambiguous: blueprint '{blueprint}' links to '{target}' through several relationships ({})",
        relationships.join(", ")
    )]
    AmbiguousReverseRelationship {
        path: String,
        blueprint: String,
        target: String,
        relationships: Vec<String>,
    },
    /// A relationship filter's `match` is not one of the supported modes.
    #[error("relationship_filters.match must be one of {}; got '{value}'", allowed.join(", "))]
    InvalidRelationshipMatch {
        field: String,
        value: String,
        allowed: Vec<&'static str>,
    },
    #[error("{0}")]
    InvalidSolutionPackPlan(String),
    #[error("solution-pack asset storage is unavailable")]
    SolutionPackAssetStorageUnavailable,
    #[error("solution-pack plan is not ready to apply")]
    SolutionPackPlanNotReady,
    #[error("solution-pack plan has expired")]
    SolutionPackPlanExpired,
    #[error("solution-pack plan preconditions no longer match the workspace")]
    SolutionPackPlanStale,
    #[error("solution-pack presentation asset object integrity failed")]
    SolutionPackAssetObjectIntegrityFailed,
    #[error("solution-pack application is invalid and cannot be resumed")]
    SolutionPackApplicationInvalid,
    #[error("solution-pack application failed: {0}")]
    SolutionPackApplicationFailed(String),
    /// The operator asked for a pack this installation does not offer.
    #[error("solution pack '{pack_id}' is not in this installation's catalog")]
    SolutionPackNotInCatalog { pack_id: String },
    /// The workspace already holds another operator install: a different
    /// pack, or the same pack with another sample-data choice.
    #[error(
        "the workspace already has solution pack '{pack_id}' (install {install_id}); one workspace takes one operator install"
    )]
    SolutionPackInstallConflict {
        install_id: Uuid,
        pack_id: String,
        include_sample_data: bool,
    },
    /// The pack's plan for this workspace has conflicts or unmet requirements.
    #[error("solution pack plan {plan_id} has blocking findings")]
    SolutionPackInstallBlocked {
        plan_id: Uuid,
        /// Boxed for the same reason as `UniqueKeyConflict::values`.
        findings: Box<Value>,
    },
    #[error("the official registry is unavailable")]
    SolutionPackRegistryUnavailable,
    #[error(
        "the official registry offers no release of solution pack '{pack_id}' that this server can install"
    )]
    SolutionPackNotOffered { pack_id: String },
    #[error("the release of solution pack '{pack_id}' is not the one the registry reviewed")]
    SolutionPackReleaseMismatch { pack_id: String },
    #[error("an extension the solution pack needs cannot be installed: {0}")]
    SolutionPackExtensionUnusable(String),
    #[error("another solution pack is being installed in this workspace")]
    SolutionPackInstallActive,
    #[error("the solution pack install is not waiting to be started")]
    SolutionPackInstallNotStartable,
    #[error("solution pack '{pack_id}' installs extensions that must be reviewed first")]
    SolutionPackInstallReviewNeeded { pack_id: String },
    #[error("the person who started the install may no longer manage solution packs")]
    SolutionPackInstallForbidden,
    #[error("the solution pack was already undone")]
    SolutionPackAlreadyUndone,
    #[error("the workspace uses the solution pack: {}", .0.join(", "))]
    SolutionPackUndoBlocked(Vec<String>),
    #[error("the workspace changed since the undo was reviewed")]
    SolutionPackUndoChanged,
    #[error("global relationship search exceeded its {dimension} budget")]
    RelationshipSearchBudgetExceeded { dimension: &'static str },
    #[error("global relationship search exceeded its PostgreSQL statement timeout")]
    RelationshipSearchTimedOut,
    #[error("the definition is identical to version {version} of this blueprint")]
    BlueprintRevisionUnchanged { version: i64 },
    #[error("the definition is identical to version {version} of this rule")]
    RuleRevisionUnchanged { version: i64 },
    #[error("this rule changed since it was loaded; its current revision is {version}")]
    StaleRule { version: i64 },
    #[error("the {0} code is already in use")]
    CodeTaken(CodedResource),
    #[error("invalid team: {0}")]
    InvalidTeam(String),
    #[error("invalid agent settings: {0}")]
    InvalidAgentSettings(String),
    #[error("invalid tag colors: {0}")]
    InvalidTagColors(String),
    #[error("invalid Explore navigation: {0}")]
    InvalidExploreNavigation(String),
    #[error("invalid workflow definition: {0}")]
    InvalidWorkflowDefinition(String),
    #[error("invalid rule definition: {0}")]
    InvalidRuleDefinition(String),
    #[error("invalid publication channel: {0}")]
    InvalidPublicationChannel(String),
    #[error("rule is not enabled; enable it first, or start a dry run")]
    RuleNotEnabled,
    #[error("workflow revision must be published before it can be enabled")]
    WorkflowNotPublished,
    #[error("workflow has no enabled revision to run; enable it first")]
    WorkflowNotEnabled,
    #[error("blueprint revision is not published")]
    BlueprintNotPublished,
    /// The blueprint is archived: it takes no new records and cannot become
    /// a relationship target or owner again until it is restored.
    #[error("blueprint '{0}' is archived")]
    BlueprintArchived(String),
    /// Published blueprints still relate to or own records of this one.
    #[error("blueprint is still used by: {}", .0.join(", "))]
    BlueprintInUse(Vec<String>),
    #[error("record is already on the latest blueprint revision")]
    RecordBlueprintCurrent,
    #[error("the latest blueprint revision changed; refresh the migration preview")]
    MigrationTargetChanged,
    #[error("migration does not apply to this record")]
    MigrationNotApplicable,
    #[error("this blueprint revision is not eligible for safe automatic migration")]
    BlueprintMigrationNotSafe,
    #[error("migration needs resolutions for: {}", .0.join(", "))]
    MigrationNeedsResolution(Vec<String>),
    #[error("invalid agent state: {0}")]
    InvalidAgentState(&'static str),
    #[error("invalid extension: {0}")]
    InvalidExtension(String),
    #[error("invalid extension lifecycle transition: {0}")]
    InvalidExtensionTransition(&'static str),
    #[error("extension is already installed")]
    ExtensionAlreadyInstalled,
    /// The workspace's extension allowlist leaves this extension out.
    #[error("extension '{0}' is not on this workspace's extension allowlist")]
    ExtensionNotAllowed(String),
    /// The operator turned agents off for the workspace.
    #[error("agents are turned off for this workspace")]
    AgentsDisabled,
    #[error("invalid workspace controls: {0}")]
    InvalidWorkspaceControls(String),
    /// Sample accounts and resets are for demo workspaces only.
    #[error("the workspace is not a demo; turn demo on in its controls first")]
    WorkspaceNotDemo,
    /// Demo stays on while the workspace publishes sample sign-ins.
    #[error("withdraw the workspace's sample accounts before turning demo off")]
    DemoSampleAccountsExist,
    /// The address belongs to another workspace's member, or is invited
    /// there, so it cannot become a sample account here.
    #[error("{0} already belongs to another workspace")]
    SampleAccountTaken(String),
    /// An operator solution-pack install is still applying.
    #[error("solution pack install {0} is still running; wait for it or abandon it")]
    SolutionPackInstallRunning(Uuid),
    #[error("the file for this action is no longer available; choose it again")]
    ExtensionInputFileUnavailable,
    /// A grant of a host permission named no destination, or not the one
    /// its rule and the configuration resolve to now (`None` when the
    /// configuration names no usable one).
    #[error(
        "host permission '{host_permission_id}' must be approved for the destination it reaches now"
    )]
    ExtensionDestinationMismatch {
        host_permission_id: String,
        destination: Option<String>,
    },
    /// A required host permission's approved destination is not the one it
    /// reaches now, so the extension cannot be enabled.
    #[error("host permission '{host_permission_id}' needs its destination approved again")]
    ExtensionDestinationUnapproved {
        host_permission_id: String,
        destination: Option<String>,
    },
    #[error("{0}")]
    ExportMappingConflict(String),
    #[error("invalid domain event: {0}")]
    InvalidDomainEvent(#[from] crate::domain_events::EventContractError),
    #[error("publication context is not an enabled channel")]
    PublicationChannelDisabled,
    #[error("a revision with more than {max} records cannot be published at once")]
    BulkPublishTooLarge { max: usize },
    #[error("an authenticated user is required to publish a record")]
    PublicationActorRequired,
    #[error("requested token permissions are not available to the current user")]
    TokenPermissionsUnavailable,
    #[error("an approval decision has already been recorded")]
    ApprovalAlreadyDecided,
    #[error(transparent)]
    Database(#[from] sqlx::Error),
    #[error(transparent)]
    Task(#[from] tasks::TaskError),
}

/// PostgreSQL's `deadlock_detected`.
const DEADLOCK_DETECTED: &str = "40P01";
/// PostgreSQL's `character_not_in_repertoire`, for a NUL in a text value.
const CHARACTER_NOT_IN_REPERTOIRE: &str = "22021";
/// PostgreSQL's `untranslatable_character`, for a NUL inside a JSON value.
const UNTRANSLATABLE_CHARACTER: &str = "22P05";

impl RepositoryError {
    /// Whether the database aborted this transaction to break a deadlock, so
    /// nothing was written and the same work can run again.
    pub fn is_deadlock(&self) -> bool {
        match self {
            Self::Database(sqlx::Error::Database(error)) => {
                error.code().as_deref() == Some(DEADLOCK_DETECTED)
            }
            Self::RecordBatchOperationFailed { source, .. } => source.is_deadlock(),
            _ => false,
        }
    }

    /// Whether the database refused text holding a character it cannot store.
    /// Rust strings are valid UTF-8, so that is always a NUL.
    pub(super) fn is_unstorable_text(&self) -> bool {
        matches!(self, Self::Database(sqlx::Error::Database(error))
        if matches!(
            error.code().as_deref(),
            Some(CHARACTER_NOT_IN_REPERTOIRE | UNTRANSLATABLE_CHARACTER)
        ))
    }

    pub fn invalid_blueprint_definition(error: impl std::fmt::Display) -> Self {
        Self::InvalidBlueprintDefinition(error.to_string())
    }

    /// A relationship path that did not resolve: a conflict keeps its own
    /// error code, any other failure becomes `invalid`'s error.
    pub fn from_path_error(
        error: attricat_validation::relationship_path::PathError,
        invalid: impl FnOnce(attricat_validation::relationship_path::PathError) -> Self,
    ) -> Self {
        match error {
            attricat_validation::relationship_path::PathError::Conflict(conflict) => {
                Self::RelationshipPathConflict(conflict)
            }
            error => invalid(error),
        }
    }
}

/// A movement refused because it would take a balance below its minimum.
#[derive(Debug)]
pub struct BalanceShortage {
    pub attribute: String,
    pub record_id: Uuid,
    /// The free balance before the movement: the balance less what its
    /// reservations hold.
    pub available: rust_decimal::Decimal,
    /// What the movement subtracts, or reserves.
    pub requested: rust_decimal::Decimal,
    pub minimum: rust_decimal::Decimal,
    /// The part of the balance reservations hold, when it has one.
    pub reserved: Option<rust_decimal::Decimal>,
}

/// A creation refused because the workspace reached a usage limit.
#[derive(Debug)]
pub struct UsageLimitReached {
    /// Records, or stored file bytes, before this write.
    pub used: i64,
    /// The limit the operator set.
    pub limit: i64,
    /// The most usage allows now: the limit plus the grace overage while the
    /// grace period lasts, otherwise the limit.
    pub allowed: i64,
    /// What this write would add.
    pub requested: i64,
    /// When the grace period ends or ended, once usage went past the limit.
    pub grace_ends_at: Option<chrono::DateTime<chrono::Utc>>,
}
