//! Owned records: the records of another blueprint that are part of a
//! record through one of its revision's `owned_records` attributes, such as
//! an order's lines. A record owns the live records of the attribute's
//! `blueprint` whose `back_link` relationship links to it. The owner's own
//! revision decides, so a record's lines follow the revision it is on.
//!
//! Duplicating a record copies its owned records, deleting it deletes them,
//! a status that locks the owning attribute (or every attribute) locks them,
//! and a grant on it covers them; owned records of owned records follow, down to
//! [`MAX_OWNED_RECORD_DEPTH`] levels.

use super::record_values::{RecordState, Selection, load_records};
use super::write_context::WriteContext;
use super::*;
use crate::model::OwnedRecord;
use crate::persistence_rows::{Db, IntoDomain};
use sqlx::{AssertSqlSafe, Postgres, Transaction};
use std::collections::{BTreeMap, HashMap};

/// Levels of owned records below a record that Core follows: an order's
/// lines (1), their components (2), and so on.
pub const MAX_OWNED_RECORD_DEPTH: usize = 4;
/// Owned records one record read includes at most, over every level.
pub const MAX_INCLUDED_OWNED_RECORDS: usize = 2000;

/// A live record that is part of another.
#[derive(Clone, sqlx::FromRow)]
pub(super) struct OwnedRecordRow {
    pub id: Uuid,
    pub blueprint_id: Uuid,
    pub blueprint_version: i64,
    pub blueprint_code: String,
    pub blueprint_name: String,
    pub system_tags: Vec<String>,
    pub system_metadata: Value,
    /// The record it is part of.
    pub owner_id: Uuid,
    /// Its relationship to the owner: the owning attribute's `back_link`.
    pub attribute_code: String,
    /// The owner's `owned_records` attribute that owns it.
    pub owner_attribute: String,
}

/// The records owned below some records, one level per entry: the records
/// they own directly first.
pub(super) type OwnedLevels = Vec<Vec<OwnedRecordRow>>;

/// One level of owned records: the live records owned by the records `$2`
/// in workspace `$1`, through a link in the default context `$3`, leaving
/// out the records `$4`, at most `$5` of them, in creation order.
const OWNED_BY_SQL: &str = r#"SELECT r.id, r.blueprint_id, r.blueprint_version,
          b.code AS blueprint_code, b.name AS blueprint_name,
          r.system_tags, r.system_metadata,
          owner.id AS owner_id, a.code AS attribute_code, oa.code AS owner_attribute
   FROM records owner
   JOIN attributes oa ON oa.workspace_id = owner.workspace_id
    AND oa.blueprint_id = owner.blueprint_id AND oa.blueprint_version = owner.blueprint_version
    AND oa.value_type = 'owned_records' AND oa.deleted_at IS NULL
   JOIN attribute_values av ON av.workspace_id = owner.workspace_id
    AND av.relationship_target_record_id = owner.id AND av.context_id = $3 AND av.active
   JOIN attributes a ON a.id = av.attribute_id AND a.workspace_id = av.workspace_id
    AND a.code = oa.back_link AND a.deleted_at IS NULL
   JOIN records r ON r.id = av.record_id AND r.workspace_id = av.workspace_id
    AND r.blueprint_id = a.blueprint_id AND r.blueprint_version = a.blueprint_version
    AND r.deleted_at IS NULL
   JOIN blueprints b ON b.workspace_id = r.workspace_id
    AND b.id = r.blueprint_id AND b.version = r.blueprint_version
    AND b.code = oa.owned_blueprint_code
   WHERE owner.workspace_id = $1 AND owner.id = ANY($2) AND owner.deleted_at IS NULL
     AND NOT (r.id = ANY($4))
   ORDER BY r.created_at, r.id
   LIMIT $5"#;

