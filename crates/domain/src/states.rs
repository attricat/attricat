//! Stored lifecycle states. Each enum lists the values its table's `CHECK`
//! constraint allows.

crate::code_enum! {
    /// How a browser session's user proved who they are.
    pub enum SessionAuthMethod (UnknownSessionAuthMethod: "session auth method") {
        LocalPassword => "local_password",
        Oidc => "oidc",
    }
}

crate::code_enum! {
    /// What the person in the browser decided about a command-line login.
    pub enum CliLoginDecision (UnknownCliLoginDecision: "CLI login decision") {
        Approved => "approved",
        Denied => "denied",
    }
}

crate::code_enum! {
    /// Who may sign in to a workspace with a password once it has a provider.
    pub enum PasswordSignIn (UnknownPasswordSignIn: "password sign-in") {
        All => "all",
        /// Owners keep a password as the way back in if the provider fails.
        Owners => "owners",
    }
}

crate::code_enum! {
    /// Whether an installed extension runs in its workspace.
    pub enum ExtensionState (UnknownExtensionState: "extension state") {
        Disabled => "disabled",
        Enabled => "enabled",
        /// Stopped after a failure. Re-enabling revalidates the installed
        /// release and its configuration.
        Quarantined => "quarantined",
    }
}

crate::code_enum! {
    /// Where applying a solution-pack plan stands.
    pub enum SolutionPackApplicationState (UnknownSolutionPackApplicationState: "solution pack application state") {
        Running => "running",
        Completed => "completed",
        Failed => "failed",
        /// Permanently invalidated; it cannot resume.
        Invalid => "invalid",
        /// A resumable sample-data application stopped by an operator or at
        /// its resumability deadline.
        Abandoned => "abandoned",
        /// What it created was removed again.
        Undone => "undone",
    }
}

crate::code_enum! {
    /// Where one step of a solution-pack application stands.
    pub enum SolutionPackStepState (UnknownSolutionPackStepState: "solution pack step state") {
        Pending => "pending",
        Completed => "completed",
        Failed => "failed",
    }
}

crate::code_enum! {
    /// Where a solution pack came from.
    pub enum SolutionPackSourceKind (UnknownSolutionPackSourceKind: "solution pack source kind") {
        /// An archive uploaded with the request.
        LocalArchive => "local_archive",
        /// A release the official registry lists.
        Registry => "registry",
    }
}

crate::code_enum! {
    /// Where installing a registry pack and its prerequisites stands.
    pub enum SolutionPackInstallState (UnknownSolutionPackInstallState: "solution pack install state") {
        /// Planned and waiting for someone to start it.
        Review => "review",
        Queued => "queued",
        Running => "running",
        Completed => "completed",
        /// Stopped by a failure; starting it again resumes it.
        Failed => "failed",
    }
}

crate::code_enum! {
    /// Where one pack of an install stands.
    pub enum SolutionPackInstallPackState (UnknownSolutionPackInstallPackState: "solution pack install pack state") {
        Pending => "pending",
        Installing => "installing",
        Completed => "completed",
        /// Something else installed the pack first, so this install left it.
        Skipped => "skipped",
        Failed => "failed",
        /// Installed, and removed again since.
        Undone => "undone",
    }
}

crate::code_enum! {
    /// Where one record's migration to a newer blueprint revision stands.
    pub enum RecordMigrationStatus (UnknownRecordMigrationStatus: "record migration status") {
        /// The preview found no issues; the migration can apply as is.
        Ready => "ready",
        NeedsInput => "needs_input",
        Blocked => "blocked",
        /// Reserved by a migration batch and not yet previewed.
        Pending => "pending",
        Migrating => "migrating",
        Migrated => "migrated",
        Failed => "failed",
        Skipped => "skipped",
        Superseded => "superseded",
    }
}

crate::code_enum! {
    /// Where an uploaded file stands. Only ready files are served.
    pub enum FileStatus (UnknownFileStatus: "file status") {
        Uploading => "uploading",
        /// Uploaded while a malware scanner is configured and waiting for
        /// it to find the file clean. Nothing may read, process or attach
        /// the file meanwhile.
        Scanning => "scanning",
        /// Accepted and waiting for the file worker, which renders image
        /// variants.
        Queued => "queued",
        Processing => "processing",
        Ready => "ready",
        Failed => "failed",
        /// The malware scanner found the file infected. Its objects are
        /// deleted and it is never served.
        Infected => "infected",
        Deleted => "deleted",
    }
}

