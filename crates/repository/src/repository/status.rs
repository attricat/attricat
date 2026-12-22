use super::checks::{CheckScope, CheckTransition, enabled_rules, transition_unmet};
use super::record_values::{
    ContextNode, ContextTree, RecordState, RecordValues, attribute_codes, load_record,
    resolve_on_path,
};
use super::write_context::WriteContext;
use super::*;
use attricat_domain::attribute_options::ContextFallback;
use attricat_domain::canonical_json::canonical_json_sha256;
use attricat_domain::permissions::Permission;
use attricat_validation::status::{
    STATUS_KEY, StatusCoverage, TransitionRequirements, has_record_controls, status_approval,
    status_lock, status_option_labels, status_retention_days, transition_edges,
    transition_requirements, validate_status_transition,
};
use chrono::Utc;
use std::collections::BTreeSet;

mod approvals;
mod locks;

pub use approvals::{ApprovalCause, RECORD_CONTROL_PAGE_SIZE, RecordApproval};

/// A live status attribute of a record's blueprint revision or one of its
/// own additional attributes.
#[derive(Clone, Debug, sqlx::FromRow)]
struct StatusAttribute {
    id: Uuid,
    code: String,
    #[sqlx(rename = "value_schema")]
    schema: Value,
    /// `context_fallback` is not `none`.
    inherit: bool,
}

impl StatusAttribute {
    /// This attribute's effective change from `before` to `after` in `context`.
    fn change(&self, context: &ContextNode, before: Value, after: Value) -> StatusChange {
        StatusChange {
            attribute_code: self.code.clone(),
            schema: self.schema.clone(),
            context_id: context.id,
            context_code: context.code.clone(),
            before,
            after,
        }
    }
}

/// One effective status change in one context.
pub(super) struct StatusChange {
    pub(super) attribute_code: String,
    pub(super) schema: Value,
    pub(super) context_id: Uuid,
    pub(super) context_code: String,
    pub(super) before: Value,
    pub(super) after: Value,
}

impl StatusChange {
    pub(super) fn transition(&self) -> CheckTransition {
        CheckTransition {
            attribute_code: self.attribute_code.clone(),
            from: self.before.as_str().map(str::to_owned),
            to: self.after.as_str().map(str::to_owned),
        }
    }
}

/// How a row of `record_status_transitions` came about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TransitionKind {
    /// A write moved the status along a declared edge.
    Transition,
    /// Changed content voided an approval and moved to its `void_to` status.
    ApprovalVoid,
    /// An owner or administrator unlocked the status outside the declared
    /// transitions.
    Override,
}

impl TransitionKind {
    fn as_str(self) -> &'static str {
        match self {
            Self::Transition => "transition",
            Self::ApprovalVoid => "approval_void",
            Self::Override => "override",
        }
    }
}

/// The operation that wrote a status change.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TransitionOperation {
    /// A record edit: create, update, value append or removal, relationship
    /// or file change, workflow action or extension batch.
    #[default]
    Edit,
    /// A value restored from the record's history.
    HistoryRestore,
    /// A migration of the record to the latest blueprint revision.
    BlueprintMigration,
}

impl TransitionOperation {
    fn as_str(self) -> &'static str {
        match self {
            Self::Edit => "edit",
            Self::HistoryRestore => "history_restore",
            Self::BlueprintMigration => "blueprint_migration",
        }
    }
}

/// How the write that changed a status arrived.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TransitionChannel {
    /// A signed-in person's request.
    Person,
    /// A request authenticated with a personal API token.
    ApiToken,
    /// An agent's change, approved by its actor.
    Agent,
    /// A workflow action.
    Workflow,
    /// An extension command or event handler.
    Extension,
    /// Another event handler acting for the event's initiator.
    EventHandler,
    /// No identifiable actor.
    System,
}

impl TransitionChannel {
    fn as_str(self) -> &'static str {
        match self {
            Self::Person => "person",
            Self::ApiToken => "api_token",
            Self::Agent => "agent",
            Self::Workflow => "workflow",
            Self::Extension => "extension",
            Self::EventHandler => "event_handler",
            Self::System => "system",
        }
    }
}

/// Whether the current principal may take one declared edge, for the status control.
#[derive(Debug, serde::Serialize, schemars::JsonSchema)]
pub struct StatusTransitionAccess {
    pub attribute_code: String,
    pub from: Option<String>,
    pub to: Option<String>,
    pub code: Option<String>,
    pub allowed: bool,
    /// Stable error code the write would return: `status_transition_forbidden`,
    /// `status_separation_of_duties` or `transition_conditions_unmet`.
    pub denial_code: Option<super::ErrorCode>,
    pub denial_reason: Option<String>,
    /// An allowed edge whose separation of duties the caller would fail,
    /// overridden because they hold `records.unlock`.
    pub waives_separation: bool,
    /// Transition conditions and enforcing rules that the saved state plus
    /// this destination would not satisfy.
    pub unmet: Vec<super::CheckViolation>,
}

