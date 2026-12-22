//! Workflows, rules, their runs and findings.

use super::*;

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize, schemars::JsonSchema)]
pub struct Workflow {
    pub id: Uuid,
    pub code: String,
    pub name: String,
    pub version: i64,
    pub status: crate::states::RevisionStatus,
    pub definition: String,
    pub definition_hash: String,
    pub compiled_plan: Value,
    pub published_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub enabled_version: Option<i64>,
    pub manual_enabled: bool,
}

#[derive(Clone, Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateWorkflow {
    pub definition: String,
}

/// Bounded manual workflow input: the target is an existing record and no caller payload is persisted.
#[derive(Clone, Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateManualWorkflowRun {
    pub record_id: Uuid,
    /// Client-generated opaque key. Reusing it retries the same durable run.
    pub idempotency_key: String,
}

/// A data quality rule of a blueprint: its current definition and whether it
/// runs. It applies to the records of every blueprint revision it fits.
#[derive(Clone, Debug, Deserialize, Serialize, schemars::JsonSchema)]
pub struct Rule {
    pub id: Uuid,
    pub blueprint_id: Uuid,
    pub context_id: Option<Uuid>,
    pub code: String,
    pub name: String,
    /// The current revision.
    pub version: i64,
    pub definition: String,
    pub definition_hash: String,
    pub compiled_plan: Value,
    pub enabled: bool,
    /// When the rule was created.
    pub created_at: DateTime<Utc>,
    /// When the current revision was saved.
    pub updated_at: DateTime<Utc>,
}

/// A rule with the blueprint revisions it does not apply to: the latest
/// published revision and those with live records.
#[derive(Clone, Debug, Serialize, schemars::JsonSchema)]
pub struct RuleDetails {
    #[serde(flatten)]
    pub rule: Rule,
    pub not_applicable: Vec<RevisionNotApplicable>,
    /// Its findings that are open, and those someone acknowledged, across
    /// the workspace. Left out where the reader may only read one record.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub open_findings: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub acknowledged_findings: Option<i64>,
}

/// A blueprint revision whose records a rule skips, and why.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, schemars::JsonSchema)]
pub struct RevisionNotApplicable {
    pub blueprint_version: i64,
    pub reason: crate::states::RuleInapplicability,
    pub message: String,
}

/// One saved definition of a rule, kept for its changelog.
#[derive(Clone, Debug, Deserialize, Serialize, schemars::JsonSchema)]
pub struct RuleRevision {
    pub rule_id: Uuid,
    pub version: i64,
    pub name: String,
    pub definition: String,
    pub definition_hash: String,
    /// Who saved it; `None` for revisions saved by automation or before
    /// authors were recorded.
    pub created_by_user_id: Option<Uuid>,
    pub created_at: DateTime<Utc>,
}

#[derive(Clone, Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateRule {
    pub blueprint_id: Uuid,
    pub context_id: Option<Uuid>,
    pub definition: String,
}

/// A changed definition for a rule, saved as its new current revision.
#[derive(Clone, Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UpdateRule {
    pub definition: String,
    /// The revision this definition was edited from. A save from any other
    /// current revision is refused, so it can't silently replace a newer one.
    #[serde(default)]
    pub expected_version: Option<i64>,
    /// Save an enforcing definition of an enabled rule although its completed
    /// dry run found existing violations, or stopped at the candidate cap.
    #[serde(default)]
    pub accept_existing_violations: bool,
}

#[derive(Clone, Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateManualRuleRun {
    pub record_id: Option<Uuid>,
    pub dry_run: bool,
    pub idempotency_key: String,
    /// An unsaved definition to dry-run instead of the current one, so an
    /// enforcing change can be checked before it is saved.
    #[serde(default)]
    pub definition: Option<String>,
}

/// Options for enabling a rule.
#[derive(Clone, Debug, Default, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EnableRule {
    /// Enable an enforcing rule although its completed dry run found
    /// existing violations. Those records cannot be saved until fixed.
    #[serde(default)]
    pub accept_existing_violations: bool,
}

#[derive(Clone, Debug, Serialize, schemars::JsonSchema)]
pub struct RuleRun {
    pub id: Uuid,
    pub rule_id: Uuid,
    pub rule_version: i64,
    /// The definition the run evaluated: the rule revision's, or for a dry
    /// run of an unsaved change, that change's.
    pub definition_hash: String,
    pub source: String,
    pub dry_run: bool,
    pub scope_record_id: Option<Uuid>,
    pub status: String,
    pub candidate_cursor: Option<Uuid>,
    pub candidates_evaluated: i64,
    /// Candidates on a blueprint revision the rule does not apply to.
    pub candidates_skipped: i64,
    pub findings_created: i64,
    pub findings_resolved: i64,
    pub attempts: i32,
    pub last_error: Option<String>,
    /// The run stopped at its candidate cap with candidates left unchecked.
    /// A truncated full dry run does not satisfy the dry-run gate on its own.
    pub truncated: bool,
    pub completed_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

/// A record a dry run would flag, with what it would report.
#[derive(Clone, Debug, Serialize, schemars::JsonSchema)]
pub struct RuleDryRunFailure {
    pub record_id: Uuid,
    pub message: String,
    pub evidence: Value,
}

/// A run with, for a dry run, the first records it would flag.
#[derive(Clone, Debug, Serialize, schemars::JsonSchema)]
pub struct RuleRunDetails {
    #[serde(flatten)]
    pub run: RuleRun,
    /// Up to the sample limit, in the order the run checked them. A dry run
    /// that flags more reports them in `findings_created` only.
    pub dry_run_failures: Vec<RuleDryRunFailure>,
}

#[derive(Clone, Debug, Serialize, schemars::JsonSchema)]
pub struct RuleFinding {
    pub id: Uuid,
    pub rule_id: Uuid,
    pub rule_version: i64,
    pub record_id: Uuid,
    pub context_id: Option<Uuid>,
    pub severity: String,
    pub message: String,
    pub evidence: Value,
    pub state: String,
    pub acknowledged_at: Option<DateTime<Utc>>,
    pub resolved_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}
