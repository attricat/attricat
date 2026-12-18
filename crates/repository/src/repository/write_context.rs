//! Per-operation state for one record write.
//!
//! A record write resolves contexts and attributes for every value, then
//! validates statuses, principals and checks against the same definitions.
//! [`WriteContext`] loads the workspace context tree and the record's
//! applicable attributes once, after the record row lock, so those steps read
//! memory instead of repeating the same queries per value and per validator.
//!
//! Published blueprint attributes are immutable, and record-scoped attributes
//! change only under the record lock the writer already holds.

use attricat_blueprint::{BalancePolicy, GeneratedValue};
use attricat_domain::attribute_options::{Cardinality, ContextEditable, ContextFallback};
use attricat_domain::constants::DEFAULT_CONTEXT_CODE;
use attricat_domain::value_type::ValueType;
use std::{
    collections::{BTreeMap, HashSet},
    sync::{Arc, Mutex},
};

use serde_json::Value;
use sqlx::{PgConnection, Postgres, Transaction};
use tokio::sync::OnceCell;
use uuid::Uuid;

use super::{
    AttricatRepository, Record, RepositoryError,
    batch_memo::BatchMemo,
    checks::{EnabledRule, enabled_rules},
    generations::WritePrefetch,
    record_values::{ContextTree, RecordState, RecordValues, load_record},
    validate_attribute_selector_code,
};

/// One attribute that applies to the record: a column of its blueprint
/// revision or an attribute attached to the record itself.
#[derive(Clone, Debug, sqlx::FromRow)]
pub(super) struct WriteAttribute {
    pub id: Uuid,
    pub code: String,
    #[sqlx(try_from = "String")]
    pub value_type: ValueType,
    pub value_schema: Option<Value>,
    pub target_blueprint_codes: Vec<String>,
    pub cardinality: Option<String>,
    pub target_cardinality: Option<String>,
    #[sqlx(try_from = "String")]
    pub context_editable: ContextEditable,
    #[sqlx(try_from = "String")]
    pub context_fallback: ContextFallback,
    pub default_value: Option<Value>,
    /// The relationship path core copies a value from; see
    /// [`super::default_from`].
    pub default_from: Option<String>,
    /// Numbered by core on record creation; clients never write it.
    pub generated: Option<sqlx::types::Json<GeneratedValue>>,
    /// A balance only movements change; clients never write it.
    pub balance: Option<sqlx::types::Json<BalancePolicy>>,
    /// Set by a movement of the record's own blueprint (its result, or a
    /// target clients cannot pick); clients never write it.
    pub movement_managed: bool,
    /// Read by a movement of the record's own blueprint (its quantity, factor
    /// link, key values, reversal link or a target clients pick). A movement applies once, so the
    /// value never changes after it has.
    pub movement_input: bool,
    /// Part of a unique key some movement finds its target by, such as a
    /// stock item's product. Movements already found the record by that key,
    /// so the value never changes once it is set.
    pub movement_key: bool,
    /// Core refuses changes to the value once another record links to
    /// this one; see [`AttricatRepository::ensure_referenced_values_unchanged`].
    pub lock_when_referenced: bool,
    /// Attached to the record itself rather than a blueprint column.
    pub record_scoped: bool,
}

impl WriteAttribute {
    /// The relationship's source and target cardinalities; an unset one is
    /// `many`.
    pub(super) fn relationship_cardinalities(
        &self,
    ) -> Result<(Cardinality, Cardinality), RepositoryError> {
        let decode = |code: Option<&str>| {
            code.map_or(Some(Cardinality::Many), Cardinality::parse)
                .ok_or(RepositoryError::InvalidStoredAttributeValue)
        };
        Ok((
            decode(self.cardinality.as_deref())?,
            decode(self.target_cardinality.as_deref())?,
        ))
    }

    /// Rejects a value write that does not come from core: generated
    /// values, balances and the values a movement sets are system-owned on
    /// every surface, and `owned_records` holds no value at all.
    pub(super) fn ensure_client_writable(&self) -> Result<(), RepositoryError> {
        let attribute = self.code.clone();
        if self.generated.is_some() {
            return Err(RepositoryError::GeneratedAttributeReadonly { attribute });
        }
        if self.balance.is_some() {
            return Err(RepositoryError::BalanceAttributeReadonly { attribute });
        }
        if !self.value_type.holds_values() {
            return Err(RepositoryError::OwnedRecordsReadonly { attribute });
        }
        if self.movement_managed {
            return Err(RepositoryError::MovementAttributeReadonly { attribute });
        }
        Ok(())
    }