/// Leaves a locking status outside the declared transitions.
#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UnlockRecordStatus {
    pub attribute_code: String,
    /// The context whose status is unlocked; the default context when absent.
    pub context_id: Option<Uuid>,
    /// The status option to move to.
    pub to: String,
    pub expected_updated_at: DateTime<Utc>,
}

/// The record's saved preview projection, keyed by context code.
fn saved_preview(record: &Record) -> &Value {
    record.projections.get("preview").unwrap_or(&Value::Null)
}

/// Every context with the path its values are inherited along.
fn context_paths(tree: &ContextTree) -> Result<Vec<(&ContextNode, Vec<Uuid>)>, RepositoryError> {
    tree.nodes()
        .iter()
        .map(|context| Ok((context, tree.path(context.id, true)?)))
        .collect()
}

/// The effective value of `code` in the stored preview projection (keyed by
/// context code) for the context `path`.
fn effective_projection(
    projection: &Value,
    tree: &ContextTree,
    path: &[Uuid],
    inherit: bool,
    code: &str,
) -> Value {
    resolve_on_path(path, inherit, |context| {
        projection
            .get(tree.code(context))
            .and_then(|values| values.get(code))
    })
    .map(|(_, value)| value.clone())
    .unwrap_or(Value::Null)
}

/// The effective status changes that setting `attribute` to `after` in
/// `context` would make: that context's own change first, then each context
/// that inherits the value from it.
fn previewed_status_changes(
    projection: &Value,
    tree: &ContextTree,
    paths: &[(&ContextNode, Vec<Uuid>)],
    attribute: &StatusAttribute,
    context: &ContextNode,
    current: &Value,
    after: &Value,
) -> Vec<StatusChange> {
    let mut changes = vec![attribute.change(context, current.clone(), after.clone())];
    if !attribute.inherit {
        return changes;
    }
    // The projection with the context's own value set (or cleared).
    let mut written = match projection {
        Value::Object(values) => values.clone(),
        _ => serde_json::Map::new(),
    };
    let values = written
        .entry(context.code.clone())
        .or_insert_with(|| Value::Object(serde_json::Map::new()));
    if let Value::Object(values) = values {
        if after.is_null() {
            values.remove(&attribute.code);
        } else {
            values.insert(attribute.code.clone(), after.clone());
        }
    }
    let written = Value::Object(written);
    for (node, path) in paths {
        if node.id == context.id || !path.contains(&context.id) {
            continue;
        }
        let resolve = |projection| {
            effective_projection(projection, tree, path, attribute.inherit, &attribute.code)
        };
        let (before, after) = (resolve(projection), resolve(&written));
        if before != after {
            changes.push(attribute.change(node, before, after));
        }
    }
    changes
}

/// The resolved value of `code` for the context `path`, `None` when absent.
fn effective<'a>(record: &'a RecordValues, path: &[Uuid], code: &str) -> Option<&'a Value> {
    record.resolve(code, path).map(|direct| &direct.value)
}

/// An unlock may leave a locking status for any declared option, but never
/// clears the status.
fn validate_unlock_target(schema: &Value, after: &Value) -> Result<(), String> {
    let code = after
        .as_str()
        .ok_or("an unlock must choose a status option")?;
    if status_option_labels(schema)
        .iter()
        .any(|(option, _)| *option == code)
    {
        Ok(())
    } else {
        Err("unknown status option".into())
    }
}

fn label(value: &Value) -> String {
    value.as_str().unwrap_or("not set").to_owned()
}

/// [`AttricatRepository::status_attributes`] from a write's loaded definitions.
fn write_status_attributes(write: &WriteContext) -> Vec<StatusAttribute> {
    write
        .status_attributes()
        .into_iter()
        .map(|(id, code, schema, fallback)| StatusAttribute {
            id,
            code,
            schema,
            inherit: fallback.inherits(),
        })
        .collect()
}

/// The batch memo slot of whether a record had no active approvals when
/// the batch began and the batch has stored none for it since.
pub(super) const NO_ACTIVE_APPROVALS_MEMO: &str = "no_active_approvals";

