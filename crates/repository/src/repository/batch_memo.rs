//! What the operations of one record batch share within its transaction.
//!
//! Every operation of a batch (`POST /v1/records/batch`, a CSV import chunk)
//! runs the same write path as a single-record write, which reads the
//! catalog state it validates against: the context tree, the revision's
//! attributes, movements and unique keys, the principal's permissions. In a
//! batch those reads repeat for every record, although the batch holds the
//! locks that keep them unchanged until it commits:
//!
//! - the workspace `record-writes` lock, shared, which context creation and
//!   reparenting take exclusively;
//! - each family's `unique-keys` lock, shared, which publication takes
//!   exclusively while it re-indexes the family;
//! - published revisions are immutable, and the batch resolves the
//!   revisions it creates on once, before its first operation.
//!
//! The memo keeps those reads for the rest of the transaction. It also
//! remembers the transaction-scoped locks and the task fence the batch
//! already holds, so they are not taken again, and it collects what every
//! operation appends but nothing in the transaction reads back (usage
//! changes, audit events and domain events) so they are written together,
//! in operation order, before the batch commits.
//!
//! An operation that runs in a savepoint (a lenient import chunk) and fails
//! is rolled back with everything it took: [`BatchMemo::savepoint`] and
//! [`BatchMemo::rollback_to`] forget its locks and staged rows too.
//!
//! Memoized state is used only on the connection the batch runs on; any
//! other connection reads and writes as if there were no memo.

