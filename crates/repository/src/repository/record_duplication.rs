//! Record duplication: a copy of a record and of the records that are part
//! of it through its `owned_records` attributes, owned records of those
//! included, in one transaction. A blueprint without `duplicate` cannot have
//! its records duplicated.

use super::owned_records::{OwnedLevels, OwnedRecordRow};
use super::record_commands::{ChosenIdRecordCreate, CreateFileValues};
use super::structural_constraints::{UniqueKeyScope, enforced_unique_keys};
use super::*;
use crate::model::{
    DuplicatePreview, DuplicatedRecord, NewAttributeValue, NewFileAttributeValue, OwnedRecordCount,
};
use attricat_blueprint::{DuplicatePolicy, MovementDefinition};
use attricat_validation::system_tags::is_core_system_tag;
use std::collections::BTreeMap;
use std::collections::HashMap;
use std::collections::hash_map::Entry;

/// Owned records one duplicate copies at most, over every level.
pub const MAX_OWNED_RECORD_COPIES: usize = 500;

/// Which values of one blueprint revision's records a copy leaves out or
/// replaces.
struct CopyRules {
    blueprint_code: String,
    /// The revision's `duplicate` policy; `None` when its records cannot be
    /// duplicated on their own.
    policy: Option<DuplicatePolicy>,
    default_context_id: Uuid,
    /// Attributes of enforced unique keys, by the key's scope.
    key_scopes: HashMap<String, UniqueKeyScope>,
    core_assigned: HashSet<String>,
    readonly: HashSet<String>,
    required: HashSet<String>,
}

impl CopyRules {
    /// Values the copy starts with instead of the source's.
    fn replaced_values(&self) -> Option<&BTreeMap<String, Value>> {
        self.policy
            .as_ref()
            .map(|policy| &policy.values)
            .filter(|values| !values.is_empty())
    }

    fn replaces(&self, attribute_code: &str) -> bool {
        self.replaced_values()
            .is_some_and(|values| values.contains_key(attribute_code))
    }

    /// Values of enforced `unique_keys` attributes are left out, because the
    /// copy could never share them with its source: default-context values
    /// for workspace-scoped keys and every context's values for
    /// context-scoped keys. Values only core writes are left out too, and so
    /// are values of `readonly` attributes unless the record schema requires
    /// them.
    fn copied(&self, attribute_code: &str, context_id: Option<Uuid>) -> bool {
        !self.core_assigned.contains(attribute_code)
            && (!self.readonly.contains(attribute_code) || self.required.contains(attribute_code))
            && self
                .key_scopes
                .get(attribute_code)
                .is_none_or(|scope| match scope {
                    UniqueKeyScope::Context => false,
                    UniqueKeyScope::Workspace => {
                        context_id.is_some_and(|id| id != self.default_context_id)
                    }
                })
    }

    /// Whether a duplicate may supply the attribute's default-context value:
    /// the copy leaves that value out because of a unique key, and core does
    /// not assign it.
    fn takes_value(&self, attribute_code: &str) -> bool {
        self.key_scopes.contains_key(attribute_code) && !self.core_assigned.contains(attribute_code)
    }

    /// Unique key attributes the record schema requires whose values the
    /// copy leaves out, in code order.
    fn required_values(&self) -> Vec<String> {
        let mut attributes = self
            .required
            .iter()
            .filter(|code| self.takes_value(code))
            .cloned()
            .collect::<Vec<_>>();
        attributes.sort_unstable();
        attributes
    }

    /// A copy without a value the record schema requires could never be
    /// saved, so the duplicate names those attributes instead, unless the
    /// caller `supplied` them.
    fn ensure_required_keys_copied(
        &self,
        supplied: &HashSet<String>,
    ) -> Result<(), RepositoryError> {
        let attributes = self
            .required_values()
            .into_iter()
            .filter(|code| !supplied.contains(code))
            .collect::<Vec<_>>();
        if attributes.is_empty() {
            return Ok(());
        }
        Err(RepositoryError::DuplicateNeedsUniqueValues {
            blueprint_code: self.blueprint_code.clone(),
            attributes,
        })
    }
}

/// A record to create, copied from `source_id`.
struct PlannedCopy {
    source_id: Uuid,
    blueprint_id: Uuid,
    blueprint_version: i64,
    values: Vec<NewAttributeValue>,
    files: Vec<NewFileAttributeValue>,
    system_tags: Vec<String>,
    system_metadata: Value,
    /// For an owned record: its back link and the source record it is part
    /// of, whose copy it links to instead.
    owner: Option<(String, Uuid)>,
}