impl AttricatRepository {
    /// Status attributes of the record's blueprint revision and its own additional attributes.
    async fn status_attributes(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        record: &Record,
    ) -> Result<Vec<StatusAttribute>, RepositoryError> {
        Ok(sqlx::query_as::<_, StatusAttribute>(
            "SELECT id, code, value_schema, context_fallback <> 'none' AS inherit FROM attributes WHERE ((blueprint_id = $1 AND blueprint_version = $2) OR record_id = $3) AND workspace_id = $5 AND deleted_at IS NULL AND value_schema ? $4",
        )
        .bind(record.blueprint_id)
        .bind(record.blueprint_version)
        .bind(record.id)
        .bind(STATUS_KEY)
        .bind(self.workspace_id.0)
        .fetch_all(&mut **transaction)
        .await?)
    }

    /// The record's live values; a record without values is empty.
    async fn record_values(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        record: &Record,
        state: RecordState,
    ) -> Result<RecordValues, RepositoryError> {
        Ok(
            load_record(transaction, self.workspace_id.0, record.id, state)
                .await?
                .unwrap_or_else(|| {
                    RecordValues::empty(record.id, record.blueprint_id, record.blueprint_version)
                }),
        )
    }

    /// The record's values as the write leaves them; empty without values.
    async fn written_values(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        record: &Record,
        write: &WriteContext,
    ) -> Result<RecordValues, RepositoryError> {
        Ok(write
            .after_record(transaction, self.workspace_id.0, record.id)
            .await?
            .unwrap_or_else(|| {
                RecordValues::empty(record.id, record.blueprint_id, record.blueprint_version)
            }))
    }

    pub(super) fn has_status_writes(
        write: &WriteContext,
        values: &[NewAttributeValue],
        removed: &[AttributeValueSelector],
    ) -> bool {
        write_status_attributes(write).iter().any(|status| {
            removed
                .iter()
                .any(|selector| selector.attribute_code == status.code)
                || values.iter().any(|value| {
                    matches!(value, NewAttributeValue::Scalar { attribute_id, attribute_code, .. }
                        if *attribute_id == Some(status.id) || attribute_code.as_ref() == Some(&status.code))
                })
        })
    }

    pub(super) fn check_status_precondition(
        write: &WriteContext,
        record: &Record,
        expected_updated_at: Option<DateTime<Utc>>,
    ) -> Result<(), RepositoryError> {
        if expected_updated_at.is_some_and(|expected| expected != record.updated_at) {
            return Err(RepositoryError::StaleRecord);
        }
        if expected_updated_at.is_none() && !write.status_attributes().is_empty() {
            return Err(RepositoryError::StatusPreconditionRequired);
        }
        Ok(())
    }

    /// Validates every effective status change of the transaction and returns
    /// the changes. Inheritance is resolved on both sides.
    async fn status_changes(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        record: &Record,
        attributes: &[StatusAttribute],
        write: &WriteContext,
    ) -> Result<Vec<StatusChange>, RepositoryError> {
        let tree = &write.tree;
        let after = write.preview(transaction, record.id).await?;
        let before = saved_preview(record);
        let paths = context_paths(tree)?;
        let mut changes = Vec::new();
        for attribute in attributes {
            for (context, path) in &paths {
                let resolve = |projection| {
                    effective_projection(projection, tree, path, attribute.inherit, &attribute.code)
                };
                let (before, after) = (resolve(before), resolve(&after));
                let validated = if self.unlocks(&attribute.code, &attribute.schema, &before) {
                    validate_unlock_target(&attribute.schema, &after)
                } else {
                    validate_status_transition(&attribute.schema, &before, &after)
                };
                validated.map_err(|message| RepositoryError::AttributeValueSchemaMismatch {
                    attribute: attribute.code.clone(),
                    instance_path: String::new(),
                    message: format!("{message} (context: {})", context.code),
                })?;
                if before != after {
                    changes.push(attribute.change(context, before, after));
                }
            }
        }
        Ok(changes)
    }

    /// Run once on the final transaction state, using the locked record's saved
    /// projection as the baseline. Checks transition edges, their permission,
    /// role and separation-of-duties requirements, and status locks. It has no
    /// side effects; [`Self::apply_status_effects_in`] records the outcome.
    pub(super) async fn validate_status_values(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        record: &Record,
    ) -> Result<(), RepositoryError> {
        let write = WriteContext::load(transaction, self.workspace_id.0, record).await?;
        self.checked_status_changes(transaction, record, &write)
            .await
            .map(drop)
    }