use std::{
    any::Any,
    collections::{HashMap, HashSet},
    sync::{
        Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};

use attricat_domain::permissions::Permission;
use serde_json::Value;
use sqlx::PgConnection;
use uuid::Uuid;

use super::AuditEventChange;
use crate::domain_events::NewDomainEvent;

/// No connection claimed yet.
const UNCLAIMED: usize = 0;

/// One operation's audit event, written when the batch is flushed.
#[derive(Clone)]
pub(super) struct StagedAuditEvent {
    pub id: Uuid,
    pub workspace_id: Uuid,
    pub actor_user_id: Option<Uuid>,
    pub actor_token_id: Option<Uuid>,
    pub request_id: Uuid,
    pub correlation_id: Uuid,
    pub action: String,
    pub authorization_scope: Value,
    pub target: Value,
    pub metadata: Value,
    pub executor_type: &'static str,
    pub agent_run_id: Option<Uuid>,
    pub agent_conversation_id: Option<Uuid>,
    pub agent_tool_call_id: Option<Uuid>,
    pub agent_tool_name: Option<String>,
    pub approval_decision: Option<String>,
    pub approved_by_user_id: Option<Uuid>,
    pub changes: Vec<AuditEventChange>,
}

/// State that a rolled-back savepoint takes back with it.
#[derive(Clone, Default)]
struct TransactionState {
    /// Transaction-scoped advisory locks the batch holds, by key.
    locks: HashSet<String>,
    /// The task fence was checked; its row lock lasts until commit.
    fenced: bool,
    /// Records this batch's operations added (or removed) so far, which
    /// the flush writes as one usage change.
    pending_records: i64,
    audit_events: Vec<StagedAuditEvent>,
    domain_events: Vec<NewDomainEvent>,
    /// Records the batch created, which nothing else can have touched yet,
    /// with the revision they were created on.
    created: HashMap<Uuid, (Uuid, i64)>,
    /// The unique key rows of records the batch created, wrote keys for or
    /// read keys of while holding their blueprint's key lock: nothing
    /// outside the batch changes them until it commits.
    key_rows: HashMap<Uuid, Vec<(String, Uuid, String)>>,
    /// A relationship target's blueprint code, as the batch read it.
    target_blueprints: HashMap<Uuid, String>,
}

/// One memoized read, typed by its slot.
type CachedRead = Box<dyn Any + Send + Sync>;

/// The memo slot of the revision of each existing record the batch locked
/// as it began; no batch operation changes a record's revision.
pub(super) const EXISTING_RECORD_REVISION_MEMO: &str = "existing_record_revision";

/// Where an operation started, to roll the memo back to.
pub(super) struct MemoSavepoint(TransactionState);

/// Per-batch memo; see the module documentation.
#[derive(Default)]
pub(crate) struct BatchMemo {
    /// The address of the batch's connection, claimed by its first use.
    connection: AtomicUsize,
    /// Catalog reads keyed by what they read; a savepoint does not change
    /// them.
    catalog: Mutex<HashMap<(&'static str, String), CachedRead>>,
    /// Permissions the principal was found to hold, by record.
    permitted: Mutex<HashSet<(Permission, Uuid)>>,
    state: Mutex<TransactionState>,
}

impl std::fmt::Debug for BatchMemo {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("BatchMemo")
    }
}

impl BatchMemo {
    fn state(&self) -> std::sync::MutexGuard<'_, TransactionState> {
        self.state.lock().expect("batch memo lock is not poisoned")
    }

    /// Whether `connection` is the batch's own, as [`Self::claim`] named it.
    pub(super) fn owns(&self, connection: &PgConnection) -> bool {
        let claimed = self.connection.load(Ordering::Acquire);
        claimed != UNCLAIMED && claimed == std::ptr::from_ref(connection) as usize
    }

    /// Names the batch's connection, once its transaction is in the place it
    /// stays until the batch commits.
    pub(super) fn claim(&self, connection: &PgConnection) {
        self.connection
            .store(std::ptr::from_ref(connection) as usize, Ordering::Release);
    }

    /// A catalog read stored under `slot` and `key`.
    pub(super) fn cached<V: Clone + Send + Sync + 'static>(
        &self,
        slot: &'static str,
        key: &impl std::fmt::Debug,
    ) -> Option<V> {
        self.catalog
            .lock()
            .expect("batch memo lock is not poisoned")
            .get(&(slot, format!("{key:?}")))
            .and_then(|value| value.downcast_ref::<V>())
            .cloned()
    }

    pub(super) fn cache<V: Clone + Send + Sync + 'static>(
        &self,
        slot: &'static str,
        key: &impl std::fmt::Debug,
        value: V,
    ) {
        self.catalog
            .lock()
            .expect("batch memo lock is not poisoned")
            .insert((slot, format!("{key:?}")), Box::new(value));
    }

    /// The records of `record_ids` already known to be permitted.
    pub(super) fn all_permitted(&self, permission: Permission, record_ids: &[Uuid]) -> bool {
        let permitted = self
            .permitted
            .lock()
            .expect("batch memo lock is not poisoned");
        record_ids
            .iter()
            .all(|id| permitted.contains(&(permission, *id)))
    }

    pub(super) fn permit(&self, permission: Permission, record_ids: &[Uuid]) {
        self.permitted
            .lock()
            .expect("batch memo lock is not poisoned")
            .extend(record_ids.iter().map(|id| (permission, *id)));
    }

    /// Whether the batch holds `key`; records it as held otherwise, since
    /// the caller takes it next.
    pub(super) fn holds_lock(&self, key: &str) -> bool {
        !self.state().locks.insert(key.to_owned())
    }

    /// Whether the task fence was checked; records it as checked otherwise.
    pub(super) fn fenced(&self) -> bool {
        std::mem::replace(&mut self.state().fenced, true)
    }

    /// Records added (or removed) by the batch and not yet written.
    pub(super) fn pending_records(&self) -> i64 {
        self.state().pending_records
    }

    /// Adds `records` to the usage change written at the flush.
    pub(super) fn add_records(&self, records: i64) {
        self.state().pending_records += records;
    }

    pub(super) fn stage_audit_event(&self, event: StagedAuditEvent) {
        self.state().audit_events.push(event);
    }

    pub(super) fn stage_domain_event(&self, event: NewDomainEvent) {
        self.state().domain_events.push(event);
    }

    /// Takes the staged domain events, for an event appended directly to go
    /// after them.
    pub(super) fn take_domain_events(&self) -> Vec<NewDomainEvent> {
        std::mem::take(&mut self.state().domain_events)
    }

    /// Takes everything staged for the flush.
    pub(super) fn take_staged(&self) -> (i64, Vec<StagedAuditEvent>, Vec<NewDomainEvent>) {
        let mut state = self.state();
        let records = std::mem::take(&mut state.pending_records);
        (
            records,
            std::mem::take(&mut state.audit_events),
            std::mem::take(&mut state.domain_events),
        )
    }

    pub(super) fn record_created(&self, record_id: Uuid, revision: (Uuid, i64)) {
        let mut state = self.state();
        state.created.insert(record_id, revision);
        state.key_rows.insert(record_id, Vec::new());
    }

    /// Whether the batch created `record_id`.
    pub(super) fn created(&self, record_id: Uuid) -> bool {
        self.state().created.contains_key(&record_id)
    }

    /// The revision of a record the batch created or locked as it began.
    pub(super) fn record_revision(&self, record_id: Uuid) -> Option<(Uuid, i64)> {
        self.created_revision(record_id)
            .or_else(|| self.cached::<(Uuid, i64)>(EXISTING_RECORD_REVISION_MEMO, &record_id))
    }

    /// The revision the batch created `record_id` on.
    pub(super) fn created_revision(&self, record_id: Uuid) -> Option<(Uuid, i64)> {
        self.state().created.get(&record_id).copied()
    }

    /// The unique key rows of a record this batch created, which are all
    /// the rows it has.
    /// The unique-key rows `record_id` holds, when the batch knows them:
    /// it created the record, wrote its rows or read them.
    pub(super) fn key_rows(&self, record_id: Uuid) -> Option<Vec<(String, Uuid, String)>> {
        self.state().key_rows.get(&record_id).cloned()
    }

    /// Notes the unique-key rows `record_id` now holds.
    pub(super) fn set_key_rows(&self, record_id: Uuid, rows: Vec<(String, Uuid, String)>) {
        self.state().key_rows.insert(record_id, rows);
    }

    pub(super) fn target_blueprint(&self, record_id: Uuid) -> Option<String> {
        self.state().target_blueprints.get(&record_id).cloned()
    }

    pub(super) fn set_target_blueprint(&self, record_id: Uuid, code: String) {
        self.state().target_blueprints.insert(record_id, code);
    }

    /// Forgets the relationship targets the batch read: an operation
    /// deleted records, and the records a deletion takes with it.
    pub(super) fn forget_targets(&self) {
        self.state().target_blueprints.clear();
    }

    pub(super) fn savepoint(&self) -> MemoSavepoint {
        MemoSavepoint(self.state().clone())
    }

    pub(super) fn rollback_to(&self, savepoint: MemoSavepoint) {
        *self.state() = savepoint.0;
    }
}
