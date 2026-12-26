//! What goes into the archive, in order, and how each part is read: the
//! plan of sections, the JSON Lines tables, and the paths files take.
//!
//! Every reader takes a page after a cursor, so the runner can stop between
//! any two pages and continue from the cursor it saved.

use std::collections::{BTreeMap, HashMap, HashSet};

use attricat_domain::value_type::ValueType;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sqlx::PgConnection;
use uuid::Uuid;

use super::zip_writer::EntryCompression;
use crate::repository::{
    AttricatRepository, RepositoryError,
    record_values::{ContextTree, RecordState, Selection, load_records},
    values::{NativeValueRow, native_value_json},
};

/// One part of the archive, written in plan order.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(super) enum Section {
    Readme,
    Table { table: Table },
    BlueprintDefinitions,
    Records { blueprint_id: Uuid, code: String },
    ValueHistory,
    Csv { blueprint_id: Uuid, code: String },
    FileIndex,
    Files,
    Manifest,
    CentralDirectory,
}

/// The JSON Lines files read with one query each.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Table {
    Contexts,
    PublicationChannels,
    Members,
    Roles,
    Teams,
    Lexicon,
    SavedViews,
    Rules,
    Workflows,
    BlueprintRevisions,
    ReusableAttributes,
    ReusableAttributeGroups,
    Comments,
    Publications,
    StatusTransitions,
}

/// Tables written before the records, in this order.
pub(super) const WORKSPACE_TABLES: [Table; 12] = [
    Table::Contexts,
    Table::PublicationChannels,
    Table::Members,
    Table::Roles,
    Table::Teams,
    Table::Lexicon,
    Table::SavedViews,
    Table::Rules,
    Table::Workflows,
    Table::BlueprintRevisions,
    Table::ReusableAttributes,
    Table::ReusableAttributeGroups,
];

/// Tables about records, written after them.
pub(super) const RECORD_TABLES: [Table; 3] = [
    Table::Comments,
    Table::Publications,
    Table::StatusTransitions,
];

/// Records that do not live on: their rows are left out everywhere.
const LIVE_RECORD: &str = "EXISTS (SELECT 1 FROM records r WHERE r.workspace_id = $1 AND r.id = {column} AND r.deleted_at IS NULL)";