    /// [`Self::validate_status_values`] returning the validated changes. They
    /// are the write's own transitions: system approval voids applied later
    /// by [`Self::apply_status_effects_in`] are not among them.
    pub(super) async fn checked_status_changes(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        record: &Record,
        write: &WriteContext,
    ) -> Result<Vec<StatusChange>, RepositoryError> {
        let attributes = write_status_attributes(write);
        if attributes.is_empty() {
            return Ok(Vec::new());
        }
        let changes = self
            .status_changes(transaction, record, &attributes, write)
            .await?;
        // An unlock is not an edge: its roles, permissions, separation of
        // duties and transition conditions do not apply.
        let (unlocks, changes): (Vec<_>, Vec<_>) = changes
            .into_iter()
            .partition(|change| self.unlocks_change(change));
        let actor = self.acting_principal();
        if !unlocks.is_empty() && actor.is_none() {
            return Err(RepositoryError::ActorNotAuthorized);
        }
        for change in &changes {
            let requirements =
                transition_requirements(&change.schema, &change.before, &change.after);
            if let Some(error) = self
                .transition_denial(transaction, record, change, &requirements, actor)
                .await?
            {
                return Err(error);
            }
        }
        self.check_status_locks(transaction, record, &attributes, write)
            .await?;
        Ok(changes)
    }

    /// Whether this write is an owner's or administrator's unlock of
    /// `attribute_code` out of the locking status `before`.
    fn unlocks(&self, attribute_code: &str, schema: &Value, before: &Value) -> bool {
        self.status_unlock.as_deref() == Some(attribute_code)
            && status_lock(schema, before).is_some()
    }

    fn unlocks_change(&self, change: &StatusChange) -> bool {
        self.unlocks(&change.attribute_code, &change.schema, &change.before)
    }

    /// The principal on whose behalf this repository writes: an interactive
    /// extension's initiator, the request or agent actor, or the user whose
    /// action triggered a workflow.
    fn acting_principal(&self) -> Option<AuthorizationActor> {
        if let Some(actor) = self.authorization_actor {
            return Some(actor);
        }
        if let Some(audit) = &self.audit_context
            && let Some(user_id) = audit.actor_user_id
        {
            return Some(AuthorizationActor {
                user_id,
                token_id: audit.actor_token_id,
            });
        }
        let event = self.event_context.as_ref()?;
        Some(AuthorizationActor {
            user_id: event.initiating_actor_user_id?,
            token_id: event.initiating_actor_token_id,
        })
    }

    /// How this repository's writes arrive, for the transitions they record.
    fn transition_channel(&self) -> TransitionChannel {
        let audit = self.audit_context.as_ref();
        if audit.is_some_and(|audit| audit.agent.is_some()) {
            TransitionChannel::Agent
        } else if self.extension_id.is_some() {
            TransitionChannel::Extension
        } else if audit.is_some_and(|audit| audit.action == WORKFLOW_AUDIT_ACTION) {
            TransitionChannel::Workflow
        } else if self.event_context.is_some() {
            TransitionChannel::EventHandler
        } else {
            match self.acting_principal() {
                Some(actor) if actor.token_id.is_some() => TransitionChannel::ApiToken,
                Some(_) => TransitionChannel::Person,
                None => TransitionChannel::System,
            }
        }
    }

    /// The same repository, recording its status changes as `operation`.
    pub(super) fn for_transition_operation(&self, operation: TransitionOperation) -> Self {
        let mut repository = self.clone();
        repository.transition_operation = operation;
        repository
    }

    async fn transition_denial(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        record: &Record,
        change: &StatusChange,
        requirements: &TransitionRequirements,
        actor: Option<AuthorizationActor>,
    ) -> Result<Option<RepositoryError>, RepositoryError> {
        if !requirements.is_restricted() {
            return Ok(None);
        }
        let forbidden = |reason: String| {
            RepositoryError::StatusTransitionForbidden(Box::new(StatusTransitionDenial {
                attribute: change.attribute_code.clone(),
                context: change.context_code.clone(),
                from: label(&change.before),
                to: label(&change.after),
                reason,
            }))
        };
        let Some(actor) = actor else {
            return Ok(Some(forbidden(
                "the transition requires an identified user".to_owned(),
            )));
        };
        if let Some(code) = &requirements.permission {
            let Some(permission) = Permission::parse(code) else {
                return Ok(Some(forbidden(format!(
                    "the transition requires an unknown permission '{code}'"
                ))));
            };
            if !self
                .principal_holds(transaction, record, actor, permission)
                .await?
            {
                return Ok(Some(forbidden(format!(
                    "requires the '{permission}' permission"
                ))));
            }
        }
        if !requirements.roles.is_empty() {
            let holds = Self::is_granted_on(
                transaction,
                actor.user_id,
                self.workspace_id.0,
                super::GrantCodes::Roles(&requirements.roles),
                Some(record.id),
                None,
            )
            .await?;
            if !holds {
                return Ok(Some(forbidden(format!(
                    "requires the role {}",
                    requirements
                        .roles
                        .iter()
                        .map(|role| format!("'{role}'"))
                        .collect::<Vec<_>>()
                        .join(" or ")
                ))));
            }
        }
        // Owners and administrators (`records.unlock`) may take an edge whose
        // separation of duties they would otherwise fail, so a sole user is
        // never stuck waiting for a second person.
        if let Some(edge) = self
            .separation_conflict(transaction, record, change, requirements, actor)
            .await?
            && !self
                .principal_holds(transaction, record, actor, Permission::RecordsUnlock)
                .await?
        {
            return Ok(Some(RepositoryError::StatusSeparationOfDuties {
                attribute: change.attribute_code.clone(),
                context: change.context_code.clone(),
                edge,
            }));
        }
        Ok(None)
    }