crate::code_enum! {
    /// Where a rule finding stands. A re-check that no longer finds the
    /// problem resolves it.
    pub enum RuleFindingState (UnknownRuleFindingState: "rule finding state") {
        Open => "open",
        /// Seen by someone who manages rules; it stays until resolved.
        Acknowledged => "acknowledged",
        Resolved => "resolved",
    }
}

crate::code_enum! {
    /// How prominently a rule finding is reported, least severe first.
    pub enum RuleFindingSeverity (UnknownRuleFindingSeverity: "rule finding severity") {
        Info => "info",
        Warning => "warning",
        Error => "error",
        Critical => "critical",
    }
}

crate::code_enum! {
    /// Why a data quality rule does not apply to a blueprint revision. The
    /// rule skips that revision's records: no findings, no enforcement.
    pub enum RuleInapplicability (UnknownRuleInapplicability: "rule inapplicability") {
        /// The revision has no attribute that the rule names.
        AttributeMissing => "attribute_missing",
        /// An attribute that the rule names has a type the rule cannot check.
        AttributeTypeChanged => "attribute_type_changed",
        /// A guarded status transition names an attribute that is not a
        /// status, or a status code the attribute does not have.
        StatusChanged => "status_changed",
    }
}

crate::code_enum! {
    /// Records by their unresolved rule findings. Every record falls in
    /// exactly one.
    pub enum DataQualityFilter (UnknownDataQualityFilter: "data quality filter") {
        /// At least one open finding.
        Open => "open",
        /// Unresolved findings, every one acknowledged.
        Acknowledged => "acknowledged",
        /// No unresolved findings.
        Clean => "clean",
    }
}

crate::code_enum! {
    /// How a relationship filter with several selected records matches a
    /// record.
    #[derive(Default)]
    pub enum RelationshipMatch (UnknownRelationshipMatch: "relationship match") {
        /// The record links to at least one of the selected records.
        #[default]
        Any => "any",
        /// The record links to every selected record. Through a reverse hop,
        /// different linking records may cover different selected records.
        All => "all",
    }
}

crate::code_enum! {
    /// Whether a workspace membership grants access. Only active memberships
    /// are authorized.
    pub enum MembershipState (UnknownMembershipState: "membership state") {
        Active => "active",
        Inactive => "inactive",
    }
}

crate::code_enum! {
    /// Who sees a saved explorer search.
    pub enum SavedViewVisibility (UnknownSavedViewVisibility: "saved view visibility") {
        /// Only its owner.
        Private => "private",
        /// Every member of the workspace.
        Workspace => "workspace",
        /// Anyone given its link. Sharing a view state creates these; they
        /// cannot be named, listed or edited.
        Link => "link",
    }
}

impl SavedViewVisibility {
    /// The visibilities a person or agent chooses for a named saved search.
    pub const NAMED: [Self; 2] = [Self::Private, Self::Workspace];
}

crate::code_enum! {
    /// Whether a user may sign in at all, in any workspace.
    pub enum UserState (UnknownUserState: "user state") {
        Active => "active",
        Inactive => "inactive",
    }
}

crate::code_enum! {
    /// Where an agent run stands.
    pub enum AgentRunStatus (UnknownAgentRunStatus: "agent run status") {
        Queued => "queued",
        Running => "running",
        /// Paused until a person decides its pending tool calls.
        AwaitingApproval => "awaiting_approval",
        Completed => "completed",
        Failed => "failed",
        Cancelled => "cancelled",
        Skipped => "skipped",
    }
}

crate::code_enum! {
    /// The wire API an agent provider is spoken to with, recorded on each run.
    pub enum AgentProviderApi (UnknownAgentProviderApi: "agent provider API") {
        /// `POST /chat/completions`, which most OpenAI-compatible providers offer.
        ChatCompletions => "chat_completions",
        /// `POST /responses`, which reasoning models that cannot turn reasoning
        /// off need in order to call tools.
        Responses => "responses",
    }
}

impl AgentRunStatus {
    /// Whether the run has finished and its status will not change.
    pub const fn is_terminal(self) -> bool {
        matches!(
            self,
            Self::Completed | Self::Failed | Self::Cancelled | Self::Skipped
        )
    }
}