impl Table {
    /// The entry's path in the archive.
    pub(super) const fn path(self) -> &'static str {
        match self {
            Self::Contexts => "workspace/contexts.jsonl",
            Self::PublicationChannels => "workspace/publication_channels.jsonl",
            Self::Members => "workspace/members.jsonl",
            Self::Roles => "workspace/roles.jsonl",
            Self::Teams => "workspace/teams.jsonl",
            Self::Lexicon => "workspace/lexicon.jsonl",
            Self::SavedViews => "workspace/saved_views.jsonl",
            Self::Rules => "workspace/rules.jsonl",
            Self::Workflows => "workspace/workflows.jsonl",
            Self::BlueprintRevisions => "blueprints/revisions.jsonl",
            Self::ReusableAttributes => "reusable_attributes/revisions.jsonl",
            Self::ReusableAttributeGroups => "reusable_attributes/groups.jsonl",
            Self::Comments => "records/comments.jsonl",
            Self::Publications => "records/publications.jsonl",
            Self::StatusTransitions => "history/status_transitions.jsonl",
        }
    }

    /// What the manifest counts this table's lines as.
    pub(super) const fn count_name(self) -> &'static str {
        match self {
            Self::Contexts => "contexts",
            Self::PublicationChannels => "publication_channels",
            Self::Members => "members",
            Self::Roles => "roles",
            Self::Teams => "teams",
            Self::Lexicon => "lexicon_entries",
            Self::SavedViews => "saved_views",
            Self::Rules => "rule_versions",
            Self::Workflows => "workflow_versions",
            Self::BlueprintRevisions => "blueprint_revisions",
            Self::ReusableAttributes => "reusable_attribute_revisions",
            Self::ReusableAttributeGroups => "reusable_attribute_groups",
            Self::Comments => "comments",
            Self::Publications => "publications",
            Self::StatusTransitions => "status_transitions",
        }
    }

    /// The page query: `$1` the workspace, `$2` the last key written or
    /// `NULL`, `$3` the page size. It returns `(key, line)` in key order.
    fn sql(self) -> String {
        let after_id = |column: &str| format!("($2::text IS NULL OR {column} > $2::uuid)");
        let after_pair = |first: &str, second: &str, kind: &str| {
            format!(
                "($2::text IS NULL OR ({first}, {second}) > (split_part($2, ' ', 1)::uuid, split_part($2, ' ', 2)::{kind}))"
            )
        };
        let live = |column: &str| LIVE_RECORD.replace("{column}", column);
        match self {
            Self::Contexts => format!(
                "SELECT c.id::text, jsonb_build_object('id', c.id, 'code', c.code, 'parent_id', c.parent_id, 'data', c.data) FROM attribute_contexts c WHERE c.workspace_id = $1 AND {} ORDER BY c.id LIMIT $3",
                after_id("c.id")
            ),
            Self::PublicationChannels => format!(
                "SELECT p.context_id::text, jsonb_build_object('context_id', p.context_id, 'context', c.code, 'enabled', p.enabled, 'required_rule_codes', p.required_rule_codes, 'require_valid_record', p.require_valid_record, 'created_at', p.created_at) FROM publication_channels p JOIN attribute_contexts c ON c.workspace_id = $1 AND c.id = p.context_id WHERE p.workspace_id = $1 AND {} ORDER BY p.context_id LIMIT $3",
                after_id("p.context_id")
            ),
            Self::Members => format!(
                "SELECT m.id::text, jsonb_build_object('membership_id', m.id, 'user_id', u.id, 'email', u.email, 'display_name', u.display_name, 'kind', u.kind, 'state', m.state, 'joined_at', m.created_at, 'grants', (SELECT COALESCE(jsonb_agg(jsonb_build_object('role_id', g.role_id, 'scope_type', g.scope_type, 'scope_target_id', g.scope_target_id) ORDER BY g.id), '[]'::jsonb) FROM role_grants g WHERE g.workspace_id = $1 AND g.membership_id = m.id)) FROM workspace_memberships m JOIN users u ON u.id = m.user_id WHERE m.workspace_id = $1 AND {} ORDER BY m.id LIMIT $3",
                after_id("m.id")
            ),
            Self::Roles => format!(
                "SELECT r.id::text, jsonb_build_object('id', r.id, 'code', r.code, 'built_in', r.is_system, 'permissions', ARRAY(SELECT p.permission_code FROM role_permissions p WHERE p.role_id = r.id ORDER BY p.permission_code)) FROM roles r WHERE (r.workspace_id = $1 OR r.workspace_id IS NULL) AND {} ORDER BY r.id LIMIT $3",
                after_id("r.id")
            ),
            Self::Teams => format!(
                "SELECT t.id::text, jsonb_build_object('id', t.id, 'code', t.code, 'name', t.name, 'member_user_ids', ARRAY(SELECT m.user_id FROM team_members tm JOIN workspace_memberships m ON m.workspace_id = $1 AND m.id = tm.membership_id WHERE tm.workspace_id = $1 AND tm.team_id = t.id ORDER BY m.user_id)) FROM teams t WHERE t.workspace_id = $1 AND t.deleted_at IS NULL AND {} ORDER BY t.id LIMIT $3",
                after_id("t.id")
            ),
            Self::Lexicon => format!(
                "SELECT l.id::text, jsonb_build_object('key', l.key, 'context', l.context, 'language', l.language, 'plural_category', l.plural_category, 'text', l.text) FROM lexicon_entries l WHERE l.workspace_id = $1 AND {} ORDER BY l.id LIMIT $3",
                after_id("l.id")
            ),
            Self::SavedViews => format!(
                "SELECT v.id::text, jsonb_build_object('id', v.id, 'owner_user_id', v.owner_user_id, 'kind', v.kind, 'name', v.name, 'description', v.description, 'visibility', v.visibility, 'state', v.state, 'created_at', v.created_at, 'updated_at', v.updated_at) FROM saved_views v WHERE v.workspace_id = $1 AND v.deleted_at IS NULL AND {} ORDER BY v.id LIMIT $3",
                after_id("v.id")
            ),
            Self::Rules => format!(
                "SELECT r.id::text || ' ' || r.version, jsonb_build_object('id', r.id, 'version', r.version, 'code', r.code, 'name', r.name, 'blueprint_id', r.blueprint_id, 'context_id', r.context_id, 'created_at', r.created_at, 'definition', r.definition) FROM rules r WHERE r.workspace_id = $1 AND {} ORDER BY r.id, r.version LIMIT $3",
                after_pair("r.id", "r.version", "bigint")
            ),
            Self::Workflows => format!(
                "SELECT w.id::text || ' ' || w.version, jsonb_build_object('id', w.id, 'version', w.version, 'code', w.code, 'name', w.name, 'status', w.status, 'created_at', w.created_at, 'published_at', w.published_at, 'definition', w.definition) FROM workflows w WHERE w.workspace_id = $1 AND {} ORDER BY w.id, w.version LIMIT $3",
                after_pair("w.id", "w.version", "bigint")
            ),
            Self::BlueprintRevisions => format!(
                "SELECT b.id::text || ' ' || b.version, jsonb_build_object('id', b.id, 'code', b.code, 'version', b.version, 'name', b.name, 'kind', b.kind, 'status', b.status, 'archived', b.deleted_at IS NOT NULL, 'created_at', b.created_at, 'published_at', b.published_at) FROM blueprints b WHERE b.workspace_id = $1 AND {} ORDER BY b.id, b.version LIMIT $3",
                after_pair("b.id", "b.version", "bigint")
            ),
            Self::ReusableAttributes => format!(
                "SELECT r.id::text, jsonb_build_object('definition_id', d.id, 'namespace', d.namespace, 'code', d.code, 'name', d.name, 'archived', d.deleted_at IS NOT NULL, 'revision_id', r.id, 'version', r.version, 'status', r.status, 'created_at', r.created_at, 'published_at', r.published_at, 'definition', r.definition) FROM reusable_attribute_revisions r JOIN reusable_attribute_definitions d ON d.workspace_id = $1 AND d.id = r.definition_id WHERE r.workspace_id = $1 AND {} ORDER BY r.id LIMIT $3",
                after_id("r.id")
            ),
            Self::ReusableAttributeGroups => format!(
                "SELECT g.id::text, jsonb_build_object('id', g.id, 'code', g.code, 'name', g.name, 'position', g.position, 'members', (SELECT COALESCE(jsonb_agg(jsonb_build_object('namespace', m.namespace, 'code', m.code) ORDER BY m.position), '[]'::jsonb) FROM reusable_attribute_group_members m WHERE m.workspace_id = $1 AND m.group_id = g.id)) FROM reusable_attribute_groups g WHERE g.workspace_id = $1 AND {} ORDER BY g.id LIMIT $3",
                after_id("g.id")
            ),
            Self::Comments => format!(
                "SELECT c.id::text, jsonb_build_object('id', c.id, 'record_id', c.record_id, 'author_user_id', c.author_user_id, 'body', c.body, 'revision', c.revision, 'created_at', c.created_at, 'updated_at', c.updated_at) FROM record_comments c WHERE c.workspace_id = $1 AND {} AND {} ORDER BY c.id LIMIT $3",
                live("c.record_id"),
                after_id("c.id")
            ),
            Self::Publications => format!(
                "SELECT p.record_id::text || ' ' || p.context_id::text, jsonb_build_object('record_id', p.record_id, 'context_id', p.context_id, 'context', c.code, 'published_at', p.published_at, 'published_by_user_id', p.published_by_user_id, 'withdrawn_reason', p.withdrawn_reason) FROM record_channel_publications p JOIN attribute_contexts c ON c.workspace_id = $1 AND c.id = p.context_id WHERE p.workspace_id = $1 AND {} AND {} ORDER BY p.record_id, p.context_id LIMIT $3",
                live("p.record_id"),
                after_pair("p.record_id", "p.context_id", "uuid")
            ),
            Self::StatusTransitions => format!(
                "SELECT t.id::text, jsonb_build_object('id', t.id, 'record_id', t.record_id, 'attribute', t.attribute_code, 'context_id', t.context_id, 'from', t.from_status, 'to', t.to_status, 'edge', t.edge_code, 'kind', t.kind, 'unlocked', t.unlocked, 'actor_user_id', t.actor_user_id, 'channel', t.channel, 'operation', t.operation, 'occurred_at', t.occurred_at) FROM record_status_transitions t WHERE t.workspace_id = $1 AND {} AND {} ORDER BY t.id LIMIT $3",
                live("t.record_id"),
                after_id("t.id")
            ),
        }
    }

    /// Lines after `cursor`, with their keys.
    pub(super) async fn page(
        self,
        connection: &mut PgConnection,
        workspace_id: Uuid,
        cursor: Option<&str>,
        limit: i64,
    ) -> Result<Vec<(String, Value)>, RepositoryError> {
        let mut rows: Vec<(String, Value)> = sqlx::query_as(sqlx::AssertSqlSafe(self.sql()))
            .bind(workspace_id)
            .bind(cursor)
            .bind(limit)
            .fetch_all(connection)
            .await?;
        if self == Self::BlueprintRevisions {
            for (_, line) in &mut rows {
                let path = line["code"]
                    .as_str()
                    .zip(line["version"].as_i64())
                    .map(|(code, version)| blueprint_definition_path(code, version));
                line["definition_path"] = json!(path);
            }
        }
        Ok(rows)
    }
}