impl AttricatRepository {
    /// Copies a record's blueprint values, relationships and file references
    /// into a new record, with the rules of [`CopyRules`], when its blueprint
    /// declares `duplicate`. Its `values` replace the source's on the copy.
    /// Live records that are part of it through its `owned_records`
    /// attributes are copied in the same transaction, nested ones too, each with its own blueprint's rules and values and linked to the
    /// copy of its owner. The copies of one level keep their source order. A
    /// unique key that includes the owning relationship cannot conflict
    /// under a new owner, so an owned record keeps its values.
    ///
    /// `values` give the copy, in the default context, values of unique key
    /// attributes it leaves out, such as a new SKU; values of other
    /// attributes are refused. They go through the create's validation like
    /// any other value.
    ///
    /// The duplicate fails as a whole when a record schema requires a unique
    /// value the copy would lack and `values` does not supply it, when the caller cannot read an owned
    /// record, when there are more owned records than
    /// [`MAX_OWNED_RECORD_COPIES`], or when an owned record's copy would post
    /// a movement or look posted without one (see
    /// [`Self::ensure_line_movements_repeatable`]). A record reached twice,
    /// through an ownership cycle, is copied once.
    pub async fn duplicate_record(
        &self,
        record_id: Uuid,
        values: Vec<NewAttributeValue>,
    ) -> Result<DuplicatedRecord, RepositoryError> {
        let source = self
            .get_record(record_id)
            .await?
            .ok_or(RepositoryError::NotFound("record"))?;
        // Creating needs only a workspace write grant; the copy must not show
        // the caller values of a record they cannot read.
        self.ensure_actor_may(
            &mut *self.pool.acquire().await?,
            Permission::RecordsRead,
            &[source.id],
        )
        .await?;
        let default_context_id = self.default_context_id(&self.pool).await?;
        let mut rules: HashMap<(Uuid, i64, Option<String>), CopyRules> = HashMap::new();
        let root_rules = self
            .copy_rules(
                source.blueprint_id,
                source.blueprint_version,
                default_context_id,
                None,
            )
            .await?;
        if root_rules.policy.is_none() {
            return Err(RepositoryError::DuplicateDisabled {
                blueprint_code: root_rules.blueprint_code,
            });
        }
        let supplied = self
            .supplied_values(
                source.blueprint_id,
                source.blueprint_version,
                &root_rules,
                values,
            )
            .await?;
        let supplied_codes = supplied
            .iter()
            .filter_map(|value| match value {
                NewAttributeValue::Scalar { attribute_code, .. }
                | NewAttributeValue::Relationship { attribute_code, .. } => attribute_code.clone(),
            })
            .collect::<HashSet<_>>();
        root_rules.ensure_required_keys_copied(&supplied_codes)?;
        rules.insert(
            (source.blueprint_id, source.blueprint_version, None),
            root_rules,
        );
        let levels = self
            .owned_records(
                &mut *self.pool.acquire().await?,
                source.id,
                default_context_id,
            )
            .await?;
        self.ensure_owned_records_readable(&levels).await?;
        for row in levels.iter().flatten() {
            let key = (
                row.blueprint_id,
                row.blueprint_version,
                Some(row.attribute_code.clone()),
            );
            if let Entry::Vacant(entry) = rules.entry(key) {
                let owned_rules = self
                    .copy_rules(
                        row.blueprint_id,
                        row.blueprint_version,
                        default_context_id,
                        Some(&row.attribute_code),
                    )
                    .await?;
                owned_rules.ensure_required_keys_copied(&HashSet::new())?;
                entry.insert(owned_rules);
            }
        }

        self.ensure_line_movements_repeatable(&source, &levels, &rules)
            .await?;
        let mut root = self
            .planned_copy(
                source.id,
                source.blueprint_id,
                source.blueprint_version,
                source.system_tags,
                source.system_metadata,
                None,
                &rules[&(source.blueprint_id, source.blueprint_version, None)],
            )
            .await?;
        root.values.extend(supplied);
        let mut planned_levels = Vec::with_capacity(levels.len());
        for level in &levels {
            let mut planned = Vec::with_capacity(level.len());
            for row in level {
                let rules = &rules[&(
                    row.blueprint_id,
                    row.blueprint_version,
                    Some(row.attribute_code.clone()),
                )];
                planned.push(
                    self.planned_copy(
                        row.id,
                        row.blueprint_id,
                        row.blueprint_version,
                        row.system_tags.clone(),
                        row.system_metadata.clone(),
                        Some((row.attribute_code.clone(), row.owner_id)),
                        rules,
                    )
                    .await?,
                );
            }
            planned_levels.push(planned);
        }

        // Every copy, its file references and its audit/event commit
        // together, so a failed copy cannot leave a partial duplicate
        // behind. The create links the files before it validates the copy,
        // so a record schema that requires a file attribute is satisfied.
        let repository = self.tracking_record_mutations().copying_owned_records();
        let mut transaction = self.pool.begin().await?;
        // Owned copies link back to their owners, and the source check below
        // needs the relationship lock too; taking it before the first record
        // lock keeps the documented lock order.
        repository
            .lock_relationship_cardinality_writes(&mut transaction)
            .await?;
        let (record, changes, event) = repository
            .create_record_in_transaction(&mut transaction, root.into_create(Uuid::new_v4(), None))
            .await?;
        repository
            .stage_record_mutation_as(&mut transaction, changes, event, RecordMutation::Duplicated)
            .await?;
        let mut copies = HashMap::from([(source.id, record.id)]);
        let mut owned_copy_ids = Vec::new();
        for level in planned_levels {
            // Copies share the transaction's creation time, so lists that
            // order by creation fall back to the ID: ascending IDs keep the
            // source order.
            let mut ids = level.iter().map(|_| Uuid::new_v4()).collect::<Vec<_>>();
            ids.sort_unstable();
            for (copy, id) in level.into_iter().zip(ids) {
                let owner_copy = copy
                    .owner
                    .as_ref()
                    .and_then(|(_, owner)| copies.get(owner).copied())
                    .expect("an owner is copied a level before the records it owns");
                let source_id = copy.source_id;
                let (_, changes, event) = repository
                    .create_record_in_transaction(
                        &mut transaction,
                        copy.into_create(id, Some(owner_copy)),
                    )
                    .await?;
                repository
                    .stage_record_mutation_as(
                        &mut transaction,
                        changes,
                        event,
                        RecordMutation::Duplicated,
                    )
                    .await?;
                copies.insert(source_id, id);
                owned_copy_ids.push(id);
            }
        }
        // A copy whose status (or create) applies a movement would post it
        // again. Copying owned records never posts movements, so the whole
        // duplicate rolls back; `duplicate.values` can start copies at a
        // status that posts nothing.
        let posted: Vec<Uuid> = sqlx::query_scalar(
            "SELECT DISTINCT record_id FROM record_movement_applications WHERE workspace_id = $1 AND record_id = ANY($2)",
        )
        .bind(self.workspace_id.0)
        .bind(&owned_copy_ids)
        .fetch_all(&mut *transaction)
        .await?;
        if !posted.is_empty() {
            let sources: HashSet<Uuid> = copies
                .iter()
                .filter(|(_, copy)| posted.contains(copy))
                .map(|(source, _)| *source)
                .collect();
            return Err(RepositoryError::DuplicateOwnedMovementsApplied {
                blueprint_codes: blueprint_codes(&levels, |row| sources.contains(&row.id)),
            });
        }
        // The sources were read before the transaction. Under the relationship
        // lock, held since the transaction began, no line can be linked or
        // unlinked; with the sources locked none can be deleted. If the set
        // changed in between, the copy would not match its source.
        let mut source_ids = levels
            .iter()
            .flatten()
            .map(|row| row.id)
            .collect::<Vec<_>>();
        source_ids.push(source.id);
        source_ids.sort_unstable();
        let live: Vec<Uuid> = sqlx::query_scalar(
            "SELECT id FROM records WHERE workspace_id = $1 AND id = ANY($2) AND deleted_at IS NULL ORDER BY id FOR SHARE",
        )
        .bind(self.workspace_id.0)
        .bind(&source_ids)
        .fetch_all(&mut *transaction)
        .await?;
        let current = self
            .owned_records(&mut transaction, source.id, default_context_id)
            .await?;
        let mut current_ids = current
            .iter()
            .flatten()
            .map(|row| row.id)
            .collect::<Vec<_>>();
        current_ids.push(source.id);
        current_ids.sort_unstable();
        if live != source_ids || current_ids != source_ids {
            return Err(RepositoryError::StaleRecord);
        }
        transaction.commit().await?;
        repository.count_committed_record_mutations();
        Ok(DuplicatedRecord {
            record,
            owned_records: owned_record_counts(&levels),
        })
    }