    fn declares(&self, key: &str) -> bool {
        self.value_schema
            .as_ref()
            .is_some_and(|schema| schema.get(key).is_some())
    }
}

#[derive(Debug)]
pub(super) struct WriteContext {
    /// The workspace of the record being written.
    workspace_id: Uuid,
    /// The record being written.
    record_id: Uuid,
    pub tree: Arc<ContextTree>,
    attributes: Vec<WriteAttribute>,
    /// The revision's enabled rules, when taken from a matching prefetch.
    pub enabled_rules: Option<Vec<EnabledRule>>,
    /// Read on first use by a relationship write.
    family: OnceCell<FamilyConstraints>,
    /// State derived from the record's values, shared by the validators of
    /// one write. Every value write through this context clears it.
    derived: Mutex<Derived>,
    /// The record is created by this transaction, so a movement's values
    /// are still being set rather than changed.
    pub new_record: bool,
    /// The record moves to another blueprint revision under an explicit
    /// value mapping, which `lock_when_referenced` does not block.
    pub blueprint_migration: bool,
    /// The `(attribute, context)` keys this write gave values so far. A new
    /// record holds no other values, so a key not listed has nothing to
    /// archive or conflict with.
    written: Mutex<HashSet<(Uuid, Option<Uuid>)>>,
    /// The batch this write is part of, whose catalog reads it shares.
    memo: Option<Arc<BatchMemo>>,
}

/// The batch memo slot of a family's relationship constraints.
const FAMILY_CONSTRAINTS_MEMO: &str = "family_constraints";
/// The batch memo slot of a revision's attributes.
const REVISION_ATTRIBUTES_MEMO: &str = "revision_attributes";
/// The batch memo slot of a revision's enabled rules.
const REVISION_RULES_MEMO: &str = "revision_rules";
/// The batch memo slot of the workspace's context tree.
const CONTEXT_TREE_MEMO: &str = "context_tree";
/// The batch memo slot of whether a record a batch operation updates has
/// attributes of its own, by record.
pub(super) const OWN_ATTRIBUTE_RECORDS_MEMO: &str = "own_attribute_records";

#[derive(Debug, Default)]
struct Derived {
    preview: Option<Value>,
    after: Option<Option<RecordValues>>,
}

/// Relationship constraints of the record's blueprint family. They follow
/// the latest published revision, so they are read once per operation
/// rather than per relationship target.
#[derive(Clone, Debug, Default)]
pub(super) struct FamilyConstraints {
    /// Hierarchy kind per relationship field code.
    pub hierarchies: BTreeMap<String, super::structural_constraints::Hierarchy>,
    /// Field codes some published revision limits to one source per target.
    pub target_one_codes: HashSet<String>,
}

impl WriteContext {
    pub(super) async fn load(
        transaction: &mut Transaction<'_, Postgres>,
        workspace_id: Uuid,
        record: &Record,
    ) -> Result<Self, RepositoryError> {
        Self::load_with(transaction, workspace_id, record, None).await
    }

    /// [`Self::load`] taking the context tree and enabled rules from
    /// `prefetch` when the transaction read the same generations.
    pub(super) async fn load_with(
        transaction: &mut Transaction<'_, Postgres>,
        workspace_id: Uuid,
        record: &Record,
        prefetch: Option<&WritePrefetch>,
    ) -> Result<Self, RepositoryError> {
        let tree = match prefetch {
            Some(prefetch) => prefetch.tree.clone(),
            None => Arc::new(ContextTree::load(transaction, workspace_id).await?),
        };
        let enabled_rules = prefetch.map(|prefetch| {
            prefetch
                .rules
                .0
                .get(&(record.blueprint_id, record.blueprint_version))
                .cloned()
                .unwrap_or_default()
        });
        let attributes = Self::load_attributes(transaction, workspace_id, record).await?;
        Ok(Self::assemble(
            workspace_id,
            record,
            tree,
            enabled_rules,
            attributes,
            None,
        ))
    }

    fn assemble(
        workspace_id: Uuid,
        record: &Record,
        tree: Arc<ContextTree>,
        enabled_rules: Option<Vec<EnabledRule>>,
        attributes: Vec<WriteAttribute>,
        memo: Option<Arc<BatchMemo>>,
    ) -> Self {
        Self {
            workspace_id,
            record_id: record.id,
            tree,
            enabled_rules,
            attributes,
            family: OnceCell::new(),
            derived: Mutex::default(),
            new_record: false,
            blueprint_migration: false,
            written: Mutex::default(),
            memo,
        }
    }