    /// The first `separate_from` edge whose most recent transition for this
    /// record, attribute and context `actor` made.
    async fn separation_conflict(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        record: &Record,
        change: &StatusChange,
        requirements: &TransitionRequirements,
        actor: AuthorizationActor,
    ) -> Result<Option<String>, RepositoryError> {
        for edge in &requirements.separate_from {
            let previous: Option<Option<Uuid>> = sqlx::query_scalar(
                "SELECT actor_user_id FROM record_status_transitions WHERE workspace_id = $1 AND record_id = $2 AND attribute_code = $3 AND context_id = $4 AND edge_code = $5 AND kind = $6 ORDER BY occurred_at DESC, id DESC LIMIT 1",
            )
            .bind(self.workspace_id.0)
            .bind(record.id)
            .bind(&change.attribute_code)
            .bind(change.context_id)
            .bind(edge)
            .bind(TransitionKind::Transition.as_str())
            .fetch_optional(&mut **transaction)
            .await?;
            if previous == Some(Some(actor.user_id)) {
                return Ok(Some(edge.clone()));
            }
        }
        Ok(None)
    }

    /// Whether `actor` holds `permission` on the record.
    async fn principal_holds(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        record: &Record,
        actor: AuthorizationActor,
        permission: Permission,
    ) -> Result<bool, RepositoryError> {
        match self
            .ensure_principal_may(transaction, actor, permission, &[record.id])
            .await
        {
            Ok(()) => Ok(true),
            Err(RepositoryError::ActorNotAuthorized) => Ok(false),
            Err(error) => Err(error),
        }
    }

    /// The `separate_from` edge that `change` overrides: one whose most recent
    /// transition the acting principal made. Call only for allowed changes.
    async fn waived_separation(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        record: &Record,
        change: &StatusChange,
        actor: Option<AuthorizationActor>,
    ) -> Result<Option<String>, RepositoryError> {
        let Some(actor) = actor else {
            return Ok(None);
        };
        let requirements = transition_requirements(&change.schema, &change.before, &change.after);
        self.separation_conflict(transaction, record, change, &requirements, actor)
            .await
    }

    /// Records the transaction's status transitions, approvals and retention
    /// holds, and voids approvals whose covered content changed. Call once per
    /// write, after [`Self::checked_status_changes`] and before the final
    /// projection and audit snapshot are built.
    pub(super) async fn apply_status_effects_in(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        record: &Record,
        write: &WriteContext,
    ) -> Result<(), RepositoryError> {
        let tree = &write.tree;
        let attributes = write_status_attributes(write);
        // A record this write creates has no approvals before this, the
        // one call per write that records them; nor has one a batch found
        // without any and has not approved since.
        let none_in_batch = self
            .batch_memo_on(transaction)
            .and_then(|memo| memo.cached::<bool>(NO_ACTIVE_APPROVALS_MEMO, &record.id))
            .unwrap_or(false);
        let active_approvals: i64 = if write.new_record || none_in_batch {
            0
        } else {
            sqlx::query_scalar(
                "SELECT count(*) FROM record_approvals WHERE workspace_id = $1 AND record_id = $2 AND ended_at IS NULL",
            )
            .bind(self.workspace_id.0)
            .bind(record.id)
            .fetch_one(&mut **transaction)
            .await?
        };
        if attributes.is_empty() && active_approvals == 0 {
            return Ok(());
        }
        let changes = self
            .status_changes(transaction, record, &attributes, write)
            .await?;
        let transition_ids = self
            .record_write_transitions(transaction, record, &changes)
            .await?;
        let needs_content = active_approvals > 0
            || changes.iter().any(|change| {
                status_approval(&change.schema, &change.after).is_some()
                    || status_retention_days(&change.schema, &change.after).is_some()
            });
        if !needs_content {
            return Ok(());
        }
        let content = self.written_values(transaction, record, write).await?;
        self.store_approvals(
            transaction,
            record,
            &changes,
            &transition_ids,
            tree,
            &content,
        )
        .await?;
        self.void_changed_approvals(transaction, record, &attributes, write, &content)
            .await?;
        for change in &changes {
            self.place_status_retention_holds(transaction, record, change, tree, &content)
                .await?;
        }
        Ok(())
    }