    /// What [`Self::duplicate_record`] would copy along with the record: the
    /// owned records the caller can read, per blueprint. It does not check
    /// whether the duplicate would succeed.
    pub async fn duplicate_preview(
        &self,
        record_id: Uuid,
    ) -> Result<DuplicatePreview, RepositoryError> {
        let source = self
            .get_record(record_id)
            .await?
            .ok_or(RepositoryError::NotFound("record"))?;
        self.ensure_actor_may(
            &mut *self.pool.acquire().await?,
            Permission::RecordsRead,
            &[source.id],
        )
        .await?;
        let default_context_id = self.default_context_id(&self.pool).await?;
        let rules = self
            .copy_rules(
                source.blueprint_id,
                source.blueprint_version,
                default_context_id,
                None,
            )
            .await?;
        if rules.policy.is_none() {
            return Err(RepositoryError::DuplicateDisabled {
                blueprint_code: rules.blueprint_code,
            });
        }
        let required_values = rules.required_values();
        let mut levels = self
            .owned_records(
                &mut *self.pool.acquire().await?,
                source.id,
                default_context_id,
            )
            .await?;
        let ids = levels
            .iter()
            .flatten()
            .map(|row| row.id)
            .collect::<Vec<_>>();
        if let Some(readable) = self.actor_readable_record_ids(&ids).await? {
            for level in &mut levels {
                level.retain(|row| readable.contains(&row.id));
            }
        }
        Ok(DuplicatePreview {
            owned_records: owned_record_counts(&levels),
            required_values,
        })
    }