/// The owners of the records a query names `c`: one row `(o.id,
/// o.blueprint_id, oa.code)` per owner, with the owner's attribute that owns
/// `c`, through `c`'s relationship that an
/// `owned_records` attribute of the owner's revision names as its
/// `back_link` for `c`'s blueprint, in the default context, as
/// [`OWNED_BY_SQL`] follows it. `$2` is the workspace.
pub(super) const OWNER_OF_SQL: &str = r#"SELECT o.id, o.blueprint_id, oa.code AS attribute
   FROM blueprints cb
   JOIN attribute_values av ON av.workspace_id = c.workspace_id
    AND av.record_id = c.id AND av.active AND av.relationship_target_record_id IS NOT NULL
   JOIN attribute_contexts ctx ON ctx.id = av.context_id AND ctx.workspace_id = c.workspace_id
    AND ctx.code = 'default'
   JOIN attributes a ON a.id = av.attribute_id AND a.workspace_id = c.workspace_id
    AND a.blueprint_id = c.blueprint_id AND a.blueprint_version = c.blueprint_version
    AND a.deleted_at IS NULL
   JOIN records o ON o.workspace_id = c.workspace_id
    AND o.id = av.relationship_target_record_id AND o.deleted_at IS NULL
   JOIN attributes oa ON oa.workspace_id = o.workspace_id
    AND oa.blueprint_id = o.blueprint_id AND oa.blueprint_version = o.blueprint_version
    AND oa.value_type = 'owned_records' AND oa.deleted_at IS NULL
    AND oa.owned_blueprint_code = cb.code AND oa.back_link = a.code
   WHERE cb.workspace_id = c.workspace_id AND cb.id = c.blueprint_id
     AND cb.version = c.blueprint_version AND c.workspace_id = $2"#;

/// A recursive CTE `owners(id, blueprint_id, attribute, depth)` of the
/// records that own
/// `{record}` (a SQL expression for a record ID), directly or through
/// owners of owners, down to [`MAX_OWNED_RECORD_DEPTH`] levels. `$2` is the
/// workspace. Callers open the query with `WITH RECURSIVE`.
pub(super) fn owner_chain_cte(record: &str) -> String {
    format!(
        "owners(id, blueprint_id, attribute, depth) AS (SELECT owner.id, owner.blueprint_id, owner.attribute, 1 FROM records c CROSS JOIN LATERAL ({OWNER_OF_SQL}) owner WHERE c.id = {record} UNION ALL SELECT owner.id, owner.blueprint_id, owner.attribute, owners.depth + 1 FROM owners JOIN records c ON c.id = owners.id CROSS JOIN LATERAL ({OWNER_OF_SQL}) owner WHERE owners.depth < {MAX_OWNED_RECORD_DEPTH})"
    )
}

impl AttricatRepository {
    /// The live records owned by `roots`, level by level, as deep as
    /// [`MAX_OWNED_RECORD_DEPTH`], with one query per level. A record
    /// reached twice is listed once. `exceeded` is returned when there are
    /// more than `max_records` of them.
    pub(super) async fn owned_record_levels(
        &self,
        connection: &mut sqlx::PgConnection,
        roots: &[Uuid],
        default_context_id: Uuid,
        max_records: usize,
        exceeded: impl Fn() -> RepositoryError,
    ) -> Result<OwnedLevels, RepositoryError> {
        let mut levels: OwnedLevels = Vec::new();
        let mut seen = roots.to_vec();
        let mut owners = roots.to_vec();
        let mut found = 0;
        while !owners.is_empty() && levels.len() < MAX_OWNED_RECORD_DEPTH {
            let remaining = max_records - found;
            let rows = sqlx::query_as::<_, OwnedRecordRow>(OWNED_BY_SQL)
                .bind(self.workspace_id.0)
                .bind(&owners)
                .bind(default_context_id)
                .bind(&seen)
                .bind(i64::try_from(remaining).map_or(i64::MAX, |limit| limit.saturating_add(1)))
                .fetch_all(&mut *connection)
                .await?;
            if rows.is_empty() {
                break;
            }
            if rows.len() > remaining {
                return Err(exceeded());
            }
            found += rows.len();
            owners = rows.iter().map(|row| row.id).collect();
            seen.extend(&owners);
            levels.push(rows);
        }
        Ok(levels)
    }