    /// Records the write's own transitions, auditing those that leave a
    /// locked status. Returns each change's transition ID, in order.
    async fn record_write_transitions(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        record: &Record,
        changes: &[StatusChange],
    ) -> Result<Vec<Uuid>, RepositoryError> {
        let mut transition_ids = Vec::with_capacity(changes.len());
        for change in changes {
            let overridden = self.unlocks_change(change);
            let edge_code = if overridden {
                None
            } else {
                transition_requirements(&change.schema, &change.before, &change.after).code
            };
            let unlocked = status_lock(&change.schema, &change.before).is_some();
            // Looked up before this write's own row exists.
            let waived = if overridden {
                None
            } else {
                self.waived_separation(transaction, record, change, self.acting_principal())
                    .await?
            };
            let transition_id = self
                .record_status_transition(
                    transaction,
                    record,
                    change,
                    edge_code.as_deref(),
                    if overridden {
                        TransitionKind::Override
                    } else {
                        TransitionKind::Transition
                    },
                    unlocked,
                    waived.is_some(),
                )
                .await?;
            transition_ids.push(transition_id);
            if let Some(separate_from) = waived {
                self.write_control_audit_event(
                    transaction,
                    "record.separation.waive",
                    record.id,
                    serde_json::json!({
                        "attribute_code": change.attribute_code,
                        "context_code": change.context_code,
                        "from": change.before,
                        "to": change.after,
                        "transition_code": edge_code,
                        "separate_from": separate_from,
                    }),
                )
                .await?;
            }
            if unlocked {
                self.write_control_audit_event(
                    transaction,
                    "record.unlock",
                    record.id,
                    serde_json::json!({
                        "attribute_code": change.attribute_code,
                        "context_code": change.context_code,
                        "from": change.before,
                        "to": change.after,
                        "transition_code": edge_code,
                        "override": overridden,
                    }),
                )
                .await?;
            }
        }
        Ok(transition_ids)
    }

    /// Holds the files covered by the change's destination status for its
    /// `retention_days`. A status that declares retention without a lock is a
    /// malformed definition and fails closed.
    async fn place_status_retention_holds(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        record: &Record,
        change: &StatusChange,
        tree: &ContextTree,
        content: &RecordValues,
    ) -> Result<(), RepositoryError> {
        let Some(days) = status_retention_days(&change.schema, &change.after) else {
            return Ok(());
        };
        let coverage = status_lock(&change.schema, &change.after).ok_or_else(|| {
            RepositoryError::InvalidBlueprintDefinition(format!(
                "status '{}' of '{}' declares retention_days without a lock",
                label(&change.after),
                change.attribute_code
            ))
        })?;
        let actor = self.acting_principal();
        let path = tree.path(change.context_id, true)?;
        let file_ids: Vec<(&String, Uuid)> = content
            .attributes
            .iter()
            .filter(|(code, attribute)| {
                attribute.value_type == ValueType::File
                    && coverage.covers(code, &change.attribute_code)
            })
            .flat_map(|(code, _)| {
                effective(content, &path, code)
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(|file| file["id"].as_str()?.parse::<Uuid>().ok())
                    .map(move |file_id| (code, file_id))
            })
            .collect();
        for (code, file_id) in file_ids {
            let hold_id = Uuid::new_v4();
            let held_until: DateTime<Utc> = sqlx::query_scalar(
                "INSERT INTO file_retention_holds (id, workspace_id, file_id, source, record_id, attribute_code, status, held_until, created_by_user_id) VALUES ($1, $2, $3, 'status', $4, $5, $6, now() + make_interval(days => $7), $8) RETURNING held_until",
            )
            .bind(hold_id)
            .bind(self.workspace_id.0)
            .bind(file_id)
            .bind(record.id)
            .bind(code)
            .bind(change.after.as_str())
            .bind(days as i32)
            .bind(actor.map(|actor| actor.user_id))
            .fetch_one(&mut **transaction)
            .await?;
            self.write_control_audit_event(
                transaction,
                "file.retention_hold.place",
                record.id,
                serde_json::json!({
                    "hold_id": hold_id,
                    "file_id": file_id,
                    "attribute_code": code,
                    "context_code": change.context_code,
                    "status": change.after,
                    "held_until": held_until,
                }),
            )
            .await?;
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    async fn record_status_transition(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        record: &Record,
        change: &StatusChange,
        edge_code: Option<&str>,
        kind: TransitionKind,
        unlocked: bool,
        separation_waived: bool,
    ) -> Result<Uuid, RepositoryError> {
        let actor = self.acting_principal();
        let id = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO record_status_transitions (id, workspace_id, record_id, attribute_code, context_id, from_status, to_status, edge_code, kind, unlocked, separation_waived, actor_user_id, actor_token_id, operation, channel) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15)",
        )
        .bind(id)
        .bind(self.workspace_id.0)
        .bind(record.id)
        .bind(&change.attribute_code)
        .bind(change.context_id)
        .bind(change.before.as_str())
        .bind(change.after.as_str())
        .bind(edge_code)
        .bind(kind.as_str())
        .bind(unlocked)
        .bind(separation_waived)
        .bind(actor.map(|actor| actor.user_id))
        .bind(actor.and_then(|actor| actor.token_id))
        .bind(self.transition_operation.as_str())
        .bind(self.transition_channel().as_str())
        .execute(&mut **transaction)
        .await?;
        Ok(id)
    }