    /// The caller's `values` for the copy, each named by its attribute code
    /// in the default context. Only values of attributes the copy leaves out
    /// because of a unique key are taken (see [`CopyRules::takes_value`]).
    async fn supplied_values(
        &self,
        blueprint_id: Uuid,
        blueprint_version: i64,
        rules: &CopyRules,
        values: Vec<NewAttributeValue>,
    ) -> Result<Vec<NewAttributeValue>, RepositoryError> {
        if values.is_empty() {
            return Ok(values);
        }
        let attributes: Vec<(Uuid, String)> = sqlx::query_as(
            "SELECT id, code FROM attributes WHERE workspace_id = $1 AND blueprint_id = $2 AND blueprint_version = $3 AND deleted_at IS NULL",
        )
        .bind(self.workspace_id.0)
        .bind(blueprint_id)
        .bind(blueprint_version)
        .fetch_all(&self.pool)
        .await?;
        let code_of = |attribute_id: Option<Uuid>, attribute_code: Option<String>| {
            attributes
                .iter()
                .find(|(id, code)| match (&attribute_code, attribute_id) {
                    (Some(wanted), _) => code == wanted,
                    (None, Some(wanted)) => *id == wanted,
                    (None, None) => false,
                })
                .map(|(_, code)| code.clone())
                .ok_or(RepositoryError::AttributeNotApplicable)
        };
        let checked = |code: String, context_id: Option<Uuid>| {
            if context_id.is_some_and(|id| id != rules.default_context_id) {
                return Err(RepositoryError::DefaultContextOnly);
            }
            if !rules.takes_value(&code) {
                return Err(RepositoryError::DuplicateValueNotAccepted {
                    attribute_code: code,
                });
            }
            Ok(code)
        };
        values
            .into_iter()
            .map(|value| {
                Ok(match value {
                    NewAttributeValue::Scalar {
                        attribute_id,
                        attribute_code,
                        context_id,
                        value,
                    } => NewAttributeValue::Scalar {
                        attribute_id: None,
                        attribute_code: Some(checked(
                            code_of(attribute_id, attribute_code)?,
                            context_id,
                        )?),
                        context_id: None,
                        value,
                    },
                    NewAttributeValue::Relationship {
                        attribute_id,
                        attribute_code,
                        context_id,
                        target_record_id,
                    } => NewAttributeValue::Relationship {
                        attribute_id: None,
                        attribute_code: Some(checked(
                            code_of(attribute_id, attribute_code)?,
                            context_id,
                        )?),
                        context_id: None,
                        target_record_id,
                    },
                })
            })
            .collect()
    }