/// Where a blueprint revision's YAML goes.
pub(super) fn blueprint_definition_path(code: &str, version: i64) -> String {
    format!("blueprints/{}/{version}.yaml", safe_name(code))
}

/// Where a blueprint's records go; `part` counts from 1.
pub(super) fn records_path(code: &str, part: u32) -> String {
    match part {
        0 | 1 => format!("records/{}.jsonl", safe_name(code)),
        part => format!("records/{}-{part}.jsonl", safe_name(code)),
    }
}

/// Where a blueprint's `part`th CSV file goes, counting from 1.
pub(super) fn csv_path(code: &str, part: u32) -> String {
    let code = safe_name(code);
    format!("csv/{code}/{code}-{part:04}.csv")
}

/// Where a stored file goes.
pub(super) fn file_path(id: Uuid, name: &str) -> String {
    format!("files/{id}/{}", safe_name(name))
}

/// The longest file name the archive keeps, in characters.
const MAX_FILE_NAME_CHARS: usize = 120;
/// The name of a file whose own name has nothing left.
const UNNAMED_FILE: &str = "file";
/// Names Windows cannot create, whatever their extension.
const RESERVED_WINDOWS_NAMES: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// A name every common system can create as one path segment.
pub(super) fn safe_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|ch| {
            if ch.is_control() || matches!(ch, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
            {
                '_'
            } else {
                ch
            }
        })
        .take(MAX_FILE_NAME_CHARS)
        .collect();
    let trimmed = cleaned
        .trim()
        .trim_start_matches('.')
        .trim_end_matches(['.', ' ']);
    if trimmed.is_empty() {
        return UNNAMED_FILE.to_owned();
    }
    let stem = trimmed.split('.').next().unwrap_or_default();
    if RESERVED_WINDOWS_NAMES
        .iter()
        .any(|reserved| reserved.eq_ignore_ascii_case(stem))
    {
        return format!("_{trimmed}");
    }
    trimmed.to_owned()
}