crate::code_enum! {
    /// Where one tool call of an agent run stands.
    pub enum AgentToolCallState (UnknownAgentToolCallState: "agent tool call state") {
        PendingApproval => "pending_approval",
        Approved => "approved",
        Rejected => "rejected",
        Completed => "completed",
        Failed => "failed",
    }
}

crate::code_enum! {
    /// Where a record's export to one destination stands, in the order the
    /// UI lists them. Saved Explorer searches filter by them too.
    pub enum ExportStatus (UnknownExportStatus: "export status") {
        Pending => "pending",
        Retrying => "retrying",
        Uncertain => "uncertain",
        Rejected => "rejected",
        Synced => "synced",
        /// The record was removed from the destination. A deleted record
        /// accepts only this commit.
        Withdrawn => "withdrawn",
    }
}

crate::code_enum! {
    /// Where a leased workflow, rule or extension operation run stands. Event
    /// deliveries use the same codes but are never cancelled.
    pub enum RunStatus (UnknownRunStatus: "run status") {
        Pending => "pending",
        Leased => "leased",
        Completed => "completed",
        DeadLetter => "dead_letter",
        Cancelled => "cancelled",
    }
}

impl RunStatus {
    /// Whether the run will not be leased again.
    pub const fn is_terminal(self) -> bool {
        matches!(self, Self::Completed | Self::DeadLetter | Self::Cancelled)
    }
}

crate::code_enum! {
    /// Whether a blueprint, reusable attribute, workflow or rule revision is
    /// still editable or published.
    pub enum RevisionStatus (UnknownRevisionStatus: "revision status") {
        Draft => "draft",
        Published => "published",
    }
}

crate::code_enum! {
    /// Where a file processing job stands.
    pub enum FileJobStatus (UnknownFileJobStatus: "file job status") {
        Queued => "queued",
        Running => "running",
        /// Failed an attempt and waits for its backoff before the next one.
        Retryable => "retryable",
        Completed => "completed",
        Failed => "failed",
    }
}

crate::code_enum! {
    /// What a file processing job does.
    pub enum FileJobKind (UnknownFileJobKind: "file job kind") {
        /// Records metadata and renders image variants.
        Metadata => "metadata",
        /// Extracts the text of a PDF, Word or Excel file.
        TextExtraction => "text_extraction",
        /// Deletes the objects of a file past its deletion grace.
        Purge => "purge",
        /// Scans a new upload for malware before anything else may use it.
        MalwareScan => "malware_scan",
    }
}

crate::code_enum! {
    /// Whether a file's text was extracted.
    pub enum FileTextExtractionStatus (UnknownFileTextExtractionStatus: "file text extraction status") {
        Ready => "ready",
        Failed => "failed",
    }
}

crate::code_enum! {
    /// Why a file has no extracted text.
    pub enum TextExtractionFailure (UnknownTextExtractionFailure: "text extraction failure") {
        Encrypted => "encrypted",
        /// A PDF of scanned pages without a text layer.
        NoTextLayer => "no_text_layer",
        TooLarge => "too_large",
        Malformed => "malformed",
        Unsupported => "unsupported",
        TimedOut => "timed_out",
    }
}

crate::code_enum! {
    /// Whether an extension connection can issue access tokens.
    pub enum ConnectionStatus (UnknownConnectionStatus: "connection status") {
        PendingAuthorization => "pending_authorization",
        Active => "active",
        Failed => "failed",
        Revoked => "revoked",
    }
}

crate::code_enum! {
    /// Where an extension operation's artifact upload stands.
    pub enum ArtifactState (UnknownArtifactState: "artifact state") {
        Incomplete => "incomplete",
        Completed => "completed",
        Aborted => "aborted",
    }
}

crate::code_enum! {
    /// The outcome of one target record of a workflow action that updates
    /// referencing records.
    pub enum WorkflowTargetStatus (UnknownWorkflowTargetStatus: "workflow target status") {
        Completed => "completed",
        /// Retried while the run retries.
        Failed => "failed",
        /// No longer referenced the trigger record when revisited.
        Skipped => "skipped",
    }
}