    /// The live records owned by `root_id`, level by level, up to
    /// [`MAX_OWNED_RECORD_COPIES`] of them.
    async fn owned_records(
        &self,
        connection: &mut sqlx::PgConnection,
        root_id: Uuid,
        default_context_id: Uuid,
    ) -> Result<OwnedLevels, RepositoryError> {
        self.owned_record_levels(
            connection,
            &[root_id],
            default_context_id,
            MAX_OWNED_RECORD_COPIES,
            || RepositoryError::DuplicateOwnedRecordsExceeded {
                max_records: MAX_OWNED_RECORD_COPIES,
                max_depth: MAX_OWNED_RECORD_DEPTH,
            },
        )
        .await
    }

    /// The caller must be able to read every record it copies, or the copy
    /// would show it values it cannot see.
    async fn ensure_owned_records_readable(
        &self,
        levels: &OwnedLevels,
    ) -> Result<(), RepositoryError> {
        let ids = levels
            .iter()
            .flatten()
            .map(|row| row.id)
            .collect::<Vec<_>>();
        if ids.is_empty() {
            return Ok(());
        }
        let Some(readable) = self.actor_readable_record_ids(&ids).await? else {
            return Ok(());
        };
        if ids.iter().all(|id| readable.contains(id)) {
            return Ok(());
        }
        Err(RepositoryError::DuplicateOwnedRecordsForbidden {
            blueprint_codes: blueprint_codes(levels, |row| !readable.contains(&row.id)),
        })
    }

    /// An owned record whose movement applied when its owner's status
    /// changed (a line trigger) is copied without it: its copy is created
    /// after its owner's copy, so the trigger never fires for it. That is
    /// right only when the owner's copy starts before the trigger, so the
    /// owner's blueprint must replace the trigger's status in
    /// `duplicate.values` with another value. Movements applied on create or
    /// by the record's own status apply again on the copy unless its values
    /// say otherwise; the duplicate refuses copies that would post.
    async fn ensure_line_movements_repeatable(
        &self,
        source: &Record,
        levels: &OwnedLevels,
        rules: &HashMap<(Uuid, i64, Option<String>), CopyRules>,
    ) -> Result<(), RepositoryError> {
        let ids = levels
            .iter()
            .flatten()
            .map(|row| row.id)
            .collect::<Vec<_>>();
        if ids.is_empty() {
            return Ok(());
        }
        let applied: Vec<(Uuid, String)> = sqlx::query_as(
            "SELECT record_id, movement_code FROM record_movement_applications WHERE workspace_id = $1 AND record_id = ANY($2)",
        )
        .bind(self.workspace_id.0)
        .bind(&ids)
        .fetch_all(&self.pool)
        .await?;
        if applied.is_empty() {
            return Ok(());
        }
        let rows: HashMap<Uuid, &OwnedRecordRow> =
            levels.iter().flatten().map(|row| (row.id, row)).collect();
        let owner_rules = |owner_id: Uuid| -> Option<&CopyRules> {
            let key = match rows.get(&owner_id) {
                Some(owner) => (
                    owner.blueprint_id,
                    owner.blueprint_version,
                    Some(owner.attribute_code.clone()),
                ),
                None if owner_id == source.id => {
                    (source.blueprint_id, source.blueprint_version, None)
                }
                None => return None,
            };
            rules.get(&key)
        };
        let mut movements: HashMap<(Uuid, i64), Vec<MovementDefinition>> = HashMap::new();
        let mut refused: HashSet<Uuid> = HashSet::new();
        for (record_id, movement_code) in applied {
            let row = rows[&record_id];
            let key = (row.blueprint_id, row.blueprint_version);
            if let Entry::Vacant(entry) = movements.entry(key) {
                let stored: Value = sqlx::query_scalar(
                    "SELECT movements FROM blueprints WHERE workspace_id = $1 AND id = $2 AND version = $3",
                )
                .bind(self.workspace_id.0)
                .bind(row.blueprint_id)
                .bind(row.blueprint_version)
                .fetch_one(&self.pool)
                .await?;
                entry.insert(
                    serde_json::from_value(stored)
                        .map_err(|error| RepositoryError::SearchInvariant(error.to_string()))?,
                );
            }
            let Some(movement) = movements[&key]
                .iter()
                .find(|movement| movement.code == movement_code)
            else {
                continue;
            };
            let replaced = owner_rules(row.owner_id).and_then(CopyRules::replaced_values);
            let unsafe_trigger = movement.apply_on.iter().any(|trigger| {
                trigger.relationship.as_deref() == Some(row.attribute_code.as_str())
                    && replaced
                        .and_then(|values| values.get(&trigger.attribute))
                        .is_none_or(|value| value.as_str() == Some(trigger.to.as_str()))
            });
            if unsafe_trigger {
                refused.insert(record_id);
            }
        }
        if refused.is_empty() {
            return Ok(());
        }
        Err(RepositoryError::DuplicateOwnedMovementsApplied {
            blueprint_codes: blueprint_codes(levels, |row| refused.contains(&row.id)),
        })
    }