    /// Notes that this write gave `record_id` a value for the key.
    pub(super) fn mark_written(
        &self,
        record_id: Uuid,
        attribute_id: Uuid,
        context_id: Option<Uuid>,
    ) {
        if record_id == self.record_id {
            self.written
                .lock()
                .expect("write context lock is not poisoned")
                .insert((attribute_id, context_id));
        }
    }

    /// Whether `record_id` is the new record this write creates and has no
    /// value for the key yet, so there is nothing stored to archive or to
    /// conflict with.
    pub(super) fn unwritten_key(
        &self,
        record_id: Uuid,
        attribute_id: Uuid,
        context_id: Option<Uuid>,
    ) -> bool {
        self.new_record
            && record_id == self.record_id
            && !self
                .written
                .lock()
                .expect("write context lock is not poisoned")
                .contains(&(attribute_id, context_id))
    }

    fn derived(&self) -> std::sync::MutexGuard<'_, Derived> {
        self.derived
            .lock()
            .expect("write context lock is not poisoned")
    }

    /// Forgets state derived from values; call after writing a value.
    pub(super) fn values_changed(&self) {
        *self.derived() = Derived::default();
    }

    /// The record's preview projection for its current values.
    pub(super) async fn preview(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        record_id: Uuid,
    ) -> Result<Value, RepositoryError> {
        if let Some(preview) = self.derived().preview.clone() {
            return Ok(preview);
        }
        let preview =
            AttricatRepository::build_preview_projection(transaction, self.workspace_id, record_id)
                .await?;
        self.derived().preview = Some(preview.clone());
        Ok(preview)
    }

    /// The record's current values, as `load_record(.., RecordState::After)`.
    pub(super) async fn after_record(
        &self,
        connection: &mut PgConnection,
        workspace_id: Uuid,
        record_id: Uuid,
    ) -> Result<Option<RecordValues>, RepositoryError> {
        if let Some(record) = self.derived().after.clone() {
            return Ok(record);
        }
        let record = load_record(connection, workspace_id, record_id, RecordState::After).await?;
        self.derived().after = Some(record.clone());
        Ok(record)
    }

    pub(super) async fn family_constraints(
        &self,
        connection: &mut PgConnection,
        workspace_id: Uuid,
        blueprint_id: Uuid,
    ) -> Result<&FamilyConstraints, RepositoryError> {
        self.family
            .get_or_try_init(|| async {
                if let Some(family) = self.memo.as_ref().and_then(|memo| {
                    memo.cached::<FamilyConstraints>(FAMILY_CONSTRAINTS_MEMO, &blueprint_id)
                }) {
                    return Ok(family);
                }
                let hierarchies = super::structural_constraints::enforced_hierarchies(
                    &mut *connection,
                    workspace_id,
                    blueprint_id,
                )
                .await?;
                let target_one_codes = sqlx::query_scalar::<_, String>(
                    "SELECT DISTINCT a.code FROM attributes a JOIN blueprints b ON b.id = a.blueprint_id AND b.version = a.blueprint_version WHERE a.blueprint_id = $1 AND a.target_cardinality = 'one' AND a.workspace_id = $2 AND a.deleted_at IS NULL AND b.status = 'published' AND b.deleted_at IS NULL",
                )
                .bind(blueprint_id)
                .bind(workspace_id)
                .fetch_all(&mut *connection)
                .await?
                .into_iter()
                .collect();
                let family = FamilyConstraints {
                    hierarchies,
                    target_one_codes,
                };
                if let Some(memo) = &self.memo {
                    memo.cache(FAMILY_CONSTRAINTS_MEMO, &blueprint_id, family.clone());
                }
                Ok::<_, RepositoryError>(family)
            })
            .await
    }

    pub(super) fn by_id(&self, id: Uuid) -> Option<&WriteAttribute> {
        self.attributes.iter().find(|attribute| attribute.id == id)
    }

    async fn load_attributes(
        connection: &mut PgConnection,
        workspace_id: Uuid,
        record: &Record,
    ) -> Result<Vec<WriteAttribute>, RepositoryError> {
        Ok(sqlx::query_as::<_, WriteAttribute>(
            r#"SELECT id, code, value_type, value_schema,
                      CASE WHEN cardinality(target_blueprint_codes) > 0 THEN target_blueprint_codes WHEN target_blueprint_code IS NULL THEN '{}'::text[] ELSE ARRAY[target_blueprint_code] END AS target_blueprint_codes,
                      cardinality, target_cardinality, context_editable, context_fallback, default_value,
                      default_from, generated, balance, lock_when_referenced,
                      record_id IS NULL AND EXISTS (
                          SELECT 1 FROM blueprints b, jsonb_array_elements(b.movements) movement
                          WHERE b.workspace_id = attributes.workspace_id
                            AND b.id = attributes.blueprint_id AND b.version = attributes.blueprint_version
                            AND (attributes.code = movement ->> 'result'
                                 OR (attributes.code = movement -> 'target' ->> 'relationship'
                                     AND NOT COALESCE((movement -> 'target' ->> 'editable')::boolean, false)))
                      ) AS movement_managed,
                      record_id IS NULL AND EXISTS (
                          SELECT 1 FROM blueprints b, jsonb_array_elements(b.movements) movement
                          WHERE b.workspace_id = attributes.workspace_id
                            AND b.id = attributes.blueprint_id AND b.version = attributes.blueprint_version
                            AND (attributes.code IN (movement ->> 'quantity',
                                                     movement -> 'factor' ->> 'relationship',
                                                     movement -> 'reversal' ->> 'relationship')
                                 OR (attributes.code = movement -> 'target' ->> 'relationship'
                                     AND COALESCE((movement -> 'target' ->> 'editable')::boolean, false))
                                 OR EXISTS (SELECT 1 FROM jsonb_each_text(movement -> 'target' -> 'values') source
                                            WHERE source.value = attributes.code))
                      ) AS movement_input,
                      record_id IS NULL AND EXISTS (
                          SELECT 1 FROM blueprints own
                          CROSS JOIN jsonb_array_elements(own.unique_keys) unique_key
                          JOIN blueprints document ON document.workspace_id = own.workspace_id
                           AND document.deleted_at IS NULL AND document.movements <> '[]'::jsonb
                          CROSS JOIN jsonb_array_elements(document.movements) movement
                          WHERE own.workspace_id = attributes.workspace_id
                            AND own.id = attributes.blueprint_id AND own.version = attributes.blueprint_version
                            AND movement -> 'target' ->> 'blueprint' = own.code
                            AND unique_key ->> 'code' = movement -> 'target' ->> 'key'
                            AND unique_key -> 'attributes' ? attributes.code
                      ) AS movement_key,
                      record_id IS NOT NULL AS record_scoped
               FROM attributes
               WHERE ((blueprint_id = $1 AND blueprint_version = $2) OR record_id = $3)
                 AND workspace_id = $4
                 AND deleted_at IS NULL
               ORDER BY record_id IS NOT NULL, position, id"#,
        )
        .bind(record.blueprint_id)
        .bind(record.blueprint_version)
        .bind(record.id)
        .bind(workspace_id)
        .fetch_all(connection)
        .await?)
    }

    pub(super) fn attributes(&self) -> &[WriteAttribute] {
        &self.attributes
    }

    /// The attribute named by exactly one of an ID or a code, with the same
    /// errors as resolving it in SQL.
    pub(super) fn attribute(
        &self,
        attribute_id: Option<Uuid>,
        attribute_code: Option<&str>,
    ) -> Result<&WriteAttribute, RepositoryError> {
        match (attribute_id, attribute_code) {
            (Some(id), None) => self.by_id(id),
            (None, Some(code)) => {
                validate_attribute_selector_code(code)?;
                self.by_code(code)
            }
            _ => return Err(RepositoryError::InvalidAttributeSelector),
        }
        .ok_or(RepositoryError::AttributeNotApplicable)
    }

    pub(super) fn by_code(&self, code: &str) -> Option<&WriteAttribute> {
        self.attributes
            .iter()
            .find(|attribute| attribute.code == code)
    }

    /// The `default` context, or an explicitly named existing context.
    pub(super) fn resolve_context(
        &self,
        context_id: Option<Uuid>,
    ) -> Result<Uuid, RepositoryError> {
        let context_id = match context_id {
            Some(context_id) => context_id,
            None => self.default_context_id()?,
        };
        self.tree
            .get(context_id)
            .map(|node| node.id)
            .ok_or(RepositoryError::InvalidContext)
    }

    pub(super) fn default_context_id(&self) -> Result<Uuid, RepositoryError> {
        self.tree
            .nodes()
            .iter()
            .find(|node| node.code == DEFAULT_CONTEXT_CODE)
            .map(|node| node.id)
            .ok_or(RepositoryError::InvalidContext)
    }

    /// Attributes editable only in `default` reject every other context.
    pub(super) fn ensure_editable(
        &self,
        context_id: Option<Uuid>,
        context_editable: ContextEditable,
    ) -> Result<(), RepositoryError> {
        if context_editable == ContextEditable::Default {
            let context_id = context_id.ok_or(RepositoryError::InvalidContext)?;
            if self
                .tree
                .get(context_id)
                .is_none_or(|node| node.code != DEFAULT_CONTEXT_CODE)
            {
                return Err(RepositoryError::DefaultContextOnly);
            }
        }
        Ok(())
    }

    /// `(id, code, value_schema, context_fallback)` of status attributes.
    pub(super) fn status_attributes(&self) -> Vec<(Uuid, String, Value, ContextFallback)> {
        self.attributes
            .iter()
            .filter(|attribute| attribute.declares(attricat_validation::status::STATUS_KEY))
            .map(|attribute| {
                (
                    attribute.id,
                    attribute.code.clone(),
                    attribute.value_schema.clone().unwrap_or(Value::Null),
                    attribute.context_fallback,
                )
            })
            .collect()
    }

    /// `(code, value_schema)` of principal (assignment) attributes.
    pub(super) fn principal_attributes(&self) -> Vec<(String, Value)> {
        self.attributes
            .iter()
            .filter(|attribute| attribute.declares(attricat_validation::principal::PRINCIPAL_KEY))
            .map(|attribute| {
                (
                    attribute.code.clone(),
                    attribute.value_schema.clone().unwrap_or(Value::Null),
                )
            })
            .collect()
    }
}