/// Whether a media type is worth deflating.
pub(super) fn compression_for(media_type: &str) -> EntryCompression {
    let media_type = media_type.split(';').next().unwrap_or_default().trim();
    let textual = media_type.starts_with("text/")
        || media_type.ends_with("+json")
        || media_type.ends_with("+xml")
        || matches!(
            media_type,
            "application/json"
                | "application/xml"
                | "application/yaml"
                | "application/x-yaml"
                | "application/javascript"
                | "application/sql"
                | "image/bmp"
                | "image/tiff"
        );
    if textual {
        EntryCompression::Text
    } else {
        EntryCompression::Stored
    }
}

/// Files the export carries: those a record value refers to now or did
/// before, whose content is stored and clean. `$1` is the workspace.
const EXPORTED_FILE: &str = "f.workspace_id = $1 AND f.deleted_at IS NULL AND f.status IN ('queued', 'processing', 'ready', 'failed') AND (EXISTS (SELECT 1 FROM attribute_file_references x WHERE x.workspace_id = $1 AND x.file_id = f.id) OR EXISTS (SELECT 1 FROM attribute_file_reference_history x WHERE x.workspace_id = $1 AND x.file_id = f.id))";

/// One stored file the export carries.
#[derive(Clone, Debug, sqlx::FromRow)]
pub(super) struct ExportedFile {
    pub id: Uuid,
    pub display_filename: String,
    pub original_filename: String,
    pub mime_type: String,
    pub byte_size: i64,
    pub sha256: String,
    pub original_key: String,
    pub created_at: DateTime<Utc>,
    pub width: Option<i32>,
    pub height: Option<i32>,
}