    /// The [`CopyRules`] of a revision's records. An owned record's copy
    /// links to a new owner, so keys that include its back link
    /// (`owning_attribute`) cannot conflict and are not applied.
    async fn copy_rules(
        &self,
        blueprint_id: Uuid,
        blueprint_version: i64,
        default_context_id: Uuid,
        owning_attribute: Option<&str>,
    ) -> Result<CopyRules, RepositoryError> {
        let (blueprint_code, record_schema, policy): (String, Option<Value>, Option<Value>) =
            sqlx::query_as(
                "SELECT code, record_schema, duplicate FROM blueprints WHERE workspace_id = $1 AND id = $2 AND version = $3",
            )
        .bind(self.workspace_id.0)
        .bind(blueprint_id)
        .bind(blueprint_version)
        .fetch_one(&self.pool)
        .await?;
        let required = record_schema
            .as_ref()
            .and_then(|schema| schema.get("required"))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect();
        let mut connection = self.pool.acquire().await?;
        let mut key_scopes = HashMap::new();
        for key in enforced_unique_keys(&mut connection, self.workspace_id.0, blueprint_id).await? {
            if owning_attribute.is_some_and(|owning| key.attributes.iter().any(|a| a == owning)) {
                continue;
            }
            for code in key.attributes {
                let scope = key_scopes.entry(code).or_insert(key.scope);
                if key.scope == UniqueKeyScope::Context {
                    *scope = UniqueKeyScope::Context;
                }
            }
        }
        drop(connection);
        let policy = policy
            .map(serde_json::from_value::<DuplicatePolicy>)
            .transpose()
            .map_err(|error| RepositoryError::SearchInvariant(error.to_string()))?;
        Ok(CopyRules {
            blueprint_code,
            policy,
            default_context_id,
            key_scopes,
            core_assigned: self
                .core_assigned_attribute_codes(blueprint_id, blueprint_version)
                .await?,
            readonly: self
                .readonly_attribute_codes(blueprint_id, blueprint_version)
                .await?,
            required,
        })
    }

    /// Codes of the revision's `readonly` attributes.
    async fn readonly_attribute_codes(
        &self,
        blueprint_id: Uuid,
        blueprint_version: i64,
    ) -> Result<HashSet<String>, RepositoryError> {
        Ok(sqlx::query_scalar::<_, String>(
            "SELECT code FROM attributes WHERE workspace_id = $1 AND blueprint_id = $2 AND blueprint_version = $3 AND readonly AND deleted_at IS NULL",
        )
        .bind(self.workspace_id.0)
        .bind(blueprint_id)
        .bind(blueprint_version)
        .fetch_all(&self.pool)
        .await?
        .into_iter()
        .collect())
    }

