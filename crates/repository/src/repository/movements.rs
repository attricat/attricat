//! Movements: records whose creation or status change changes a balance on
//! another record, such as goods receipts and issues changing a stock level
//! or an approved production order reserving its material lines' stock.
//!
//! The blueprint compiler checks a movement against its own blueprint's
//! attributes. Publication checks it against the blueprints it names, at
//! their latest published revisions: the target must declare the balance
//! and the unique key that finds it, with key values of matching types, and
//! the factor's blueprint must hold a number.
//!
//! A movement without `apply_on` applies inside the create transaction of
//! its record ([`AttricatRepository::create_record_in_transaction`]), which
//! every create path shares, so the balance and its documents never
//! disagree:
//!
//! 1. Before the record is inserted, [`AttricatRepository::prepare_movements_in`]
//!    reads the quantity and factor from the submitted default-context
//!    values, finds the target through its unique key and locks its row,
//!    creating it with a zero balance when the movement allows. A movement
//!    whose target is `editable` takes the target the client picked instead,
//!    when there is one, and copies its key values into the record. Target rows
//!    are record rows, so they are locked before the new record's counters
//!    and unique keys, as the lock order requires.
//! 2. The record is written with the target and the moved amount, which
//!    only core can set.
//! 3. After the record validates, [`AttricatRepository::apply_movements_in`]
//!    changes each target's balance through the ordinary update seam
//!    (validation, status locks, audit and `record.updated.v1`) and refuses
//!    a result below the balance's `min`, which rolls back the whole create.
//!
//! A movement with `apply_on` applies in the transaction of the status
//! change that triggers it, on its own record
//! ([`AttricatRepository::apply_status_movements_in`]) or, through a trigger
//! relationship, on the lines linked to that record
//! ([`AttricatRepository::apply_line_movements_in`]). Each movement applies
//! once, recorded in `record_movement_applications`, and a reversal
//! ([`AttricatRepository::prepare_reversal_in`]) moves back what applied.

use std::collections::{BTreeSet, HashMap, HashSet};

use attricat_blueprint::{
    BackLinkShape, BalancePolicy, BlueprintKind, CompiledBlueprint, EffectiveAttribute,
    MovementDefinition, MovementTrigger, PickerFilter, TargetAttributeShape, TargetScope,
    back_link_problem, picker_filter_problem, picker_filter_target, target_scope_problem,
    target_scope_target,
};
use attricat_domain::attribute_options::{Cardinality, MovementDirection};
use attricat_domain::states::RevisionStatus;
use attricat_domain::value_type::ValueType;
use rust_decimal::Decimal;
use serde_json::{Value, json};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use super::record_commands::{
    ChosenIdRecordCreate, CreateFileValues, ValueOrigin, lock_record_writes,
};
use super::record_values::{DirectValue, RecordState, RecordValues, load_record};
use super::status::StatusChange;
use super::structural_constraints::{EnforcedUniqueKey, UniqueKeyScope, key_hash};
use super::write_context::WriteContext;
use super::{AttricatRepository, Record, RepositoryError};
use crate::model::{
    NewAttributeValue, ReferenceWarning, TargetReferenceSetting, UpdateRecordFormRequest,
};

use balances::*;
use resolution::*;

/// The latest published revision of a record blueprint, after the selected
/// columns: workspace `$1`, blueprint code `$2`.
macro_rules! latest_published_record_blueprint_sql {
    () => {
        r#" FROM blueprints
               WHERE workspace_id = $1 AND code = $2 AND kind = 'record'
                 AND status = 'published' AND deleted_at IS NULL
               ORDER BY version DESC LIMIT 1"#
    };
}

/// The codes of a record's applied movements: workspace `$1`, record `$2`.
macro_rules! applied_movements_sql {
    () => {
        r#"SELECT movement_code FROM record_movement_applications
               WHERE workspace_id = $1 AND record_id = $2"#
    };
}

/// The live record a unique key finds in a context: workspace `$1`,
/// blueprint `$2`, key `$3`, context `$4` and key hash `$5`.
macro_rules! target_by_key_sql {
    () => {
        r#"SELECT e.id FROM record_unique_key_values k
               JOIN records e ON e.id = k.record_id AND e.workspace_id = k.workspace_id
               WHERE k.workspace_id = $1 AND k.blueprint_id = $2 AND k.key_code = $3
                 AND k.context_id = $4 AND k.key_hash = $5 AND e.deleted_at IS NULL"#
    };
}

// Declared after the macros above so the child modules can use them.
mod balances;
mod guards;
mod ledger;
mod publication;
mod resolution;
mod triggered;