    /// Adds a specific audit event to the current request's evidence, in the
    /// same transaction. Writes without an audit context are not audited.
    pub(super) async fn write_control_audit_event(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        action: &str,
        record_id: Uuid,
        details: Value,
    ) -> Result<(), RepositoryError> {
        let Some(audit) = &self.audit_context else {
            return Ok(());
        };
        let mut metadata = audit.metadata.clone();
        if let Some(metadata) = metadata.as_object_mut() {
            metadata.insert("record_control".to_owned(), details);
        }
        let mut repository = self.clone();
        repository.audit_context = Some(AuditContext {
            action: action.to_owned(),
            target: serde_json::json!({"record_id": record_id}),
            metadata,
            ..audit.clone()
        });
        repository.write_audit_event(transaction).await?;
        Ok(())
    }

    /// The declared edges leaving each status attribute's current effective
    /// value in `context_id`, and whether `actor` may take each one now.
    pub async fn status_transition_access(
        &self,
        record_id: Uuid,
        context_id: Option<Uuid>,
        actor: AuthorizationActor,
    ) -> Result<Vec<StatusTransitionAccess>, RepositoryError> {
        // Read before the transaction: holding its connection while waiting for
        // another one lets concurrent requests starve the pool.
        let record = self
            .get_record(record_id)
            .await?
            .ok_or(RepositoryError::NotFound("record"))?;
        let mut transaction = self.pool.begin().await?;
        let attributes = self.status_attributes(&mut transaction, &record).await?;
        let tree = ContextTree::load(&mut transaction, self.workspace_id.0).await?;
        let context = match context_id {
            Some(id) => tree.get(id).ok_or(RepositoryError::InvalidContext)?,
            None => tree.default_context()?,
        };
        if attributes.is_empty() {
            return Ok(Vec::new());
        }
        let path = tree.path(context.id, true)?;
        let paths = context_paths(&tree)?;
        let projection = saved_preview(&record);
        // Every edge is evaluated against the same saved state and rules.
        let rules = enabled_rules(
            &mut transaction,
            self.workspace_id.0,
            record.blueprint_id,
            record.blueprint_version,
        )
        .await?;
        let subject = self
            .record_values(&mut transaction, &record, RecordState::After)
            .await?;
        let scope = CheckScope::new(self.workspace_id.0, tree.clone());
        let mut access = Vec::new();
        for attribute in &attributes {
            let current =
                effective_projection(projection, &tree, &path, attribute.inherit, &attribute.code);
            for edge in transition_edges(&attribute.schema)
                .into_iter()
                .flatten()
                .filter(|edge| edge.from.as_deref() == current.as_str())
            {
                let after = edge.to.clone().map_or(Value::Null, Value::String);
                let requirements = transition_requirements(&attribute.schema, &current, &after);
                // The write checks every context whose effective status
                // changes, including inheriting child contexts.
                let changes = previewed_status_changes(
                    projection, &tree, &paths, attribute, context, &current, &after,
                );
                let mut denial = None;
                for change in &changes {
                    let requirements =
                        transition_requirements(&change.schema, &change.before, &change.after);
                    denial = self
                        .transition_denial(
                            &mut transaction,
                            &record,
                            change,
                            &requirements,
                            Some(actor),
                        )
                        .await?;
                    if denial.is_some() {
                        break;
                    }
                }
                let mut waives_separation = false;
                if denial.is_none() {
                    for change in &changes {
                        if self
                            .waived_separation(&mut transaction, &record, change, Some(actor))
                            .await?
                            .is_some()
                        {
                            waives_separation = true;
                            break;
                        }
                    }
                }
                let mut denial_code = denial.as_ref().map(RepositoryError::code);
                let mut denial_reason = denial.map(|error| error.to_string());
                let mut unmet: Vec<super::CheckViolation> = Vec::new();
                for change in &changes {
                    for violation in
                        transition_unmet(&mut transaction, &scope, &subject, &rules, change).await?
                    {
                        match unmet.iter_mut().find(|existing| {
                            existing.source == violation.source
                                && existing.code == violation.code
                                && existing.transition == violation.transition
                        }) {
                            Some(existing) => {
                                for context in violation.contexts {
                                    if !existing.contexts.contains(&context) {
                                        existing.contexts.push(context);
                                    }
                                }
                            }
                            None => unmet.push(violation),
                        }
                    }
                }
                if denial_code.is_none() && !unmet.is_empty() {
                    denial_code = Some(super::ErrorCode::TransitionConditionsUnmet);
                    denial_reason = Some(
                        unmet
                            .iter()
                            .map(|violation| violation.message.as_str())
                            .collect::<Vec<_>>()
                            .join("; "),
                    );
                }
                access.push(StatusTransitionAccess {
                    attribute_code: attribute.code.clone(),
                    from: current.as_str().map(str::to_owned),
                    to: after.as_str().map(str::to_owned),
                    code: requirements.code.clone(),
                    allowed: denial_code.is_none(),
                    denial_code,
                    denial_reason,
                    waives_separation,
                    unmet,
                });
            }
        }
        transaction.rollback().await?;
        Ok(access)
    }