    /// The values, file references and annotations a copy of `source_id`
    /// starts with.
    #[allow(clippy::too_many_arguments)]
    async fn planned_copy(
        &self,
        source_id: Uuid,
        blueprint_id: Uuid,
        blueprint_version: i64,
        system_tags: Vec<String>,
        system_metadata: Value,
        owner: Option<(String, Uuid)>,
        rules: &CopyRules,
    ) -> Result<PlannedCopy, RepositoryError> {
        // File references are grouped by attribute and context, in order, so
        // each list is written once instead of archiving every partial list.
        let mut files: Vec<NewFileAttributeValue> = Vec::new();
        let mut values: Vec<NewAttributeValue> = self
            .form_values(source_id)
            .await?
            .into_iter()
            .filter_map(|value| match value {
                FormAttributeValue::Scalar {
                    attribute_code,
                    context_id,
                    value,
                } => (rules.copied(&attribute_code, context_id)
                    && !rules.replaces(&attribute_code))
                .then_some(NewAttributeValue::Scalar {
                    attribute_id: None,
                    attribute_code: Some(attribute_code),
                    context_id,
                    value,
                }),
                FormAttributeValue::Relationship {
                    attribute_code,
                    context_id,
                    target_record_id,
                } => rules.copied(&attribute_code, context_id).then_some(
                    NewAttributeValue::Relationship {
                        attribute_id: None,
                        attribute_code: Some(attribute_code),
                        context_id,
                        target_record_id,
                    },
                ),
                FormAttributeValue::File {
                    attribute_code,
                    context_id,
                    files: metadata,
                } => {
                    if !rules.copied(&attribute_code, context_id) {
                        return None;
                    }
                    let ids = metadata.into_iter().map(|file| file.id);
                    match files.iter_mut().find(|value| {
                        value.attribute_code == attribute_code && value.context_id == context_id
                    }) {
                        Some(value) => value.file_ids.extend(ids),
                        None => files.push(NewFileAttributeValue {
                            attribute_code,
                            context_id,
                            file_ids: ids.collect(),
                        }),
                    }
                    None
                }
            })
            .collect();
        if let Some(replaced) = rules.replaced_values() {
            values.extend(
                replaced
                    .iter()
                    .map(|(code, value)| NewAttributeValue::Scalar {
                        attribute_id: None,
                        attribute_code: Some(code.clone()),
                        context_id: None,
                        value: value.clone(),
                    }),
            );
        }
        let system_tags = system_tags
            .into_iter()
            .filter(|tag| !is_core_system_tag(tag))
            .collect();
        let (system_tags, system_metadata) = self
            .without_claimed_annotations(system_tags, system_metadata)
            .await?;
        Ok(PlannedCopy {
            source_id,
            blueprint_id,
            blueprint_version,
            values,
            files,
            system_tags,
            system_metadata,
            owner,
        })
    }
}

impl PlannedCopy {
    /// The create of this copy as `record_id`. An owned record's copy links
    /// its back link to `owner_copy` instead of the
    /// source's owner.
    fn into_create(self, record_id: Uuid, owner_copy: Option<Uuid>) -> ChosenIdRecordCreate {
        let mut values = self.values;
        if let (Some((owning_attribute, _)), Some(owner_copy)) = (&self.owner, owner_copy) {
            values.retain(|value| {
                !matches!(
                    value,
                    NewAttributeValue::Relationship { attribute_code: Some(code), .. }
                        if code == owning_attribute
                )
            });
            values.push(NewAttributeValue::Relationship {
                attribute_id: None,
                attribute_code: Some(owning_attribute.clone()),
                context_id: None,
                target_record_id: owner_copy,
            });
        }
        ChosenIdRecordCreate {
            record_id,
            blueprint_id: self.blueprint_id,
            blueprint_version: self.blueprint_version,
            values,
            files: if self.files.is_empty() {
                CreateFileValues::None
            } else {
                CreateFileValues::Existing(self.files)
            },
            system_tags: self.system_tags,
            system_metadata: self.system_metadata,
            host_sample_marker: false,
        }
    }
}

/// The distinct blueprint codes of the rows `matches` selects, in level order.
fn blueprint_codes(levels: &OwnedLevels, matches: impl Fn(&OwnedRecordRow) -> bool) -> Vec<String> {
    let mut codes: Vec<String> = Vec::new();
    for row in levels.iter().flatten().filter(|row| matches(row)) {
        if !codes.contains(&row.blueprint_code) {
            codes.push(row.blueprint_code.clone());
        }
    }
    codes
}

/// Owned records per blueprint, in the order first copied.
fn owned_record_counts(levels: &OwnedLevels) -> Vec<OwnedRecordCount> {
    let mut counts: Vec<OwnedRecordCount> = Vec::new();
    for row in levels.iter().flatten() {
        match counts
            .iter_mut()
            .find(|count| count.blueprint_code == row.blueprint_code)
        {
            Some(count) => count.count += 1,
            None => counts.push(OwnedRecordCount {
                blueprint_code: row.blueprint_code.clone(),
                blueprint_name: row.blueprint_name.clone(),
                count: 1,
            }),
        }
    }
    counts
}