/// Audit action of a target's balance change, audited against the target
/// with the movement record in its metadata.
const MOVEMENT_BALANCE_AUDIT_ACTION: &str = "attricat.records.movement.balance_update";
/// Audit action of a target a movement created because none had its key.
const MOVEMENT_TARGET_AUDIT_ACTION: &str = "attricat.records.movement.target_create";
/// Audit action of a line whose movements its order's status applied.
const MOVEMENT_LINE_AUDIT_ACTION: &str = "attricat.records.movement.line_apply";
/// Metadata key naming the movement in its audit entries.
const MOVEMENT_AUDIT_METADATA_KEY: &str = "movement";
/// Lines one status transition applies the movements of.
const MAX_MOVEMENT_LINES: usize = 200;
/// Entries one page of a target's movement history holds.
pub const MAX_MOVEMENT_LEDGER_PAGE: i64 = 500;

/// What publication needs from an attribute of another blueprint.
#[derive(sqlx::FromRow)]
struct ReferencedAttribute {
    code: String,
    value_type: String,
    cardinality: Option<String>,
    target_blueprint_code: Option<String>,
    target_blueprint_codes: Vec<String>,
    balance: Option<serde_json::Value>,
    value_schema: Option<serde_json::Value>,
}

impl ReferencedAttribute {
    fn value_type(&self) -> Option<ValueType> {
        ValueType::parse(&self.value_type)
    }

    /// The attribute as a picker filter or target scope check sees it.
    fn shape(&self) -> Option<TargetAttributeShape> {
        Some(TargetAttributeShape {
            value_type: self.value_type()?,
            cardinality: self.cardinality.as_deref().and_then(Cardinality::parse),
        })
    }

    /// Every allowed target; a single target is stored only in
    /// `target_blueprint_code`.
    fn targets(&self) -> Vec<String> {
        if self.target_blueprint_codes.is_empty() {
            self.target_blueprint_code.iter().cloned().collect()
        } else {
            self.target_blueprint_codes.clone()
        }
    }
}

/// The latest published revision of a record blueprint, as publication of
/// a blueprint that references it sees it.
struct PublishedBlueprint {
    unique_keys: Vec<EnforcedUniqueKey>,
    attributes: HashMap<String, ReferencedAttribute>,
}

/// A relationship of a published blueprint that names attributes of its
/// target in a picker filter or target scope.
#[derive(sqlx::FromRow)]
struct TargetReferenceRow {
    blueprint_id: Uuid,
    blueprint_code: String,
    blueprint_name: String,
    attribute_code: String,
    target_blueprint_code: Option<String>,
    target_blueprint_codes: Vec<String>,
    picker_filter: Option<serde_json::Value>,
    target_scope: Option<serde_json::Value>,
}

/// A movement about to apply, with its target found and locked.
pub(super) struct PreparedMovement {
    code: String,
    direction: MovementDirection,
    quantity: String,
    target_id: Uuid,
    target_relationship: String,
    /// The record holds the target already, because a client picked it.
    picked: bool,
    balance: String,
    result: Option<String>,
    /// What the target's balance moves by in `direction`, never negative.
    amount: Decimal,
    /// What `result` holds: `quantity × factor`, negative when a `signed`
    /// movement's negative quantity turned `direction` around.
    signed_amount: Decimal,
    /// Inputs the record did not submit: a reversal's, copied from the
    /// record it reverses, or key values copied from a picked target.
    copied: Vec<NewAttributeValue>,
}

/// The values core sets for several movements of one record, each attribute
/// once: movements that share a target link write it once.
pub(super) fn movement_record_values(
    movements: &[PreparedMovement],
    default_context_id: Uuid,
) -> Vec<NewAttributeValue> {
    let mut written = HashSet::new();
    movements
        .iter()
        .flat_map(|movement| movement.record_values(default_context_id))
        .filter(|value| {
            let code = match value {
                NewAttributeValue::Scalar { attribute_code, .. }
                | NewAttributeValue::Relationship { attribute_code, .. } => attribute_code.clone(),
            };
            code.is_none_or(|code| written.insert(code))
        })
        .collect()
}

/// A movement's default-context inputs, by attribute code: submitted by a
/// create, or saved on a record whose status applies it.
struct SubmittedValues(HashMap<String, Submitted>);

#[derive(Clone)]
enum Submitted {
    Scalar(Value),
    Relationship(Uuid),
}

/// A movement application of the record a reversal reverses.
#[derive(sqlx::FromRow)]
struct Application {
    applied_at: chrono::DateTime<chrono::Utc>,
    movement_code: String,
    target_record_id: Uuid,
    balance_code: String,
    amount: Decimal,
    direction: String,
}

/// One row of a target's movement history.
#[derive(sqlx::FromRow)]
struct LedgerRow {
    sequence: i64,
    record_id: Uuid,
    record_blueprint: String,
    movement_code: String,
    balance_code: String,
    amount: Decimal,
    #[sqlx(try_from = "String")]
    direction: MovementDirection,
    applied_at: chrono::DateTime<chrono::Utc>,
}

/// A blueprint revision whose movements a related record's status applies,
/// such as order lines applied by their order's approval.
struct LineBlueprint {
    blueprint_id: Uuid,
    movements: Vec<MovementDefinition>,
}

/// What a movement finds its target by.
struct TargetKey {
    blueprint_id: Uuid,
    version: i64,
    key_code: String,
    hash: String,
    create_values: Vec<NewAttributeValue>,
}