crate::code_enum! {
    /// The outcome of one extension event handler for one event.
    pub enum HandlerAttemptStatus (UnknownHandlerAttemptStatus: "handler attempt status") {
        Completed => "completed",
        /// Failed and due again at its next attempt time.
        Retrying => "retrying",
        /// Waiting out the handler's debounce window.
        Debouncing => "debouncing",
        /// A newer event for the same record replaced it.
        Superseded => "superseded",
        Rejected => "rejected",
        /// Out of attempts.
        Exhausted => "exhausted",
    }
}

impl HandlerAttemptStatus {
    /// Whether the handler is done with the event.
    pub const fn is_settled(self) -> bool {
        matches!(
            self,
            Self::Completed | Self::Superseded | Self::Rejected | Self::Exhausted
        )
    }
}

crate::code_enum! {
    /// Where an extension operation's brokered HTTP delivery stands.
    pub enum HttpDeliveryState (UnknownHttpDeliveryState: "HTTP delivery state") {
        /// Sent without a recorded response, so it may or may not have applied.
        Uncertain => "uncertain",
        Succeeded => "succeeded",
        Failed => "failed",
    }
}

crate::code_enum! {
    /// Where an extension operation's brokered HTTP exchange stands.
    pub enum HttpExchangeState (UnknownHttpExchangeState: "HTTP exchange state") {
        /// Sent without a recorded response, so it may or may not have applied.
        Uncertain => "uncertain",
        /// Answered; the response body, if any, is an input artifact.
        Completed => "completed",
        /// Answered with a body larger than the rule allows, which was not kept.
        TooLarge => "too_large",
    }
}

crate::code_enum! {
    /// Whether members can use a workspace, as the operator sees it.
    pub enum WorkspaceState (UnknownWorkspaceState: "workspace state") {
        Active => "active",
        /// Nobody can sign in or use it, and its background work waits.
        Suspended => "suspended",
        /// Suspended for good: its data is being deleted.
        Deleting => "deleting",
    }
}

crate::code_enum! {
    /// Where a full workspace export stands.
    pub enum WorkspaceExportStatus (UnknownWorkspaceExportStatus: "workspace export status") {
        /// Waiting for a worker.
        Queued => "queued",
        /// A worker is writing the archive.
        Running => "running",
        /// The archive can be downloaded until it expires.
        Ready => "ready",
        Failed => "failed",
        /// The retention period ended and the archive was deleted.
        Expired => "expired",
    }
}

crate::code_enum! {
    /// Who started a workspace export.
    pub enum WorkspaceExportRequester (UnknownWorkspaceExportRequester: "workspace export requester") {
        /// A member of the workspace, through the API or the web app.
        Member => "member",
        /// The deployment's operator, through the operator API.
        Operator => "operator",
    }
}