    /// The records that are part of `record_id`, by `owned_records`
    /// attribute code, nested as deep as they go, in creation order. Only
    /// those the caller may read are listed, with what they own.
    pub async fn owned_record_tree(
        &self,
        record_id: Uuid,
    ) -> Result<BTreeMap<String, Vec<OwnedRecord>>, RepositoryError> {
        let default_context_id = self.default_context_id(&self.pool).await?;
        let levels = self
            .owned_record_levels(
                &mut *self.pool.acquire().await?,
                &[record_id],
                default_context_id,
                MAX_INCLUDED_OWNED_RECORDS,
                || RepositoryError::OwnedRecordsExceeded {
                    max_records: MAX_INCLUDED_OWNED_RECORDS,
                },
            )
            .await?;
        let ids: Vec<Uuid> = levels.iter().flatten().map(|row| row.id).collect();
        if ids.is_empty() {
            return Ok(BTreeMap::new());
        }
        let readable = self.actor_readable_record_ids(&ids).await?;
        let mut records: HashMap<Uuid, Record> = sqlx::query_as::<_, Db<Record>>(
            r#"SELECT id, blueprint_id, blueprint_version, projections, system_tags, system_metadata, ('attricat.sample'=ANY(system_tags)) AS is_sample, created_at, updated_at, deleted_at
               FROM records WHERE workspace_id = $1 AND id = ANY($2) AND deleted_at IS NULL"#,
        )
        .bind(self.workspace_id.0)
        .bind(&ids)
        .fetch_all(&self.pool)
        .await?
        .into_iter()
        .map(|row| {
            let record: Record = row.into_domain();
            (record.id, record)
        })
        .collect();
        // Build from the deepest level up, so each record carries what it
        // owns before its owner takes it.
        let mut owned_by: HashMap<Uuid, BTreeMap<String, Vec<OwnedRecord>>> = HashMap::new();
        for level in levels.iter().rev() {
            for row in level {
                if readable
                    .as_ref()
                    .is_some_and(|readable| !readable.contains(&row.id))
                {
                    continue;
                }
                let Some(record) = records.remove(&row.id) else {
                    continue;
                };
                let owned = OwnedRecord {
                    record,
                    owned_records: owned_by.remove(&row.id).unwrap_or_default(),
                };
                owned_by
                    .entry(row.owner_id)
                    .or_default()
                    .entry(row.owner_attribute.clone())
                    .or_default()
                    .push(owned);
            }
        }
        // Levels were walked deepest first, each in creation order.
        let tree = owned_by.remove(&record_id).unwrap_or_default();
        Ok(tree)
    }

    /// The records that own `record_id`, nearest first (its owner, the
    /// owner's owner, and so on), each with its attribute that owns the
    /// record below it.
    pub(super) async fn record_owners(
        &self,
        connection: &mut sqlx::PgConnection,
        record_id: Uuid,
    ) -> Result<Vec<(Uuid, String)>, RepositoryError> {
        let sql = format!(
            "WITH RECURSIVE {} SELECT id, attribute FROM owners ORDER BY depth",
            owner_chain_cte("$1")
        );
        Ok(sqlx::query_as(AssertSqlSafe(sql.as_str()))
            .bind(record_id)
            .bind(self.workspace_id.0)
            .fetch_all(connection)
            .await?)
    }