impl ExportedFile {
    pub(super) fn path(&self) -> String {
        file_path(self.id, &self.display_filename)
    }

    pub(super) fn index_line(&self) -> Value {
        json!({
            "id": self.id,
            "path": self.path(),
            "name": self.display_filename,
            "original_name": self.original_filename,
            "media_type": self.mime_type,
            "byte_size": self.byte_size,
            "sha256": self.sha256,
            "width": self.width,
            "height": self.height,
            "created_at": self.created_at,
        })
    }
}

/// A blueprint whose records the export writes.
#[derive(Clone, Debug, sqlx::FromRow)]
pub(super) struct Family {
    pub id: Uuid,
    pub code: String,
}

/// Totals the plan is sized by.
pub(super) struct Totals {
    pub records: i64,
    pub files: i64,
    pub file_bytes: i64,
}

impl AttricatRepository {
    /// Record blueprints by code: the code their newest revision has.
    pub(super) async fn export_families(
        connection: &mut PgConnection,
        workspace_id: Uuid,
    ) -> Result<Vec<Family>, RepositoryError> {
        Ok(sqlx::query_as::<_, Family>(
            "SELECT id, code FROM (SELECT DISTINCT ON (b.id) b.id, b.code, b.kind FROM blueprints b WHERE b.workspace_id = $1 ORDER BY b.id, b.version DESC) latest WHERE kind = 'record' ORDER BY code, id",
        )
        .bind(workspace_id)
        .fetch_all(connection)
        .await?)
    }