    /// Moves a locking status to `to` outside the declared transitions, for
    /// owners and administrators (`records.unlock`). Like any correction it is
    /// a pure status change: the unlocked content is unchanged. It is recorded
    /// as an `override` transition and audited as `record.unlock`.
    pub async fn unlock_record_status(
        &self,
        record_id: Uuid,
        input: UnlockRecordStatus,
    ) -> Result<Record, RepositoryError> {
        let actor = self
            .acting_principal()
            .ok_or(RepositoryError::ActorNotAuthorized)?;
        // Read before the transaction, as in `status_transition_access`, and
        // reported missing only after the permission check.
        let record = self.get_record(record_id).await?;
        let mut transaction = self.pool.begin().await?;
        self.ensure_principal_may(
            &mut transaction,
            actor,
            Permission::RecordsUnlock,
            &[record_id],
        )
        .await?;
        let record = record.ok_or(RepositoryError::NotFound("record"))?;
        let attribute = self
            .status_attributes(&mut transaction, &record)
            .await?
            .into_iter()
            .find(|attribute| attribute.code == input.attribute_code)
            .ok_or(RepositoryError::NotFound("status attribute"))?;
        let tree = ContextTree::load(&mut transaction, self.workspace_id.0).await?;
        let context = match input.context_id {
            Some(id) => tree.get(id).ok_or(RepositoryError::InvalidContext)?,
            None => tree.default_context()?,
        };
        let projection = saved_preview(&record);
        let path = tree.path(context.id, true)?;
        let current =
            effective_projection(projection, &tree, &path, attribute.inherit, &attribute.code);
        if status_lock(&attribute.schema, &current).is_none() {
            return Err(RepositoryError::StatusNotLocked {
                attribute: attribute.code,
                context: context.code.clone(),
                status: label(&current),
            });
        }
        let context_id = context.id;
        transaction.rollback().await?;
        let mut repository = self.clone();
        repository.status_unlock = Some(attribute.code.clone());
        repository
            .update_record_with_values_checked(
                record_id,
                vec![NewAttributeValue::Scalar {
                    attribute_id: None,
                    attribute_code: Some(attribute.code),
                    context_id: Some(context_id),
                    value: Value::String(input.to),
                }],
                Vec::new(),
                Vec::new(),
                None,
                None,
                Some(input.expected_updated_at),
            )
            .await
    }
}