    /// An owned record stays with its owner: once created, its `back_link`
    /// keeps linking to the same record (`409 owned_record_moved`), and a
    /// status of an owner, or of an owner's owner, that locks the owning
    /// attribute or every attribute locks it too (`409 record_locked`).
    pub(super) async fn ensure_owned_record_writable(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        write: &WriteContext,
        record: &Record,
    ) -> Result<(), RepositoryError> {
        // The relationships that make records of this blueprint part of
        // another, in any published owner revision: a draft owns nothing yet.
        const MEMO: &str = "owner_back_links";
        let revision = (record.blueprint_id, record.blueprint_version);
        let memoized = self
            .batch_memo()
            .and_then(|memo| memo.cached::<Vec<String>>(MEMO, &revision));
        let back_links: Vec<String> = match memoized {
            Some(back_links) => back_links,
            None => {
                let back_links: Vec<String> = sqlx::query_scalar(
                    r#"SELECT DISTINCT oa.back_link FROM attributes oa
                       JOIN blueprints ob ON ob.workspace_id = oa.workspace_id
                        AND ob.id = oa.blueprint_id AND ob.version = oa.blueprint_version
                        AND ob.status = $4 AND ob.deleted_at IS NULL
                       JOIN blueprints b ON b.workspace_id = oa.workspace_id AND b.code = oa.owned_blueprint_code
                       WHERE oa.workspace_id = $1 AND oa.value_type = 'owned_records' AND oa.deleted_at IS NULL
                         AND b.id = $2 AND b.version = $3"#,
                )
                .bind(self.workspace_id.0)
                .bind(record.blueprint_id)
                .bind(record.blueprint_version)
                .bind(attricat_domain::states::RevisionStatus::Published.as_str())
                .fetch_all(&mut **transaction)
                .await?;
                if let Some(memo) = self.batch_memo() {
                    memo.cache(MEMO, &revision, back_links.clone());
                }
                back_links
            }
        };
        let back_links: Vec<String> = back_links
            .into_iter()
            .filter(|code| {
                write
                    .attributes()
                    .iter()
                    .any(|attribute| attribute.code == *code)
            })
            .collect();
        if back_links.is_empty() {
            return Ok(());
        }
        if !write.new_record && !write.blueprint_migration {
            let before = load_records(
                transaction,
                self.workspace_id.0,
                Selection::Records(&[record.id]),
                Some(&back_links),
                RecordState::Before,
            )
            .await?
            .remove(&record.id)
            .unwrap_or_default();
            let after = write
                .after_record(transaction, self.workspace_id.0, record.id)
                .await?
                .unwrap_or_default();
            if let Some(attribute) = back_links.iter().find(|code| {
                before.attributes.contains_key(code.as_str())
                    && !super::referenced_locks::same_values(&before, &after, code)
            }) {
                return Err(RepositoryError::OwnedRecordMoved {
                    attribute: attribute.clone(),
                });
            }
        }
        // A duplicate creates the owned copies with their owner's copy.
        if write.new_record && self.copying_owned_records {
            return Ok(());
        }
        self.ensure_owners_unlocked(transaction, record.id).await
    }

    /// A status of a record that owns `record_id`, directly or through
    /// owners of owners, that locks the owning attribute or every attribute
    /// locks the owned record too (`409 record_locked`): it can be neither
    /// written nor deleted.
    pub(super) async fn ensure_owners_unlocked(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        record_id: Uuid,
    ) -> Result<(), RepositoryError> {
        let owners = self.record_owners(transaction, record_id).await?;
        if owners.is_empty() {
            return Ok(());
        }
        let default_context_id = self.default_context_id(&mut **transaction).await?;
        for (owner_id, attribute) in owners {
            let owner = sqlx::query_as::<_, Db<Record>>(
                r#"SELECT id, blueprint_id, blueprint_version, projections, system_tags, system_metadata, ('attricat.sample'=ANY(system_tags)) AS is_sample, created_at, updated_at, deleted_at
                   FROM records WHERE id = $1 AND workspace_id = $2 AND deleted_at IS NULL"#,
            )
            .bind(owner_id)
            .bind(self.workspace_id.0)
            .fetch_optional(&mut **transaction)
            .await?
            .into_domain()
            .ok_or(RepositoryError::NotFound("record"))?;
            self.ensure_attribute_unlocked(transaction, &owner, &attribute, default_context_id)
                .await?;
        }
        Ok(())
    }
}