    pub(super) async fn export_totals(
        connection: &mut PgConnection,
        workspace_id: Uuid,
    ) -> Result<Totals, RepositoryError> {
        let records: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM records WHERE workspace_id = $1 AND deleted_at IS NULL",
        )
        .bind(workspace_id)
        .fetch_one(&mut *connection)
        .await?;
        let (files, file_bytes): (i64, Option<i64>) = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT count(*), sum(f.byte_size)::bigint FROM files f WHERE {EXPORTED_FILE}"
        )))
        .bind(workspace_id)
        .fetch_one(&mut *connection)
        .await?;
        Ok(Totals {
            records,
            files,
            file_bytes: file_bytes.unwrap_or_default(),
        })
    }

    /// Exported files from `from` on; `inclusive` keeps `from` itself, to
    /// continue a file a part cut through.
    pub(super) async fn export_files_page(
        connection: &mut PgConnection,
        workspace_id: Uuid,
        from: Option<Uuid>,
        inclusive: bool,
        limit: i64,
    ) -> Result<Vec<ExportedFile>, RepositoryError> {
        Ok(sqlx::query_as::<_, ExportedFile>(sqlx::AssertSqlSafe(format!(
            "SELECT f.id, f.display_filename, f.original_filename, f.mime_type, f.byte_size, f.sha256, f.original_key, f.created_at, f.width, f.height FROM files f WHERE {EXPORTED_FILE} AND ($2::uuid IS NULL OR f.id > $2 OR ($3 AND f.id = $2)) ORDER BY f.id LIMIT $4"
        )))
        .bind(workspace_id)
        .bind(from)
        .bind(inclusive)
        .bind(limit)
        .fetch_all(connection)
        .await?)
    }

    /// Revision definitions after the `(id, version)` cursor.
    pub(super) async fn export_definitions_page(
        connection: &mut PgConnection,
        workspace_id: Uuid,
        cursor: Option<&str>,
        limit: i64,
    ) -> Result<Vec<(String, String, i64, String)>, RepositoryError> {
        Ok(sqlx::query_as(
            "SELECT b.id::text || ' ' || b.version, b.code, b.version, b.definition FROM blueprints b WHERE b.workspace_id = $1 AND ($2::text IS NULL OR (b.id, b.version) > (split_part($2, ' ', 1)::uuid, split_part($2, ' ', 2)::bigint)) ORDER BY b.id, b.version LIMIT $3",
        )
        .bind(workspace_id)
        .bind(cursor)
        .bind(limit)
        .fetch_all(connection)
        .await?)
    }

    /// The IDs of a blueprint's live records after `after`.
    pub(super) async fn export_record_ids(
        connection: &mut PgConnection,
        workspace_id: Uuid,
        blueprint_id: Uuid,
        after: Option<Uuid>,
        limit: i64,
    ) -> Result<Vec<Uuid>, RepositoryError> {
        Ok(sqlx::query_scalar(
            "SELECT id FROM records WHERE workspace_id = $1 AND blueprint_id = $2 AND deleted_at IS NULL AND ($3::uuid IS NULL OR id > $3) ORDER BY id LIMIT $4",
        )
        .bind(workspace_id)
        .bind(blueprint_id)
        .bind(after)
        .bind(limit)
        .fetch_all(connection)
        .await?)
    }

    /// One JSON line for each of a blueprint's records in `ids`, in order.
    pub(super) async fn export_record_lines(
        connection: &mut PgConnection,
        workspace_id: Uuid,
        code: &str,
        ids: &[Uuid],
        contexts: &HashMap<Uuid, String>,
    ) -> Result<Vec<Value>, RepositoryError> {
        let records = load_records(
            connection,
            workspace_id,
            Selection::Records(ids),
            None,
            RecordState::After,
        )
        .await?;
        let times: HashMap<Uuid, (DateTime<Utc>, DateTime<Utc>)> = sqlx::query_as::<_, (Uuid, DateTime<Utc>, DateTime<Utc>)>(
            "SELECT id, created_at, updated_at FROM records WHERE workspace_id = $1 AND id = ANY($2)",
        )
        .bind(workspace_id)
        .bind(ids)
        .fetch_all(&mut *connection)
        .await?
        .into_iter()
        .map(|(id, created, updated)| (id, (created, updated)))
        .collect();
        let file_ids: HashSet<Uuid> = records
            .values()
            .flat_map(|record| record.attributes.values())
            .filter(|attribute| attribute.value_type == ValueType::File)
            .flat_map(|attribute| attribute.by_context.values())
            .flat_map(|direct| direct.value.as_array().cloned().unwrap_or_default())
            .filter_map(|file| file["id"].as_str().and_then(|id| id.parse().ok()))
            .collect();
        let files = Self::export_file_refs(connection, workspace_id, &file_ids).await?;
        let mut lines = Vec::with_capacity(ids.len());
        for id in ids {
            let Some(record) = records.get(id) else {
                continue;
            };
            let mut values = Map::new();
            let mut record_attributes = Vec::new();
            for (attribute_code, attribute) in &record.attributes {
                if attribute.record_scoped {
                    record_attributes.push(attribute_code.clone());
                }
                let mut by_context: BTreeMap<&str, Value> = BTreeMap::new();
                for (context_id, direct) in &attribute.by_context {
                    let context = contexts
                        .get(context_id)
                        .map(String::as_str)
                        .unwrap_or_default();
                    let value = match (attribute.value_type, &direct.exact) {
                        (ValueType::File, _) => Value::Array(
                            direct
                                .value
                                .as_array()
                                .into_iter()
                                .flatten()
                                .map(|file| file_reference(file, &files))
                                .collect(),
                        ),
                        (_, Some(exact)) => Value::String(exact.clone()),
                        _ => direct.value.clone(),
                    };
                    by_context.insert(context, value);
                }
                values.insert(attribute_code.clone(), json!(by_context));
            }
            let (created_at, updated_at) = times.get(id).copied().unzip();
            lines.push(json!({
                "id": record.id,
                "blueprint": code,
                "blueprint_id": record.blueprint_id,
                "blueprint_version": record.blueprint_version,
                "created_at": created_at,
                "updated_at": updated_at,
                "tags": record.tags,
                "values": values,
                "record_attributes": record_attributes,
            }));
        }
        Ok(lines)
    }

    /// Paths and names of the files `ids` names; files the export does not
    /// carry are missing.
    async fn export_file_refs(
        connection: &mut PgConnection,
        workspace_id: Uuid,
        ids: &HashSet<Uuid>,
    ) -> Result<HashMap<Uuid, Value>, RepositoryError> {
        if ids.is_empty() {
            return Ok(HashMap::new());
        }
        let ids: Vec<Uuid> = ids.iter().copied().collect();
        let rows: Vec<(Uuid, String, String)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT f.id, f.display_filename, f.mime_type FROM files f WHERE {EXPORTED_FILE} AND f.id = ANY($2)"
        )))
        .bind(workspace_id)
        .bind(&ids)
        .fetch_all(connection)
        .await?;
        Ok(rows
            .into_iter()
            .map(|(id, name, media_type)| {
                (
                    id,
                    json!({ "path": file_path(id, &name), "name": name, "media_type": media_type }),
                )
            })
            .collect())
    }

    /// History lines after the `(id, archived_at)` cursor, with their keys.
    pub(super) async fn export_history_page(
        connection: &mut PgConnection,
        workspace_id: Uuid,
        cursor: Option<&str>,
        contexts: &HashMap<Uuid, String>,
        limit: i64,
    ) -> Result<Vec<(String, Value)>, RepositoryError> {
        let (after_id, after_time) = match cursor.and_then(|cursor| cursor.split_once(' ')) {
            Some((id, time)) => (id.parse::<Uuid>().ok(), time.parse::<DateTime<Utc>>().ok()),
            None => (None, None),
        };
        let rows = sqlx::query_as::<_, HistoryRow>(
            "SELECT h.id, h.archived_at, h.record_id, a.code AS attribute_code, h.context_id, h.created_at, h.active, h.relationship_target_record_id, a.value_type, h.value_text, h.value_number, h.value_integer, h.value_boolean, h.value_date, h.value_datetime, h.value_time, h.value_time_zone, h.value_json, CASE WHEN a.value_type = 'file' THEN (SELECT COALESCE(jsonb_agg(x.file_id ORDER BY x.position), '[]'::jsonb) FROM attribute_file_reference_history x WHERE x.workspace_id = $1 AND x.attribute_value_history_id = h.id AND x.attribute_value_history_archived_at = h.archived_at) END AS file_ids FROM attribute_value_history h JOIN attributes a ON a.workspace_id = $1 AND a.id = h.attribute_id WHERE h.workspace_id = $1 AND EXISTS (SELECT 1 FROM records r WHERE r.workspace_id = $1 AND r.id = h.record_id AND r.deleted_at IS NULL) AND ($2::uuid IS NULL OR (h.id, h.archived_at) > ($2, $3)) ORDER BY h.id, h.archived_at LIMIT $4",
        )
        .bind(workspace_id)
        .bind(after_id)
        .bind(after_time)
        .bind(limit)
        .fetch_all(connection)
        .await?;
        rows.into_iter()
            .map(|row| {
                let key = format!("{} {}", row.id, row.archived_at.to_rfc3339());
                let value = match row.native.value_type {
                    ValueType::Relationship => json!(row.relationship_target_record_id),
                    ValueType::File => row.file_ids.clone().unwrap_or_else(|| json!([])),
                    _ => match row.native.value_number {
                        Some(number) => Value::String(number.to_string()),
                        None => native_value_json(row.native)?,
                    },
                };
                Ok((
                    key,
                    json!({
                        "record_id": row.record_id,
                        "attribute": row.attribute_code,
                        "context": contexts.get(&row.context_id),
                        "value": value,
                        "active": row.active,
                        "set_at": row.created_at,
                        "replaced_at": row.archived_at,
                    }),
                ))
            })
            .collect()
    }
}