crate::code_enum! {
    /// How far a workspace deletion has got.
    pub enum WorkspaceDeletionPhase (UnknownWorkspaceDeletionPhase: "workspace deletion phase") {
        /// Deleting the workspace's rows, table by table.
        Rows => "rows",
        /// The rows are gone; deleting their stored objects.
        Objects => "objects",
        Completed => "completed",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_round_trip_and_are_unique() {
        crate::codes::assert_codes_round_trip(
            ExtensionState::ALL,
            ExtensionState::as_str,
            ExtensionState::parse,
        );
        crate::codes::assert_codes_round_trip(
            SolutionPackApplicationState::ALL,
            SolutionPackApplicationState::as_str,
            SolutionPackApplicationState::parse,
        );
        crate::codes::assert_codes_round_trip(
            SolutionPackStepState::ALL,
            SolutionPackStepState::as_str,
            SolutionPackStepState::parse,
        );
        crate::codes::assert_codes_round_trip(
            SolutionPackSourceKind::ALL,
            SolutionPackSourceKind::as_str,
            SolutionPackSourceKind::parse,
        );
        crate::codes::assert_codes_round_trip(
            SolutionPackInstallState::ALL,
            SolutionPackInstallState::as_str,
            SolutionPackInstallState::parse,
        );
        crate::codes::assert_codes_round_trip(
            SolutionPackInstallPackState::ALL,
            SolutionPackInstallPackState::as_str,
            SolutionPackInstallPackState::parse,
        );
        crate::codes::assert_codes_round_trip(
            RevisionStatus::ALL,
            RevisionStatus::as_str,
            RevisionStatus::parse,
        );
        crate::codes::assert_codes_round_trip(RunStatus::ALL, RunStatus::as_str, RunStatus::parse);
        crate::codes::assert_codes_round_trip(
            HttpDeliveryState::ALL,
            HttpDeliveryState::as_str,
            HttpDeliveryState::parse,
        );
        crate::codes::assert_codes_round_trip(
            HttpExchangeState::ALL,
            HttpExchangeState::as_str,
            HttpExchangeState::parse,
        );
        crate::codes::assert_codes_round_trip(
            HandlerAttemptStatus::ALL,
            HandlerAttemptStatus::as_str,
            HandlerAttemptStatus::parse,
        );
        crate::codes::assert_codes_round_trip(
            FileJobStatus::ALL,
            FileJobStatus::as_str,
            FileJobStatus::parse,
        );
        crate::codes::assert_codes_round_trip(
            FileJobKind::ALL,
            FileJobKind::as_str,
            FileJobKind::parse,
        );
        crate::codes::assert_codes_round_trip(
            FileTextExtractionStatus::ALL,
            FileTextExtractionStatus::as_str,
            FileTextExtractionStatus::parse,
        );
        crate::codes::assert_codes_round_trip(
            TextExtractionFailure::ALL,
            TextExtractionFailure::as_str,
            TextExtractionFailure::parse,
        );
        crate::codes::assert_codes_round_trip(
            ConnectionStatus::ALL,
            ConnectionStatus::as_str,
            ConnectionStatus::parse,
        );
        crate::codes::assert_codes_round_trip(
            ArtifactState::ALL,
            ArtifactState::as_str,
            ArtifactState::parse,
        );
        crate::codes::assert_codes_round_trip(
            WorkflowTargetStatus::ALL,
            WorkflowTargetStatus::as_str,
            WorkflowTargetStatus::parse,
        );
        crate::codes::assert_codes_round_trip(
            RecordMigrationStatus::ALL,
            RecordMigrationStatus::as_str,
            RecordMigrationStatus::parse,
        );
        crate::codes::assert_codes_round_trip(
            FileStatus::ALL,
            FileStatus::as_str,
            FileStatus::parse,
        );
        crate::codes::assert_codes_round_trip(
            RuleFindingState::ALL,
            RuleFindingState::as_str,
            RuleFindingState::parse,
        );
        crate::codes::assert_codes_round_trip(
            RuleFindingSeverity::ALL,
            RuleFindingSeverity::as_str,
            RuleFindingSeverity::parse,
        );
        crate::codes::assert_codes_round_trip(
            RuleInapplicability::ALL,
            RuleInapplicability::as_str,
            RuleInapplicability::parse,
        );
        crate::codes::assert_codes_round_trip(
            DataQualityFilter::ALL,
            DataQualityFilter::as_str,
            DataQualityFilter::parse,
        );
        crate::codes::assert_codes_round_trip(
            RelationshipMatch::ALL,
            RelationshipMatch::as_str,
            RelationshipMatch::parse,
        );
        crate::codes::assert_codes_round_trip(
            MembershipState::ALL,
            MembershipState::as_str,
            MembershipState::parse,
        );
        crate::codes::assert_codes_round_trip(
            AgentRunStatus::ALL,
            AgentRunStatus::as_str,
            AgentRunStatus::parse,
        );
        crate::codes::assert_codes_round_trip(
            AgentToolCallState::ALL,
            AgentToolCallState::as_str,
            AgentToolCallState::parse,
        );
        crate::codes::assert_codes_round_trip(
            ExportStatus::ALL,
            ExportStatus::as_str,
            ExportStatus::parse,
        );
        crate::codes::assert_codes_round_trip(
            WorkspaceState::ALL,
            WorkspaceState::as_str,
            WorkspaceState::parse,
        );
        crate::codes::assert_codes_round_trip(
            WorkspaceExportStatus::ALL,
            WorkspaceExportStatus::as_str,
            WorkspaceExportStatus::parse,
        );
        crate::codes::assert_codes_round_trip(
            WorkspaceExportRequester::ALL,
            WorkspaceExportRequester::as_str,
            WorkspaceExportRequester::parse,
        );
        crate::codes::assert_codes_round_trip(
            WorkspaceDeletionPhase::ALL,
            WorkspaceDeletionPhase::as_str,
            WorkspaceDeletionPhase::parse,
        );
    }
}