impl AttricatRepository {
    /// The workspace's context tree, read once per batch.
    pub(super) async fn context_tree_in(
        &self,
        connection: &mut PgConnection,
    ) -> Result<Arc<ContextTree>, RepositoryError> {
        // Context changes take the workspace's record-writes lock
        // exclusively, which every batch holds shared until it commits.
        if let Some(tree) = self
            .batch_memo()
            .and_then(|memo| memo.cached::<Arc<ContextTree>>(CONTEXT_TREE_MEMO, &()))
        {
            return Ok(tree);
        }
        let tree = Arc::new(ContextTree::load(connection, self.workspace_id.0).await?);
        if let Some(memo) = self.batch_memo() {
            memo.cache(CONTEXT_TREE_MEMO, &(), tree.clone());
        }
        Ok(tree)
    }

    /// The write context of `record`, taking state from `prefetch` as
    /// [`WriteContext::load_with`] does, and in a batch sharing the reads of
    /// the batch's other operations.
    pub(super) async fn write_context(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        record: &Record,
        prefetch: Option<&WritePrefetch>,
    ) -> Result<WriteContext, RepositoryError> {
        let workspace_id = self.workspace_id.0;
        let Some(memo) = &self.batch_memo else {
            return WriteContext::load_with(transaction, workspace_id, record, prefetch).await;
        };
        let tree = match prefetch {
            Some(prefetch) => prefetch.tree.clone(),
            None => self.context_tree_in(transaction).await?,
        };
        let revision = (record.blueprint_id, record.blueprint_version);
        let enabled_rules = match prefetch {
            Some(prefetch) => prefetch.rules.0.get(&revision).cloned().unwrap_or_default(),
            None => match memo.cached::<Vec<EnabledRule>>(REVISION_RULES_MEMO, &revision) {
                Some(rules) => rules,
                None => {
                    let rules = enabled_rules(
                        transaction,
                        workspace_id,
                        record.blueprint_id,
                        record.blueprint_version,
                    )
                    .await?;
                    memo.cache(REVISION_RULES_MEMO, &revision, rules.clone());
                    rules
                }
            },
        };
        // A record the batch created, or one it found without attributes of
        // its own, has exactly its revision's attributes.
        let revision_only = memo.created(record.id)
            || memo.cached::<bool>(OWN_ATTRIBUTE_RECORDS_MEMO, &record.id) == Some(false);
        let attributes = if revision_only {
            match memo.cached::<Vec<WriteAttribute>>(REVISION_ATTRIBUTES_MEMO, &revision) {
                Some(attributes) => attributes,
                None => {
                    let attributes =
                        WriteContext::load_attributes(transaction, workspace_id, record).await?;
                    memo.cache(REVISION_ATTRIBUTES_MEMO, &revision, attributes.clone());
                    attributes
                }
            }
        } else {
            WriteContext::load_attributes(transaction, workspace_id, record).await?
        };
        Ok(WriteContext::assemble(
            workspace_id,
            record,
            tree,
            Some(enabled_rules),
            attributes,
            Some(memo.clone()),
        ))
    }
}