#[derive(sqlx::FromRow)]
struct HistoryRow {
    id: Uuid,
    archived_at: DateTime<Utc>,
    record_id: Uuid,
    attribute_code: String,
    context_id: Uuid,
    created_at: DateTime<Utc>,
    active: bool,
    relationship_target_record_id: Option<Uuid>,
    file_ids: Option<Value>,
    #[sqlx(flatten)]
    native: NativeValueRow,
}

/// A file value as a record line carries it.
fn file_reference(file: &Value, files: &HashMap<Uuid, Value>) -> Value {
    let id = file["id"].as_str().and_then(|id| id.parse::<Uuid>().ok());
    let mut reference = json!({ "id": file["id"], "sha256": file["sha256"], "path": null });
    if let Some(known) = id.and_then(|id| files.get(&id))
        && let (Some(reference), Some(known)) = (reference.as_object_mut(), known.as_object())
    {
        reference.extend(known.clone());
    }
    reference
}

/// Context codes by ID.
pub(super) async fn context_codes(
    connection: &mut PgConnection,
    workspace_id: Uuid,
) -> Result<HashMap<Uuid, String>, RepositoryError> {
    let tree = ContextTree::load(connection, workspace_id).await?;
    Ok(tree
        .nodes()
        .iter()
        .map(|node| (node.id, node.code.clone()))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_become_one_portable_path_segment() {
        assert_eq!(safe_name("lamp.jpg"), "lamp.jpg");
        assert_eq!(safe_name("../../etc/passwd"), "_.._etc_passwd");
        assert_eq!(safe_name("a\\b:c*?.txt"), "a_b_c__.txt");
        assert_eq!(safe_name("..."), "file");
        assert_eq!(safe_name(""), "file");
        assert_eq!(safe_name("con.txt"), "_con.txt");
        assert_eq!(safe_name("Zażółć.pdf"), "Zażółć.pdf");
        assert_eq!(
            safe_name(&"x".repeat(500)).chars().count(),
            MAX_FILE_NAME_CHARS
        );
        assert_eq!(
            file_path(Uuid::nil(), "report.pdf"),
            "files/00000000-0000-0000-0000-000000000000/report.pdf"
        );
        assert_eq!(records_path("product", 1), "records/product.jsonl");
        assert_eq!(records_path("product", 3), "records/product-3.jsonl");
        assert_eq!(csv_path("product", 2), "csv/product/product-0002.csv");
    }

    #[test]
    fn only_text_is_deflated_hard() {
        assert_eq!(
            compression_for("text/csv; charset=utf-8"),
            EntryCompression::Text
        );
        assert_eq!(
            compression_for("application/ld+json"),
            EntryCompression::Text
        );
        assert_eq!(compression_for("image/svg+xml"), EntryCompression::Text);
        assert_eq!(compression_for("image/jpeg"), EntryCompression::Stored);
        assert_eq!(compression_for("application/pdf"), EntryCompression::Stored);
    }
}
