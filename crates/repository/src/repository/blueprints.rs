use super::generations::{Generation, advance_generation};
use super::relationship_paths::{
    LoadedBlueprints, OnceLoader, PathWalkError, walk_relationship_path,
};
use super::values::NativeValue;
use super::*;
use crate::domain_events::{
    BLUEPRINT_CREATED_V1, BLUEPRINT_PUBLISHED_V1, BLUEPRINT_REVISION_CREATED_V1,
    BlueprintRevisionV1, EventSource, EventSourceKind, NewDomainEvent,
};
use crate::extensions::ContributionView;
use crate::model::{BlueprintOwner, PublishedBlueprint, TablePathAttribute};
use crate::persistence_rows::{Db, IntoDomain};
use attricat_blueprint::{AttributeDeclaration, GeneratedValue, parse};
use attricat_cache::{CacheKey, Policy};
use attricat_domain::attribute_options::Cardinality;
use attricat_domain::states::RevisionStatus;
use attricat_validation::validate_json_schema;
use serde_json::json;
use sqlx::AssertSqlSafe;
use std::collections::HashMap;
use std::sync::Arc;
use uuid::Uuid;

mod archives;
mod cached;
mod revisions;

use cached::{describe_attributes, selected_descriptions};

/// The `blueprints` columns a [`Blueprint`] row is read from.
const BLUEPRINT_COLUMNS: &str = "id, code, name, kind, version, includes, views, record_schema, status, published_at, created_at, updated_at, deleted_at, definition, definition_hash, movements, duplicate";

/// The `attributes` columns an [`Attribute`] row is read from.
pub(crate) const ATTRIBUTE_COLUMNS: &str = "id, blueprint_id, blueprint_version, code, name, value_type, value_schema, extension_type, default_value, default_from, file_policy, target_blueprint_code, target_blueprint_codes, cardinality, target_cardinality, hierarchy, tags, context_fallback, context_editable, readonly, lock_when_referenced, owned_blueprint_code, back_link, generated, balance, target_scope, picker_filter, position, created_at, updated_at, deleted_at";

/// The ID and version of a blueprint's latest published revision, by code
/// (`$1`) in a workspace (`$2`).
pub(crate) const LATEST_PUBLISHED_BY_CODE: &str = "SELECT id, version FROM blueprints WHERE code = $1 AND workspace_id = $2 AND status = 'published' AND deleted_at IS NULL ORDER BY version DESC LIMIT 1";
/// As [`LATEST_PUBLISHED_BY_CODE`], by blueprint ID (`$1`).
const LATEST_PUBLISHED_BY_ID: &str = "SELECT id, version FROM blueprints WHERE id = $1 AND workspace_id = $2 AND status = 'published' AND deleted_at IS NULL ORDER BY version DESC LIMIT 1";

#[derive(sqlx::FromRow)]
struct LatestBlueprint {
    version: i64,
    code: Option<String>,
    definition_hash: String,
}

impl AttricatRepository {
    pub async fn list_record_blueprints(
        &self,
        include_drafts: bool,
    ) -> Result<Vec<Blueprint>, RepositoryError> {
        Ok(sqlx::query_as::<_, Db<Blueprint>>(
            r#"SELECT DISTINCT ON (id)
                     id, code, name, kind, version, views, includes, record_schema, status, published_at, created_at, updated_at,
                    deleted_at, definition, definition_hash, movements, duplicate
               FROM blueprints
               WHERE kind = 'record' AND deleted_at IS NULL
                 AND ($1 OR status = 'published')
                 AND workspace_id = $2
               ORDER BY id, version DESC"#,
        )
        .bind(include_drafts)
        .bind(self.workspace_id.0)
        .fetch_all(&self.pool)
        .await?
        .into_domain())
    }

    pub async fn list_blueprints(&self) -> Result<Vec<Blueprint>, RepositoryError> {
        Ok(sqlx::query_as::<_, Db<Blueprint>>(
            r#"SELECT DISTINCT ON (id)
                     id, code, name, kind, version, views, includes, record_schema, status, published_at, created_at, updated_at,
                    deleted_at, definition, definition_hash, movements, duplicate
               FROM blueprints
               WHERE deleted_at IS NULL AND workspace_id = $1
               ORDER BY id, version DESC"#,
        )
        .bind(self.workspace_id.0)
        .fetch_all(&self.pool)
        .await?
        .into_domain())
    }

    pub async fn list_blueprint_revisions(
        &self,
        blueprint_id: Uuid,
    ) -> Result<Vec<Blueprint>, RepositoryError> {
        Ok(sqlx::query_as::<_, Db<Blueprint>>(AssertSqlSafe(format!(
            r#"SELECT {BLUEPRINT_COLUMNS}
               FROM blueprints
               WHERE id = $1 AND workspace_id = $2 AND deleted_at IS NULL
               ORDER BY version DESC"#
        )))
        .bind(blueprint_id)
        .bind(self.workspace_id.0)
        .fetch_all(&self.pool)
        .await?
        .into_domain())
    }

    pub async fn get_current_blueprint(
        &self,
        blueprint_id: Uuid,
    ) -> Result<Option<BlueprintWithAttributes>, RepositoryError> {
        if let Some(latest) = self
            .latest_published_revision(LatestBy::Id(blueprint_id))
            .await?
        {
            return match latest {
                Some((id, version)) => self.get_blueprint_revision(id, version).await,
                None => Ok(None),
            };
        }
        let blueprint = sqlx::query_as::<_, Db<Blueprint>>(AssertSqlSafe(format!(
            r#"SELECT {BLUEPRINT_COLUMNS}
               FROM blueprints
               WHERE id = $1 AND workspace_id = $2 AND status = 'published' AND deleted_at IS NULL
               ORDER BY version DESC
               LIMIT 1"#
        )))
        .bind(blueprint_id)
        .bind(self.workspace_id.0)
        .fetch_optional(&self.pool)
        .await?
        .into_domain();

        self.with_attributes(blueprint).await
    }

    /// The code of a blueprint revision and the `(extension id, contribution
    /// id)` pairs its `view` lists under `extensions`, in order, or `None`
    /// when the revision does not exist.
    pub async fn blueprint_view_extensions(
        &self,
        blueprint_id: Uuid,
        version: i64,
        view: ContributionView,
    ) -> Result<Option<(String, Vec<(String, String)>)>, RepositoryError> {
        Ok(self
            .get_blueprint_revision(blueprint_id, version)
            .await?
            .map(|revision| {
                let entries = view_extensions(&revision.blueprint.views, view)
                    .iter()
                    .filter_map(|entry| {
                        attricat_blueprint::view_extension_key(entry)
                            .map(|(extension, id)| (extension.to_owned(), id.to_owned()))
                    })
                    .collect();
                (revision.blueprint.code, entries)
            }))
    }

    pub async fn get_blueprint_revision(
        &self,
        blueprint_id: Uuid,
        version: i64,
    ) -> Result<Option<BlueprintWithAttributes>, RepositoryError> {
        if let Some(revision) = self
            .cached_decorated_revision(&self.revision_key(blueprint_id, version))
            .await?
        {
            return Ok(Some(revision));
        }
        let blueprint = self.blueprint_revision_row(blueprint_id, version).await?;
        self.with_attributes(blueprint).await
    }

    pub async fn get_blueprint_by_code(
        &self,
        code: &str,
    ) -> Result<Option<BlueprintWithAttributes>, RepositoryError> {
        validate_code(code)?;
        if let Some(latest) = self.latest_published_revision(LatestBy::Code(code)).await? {
            return match latest {
                Some((id, version)) => self.get_blueprint_revision(id, version).await,
                None => Ok(None),
            };
        }
        let blueprint = sqlx::query_as::<_, Db<Blueprint>>(AssertSqlSafe(format!(
            r#"SELECT {BLUEPRINT_COLUMNS}
               FROM blueprints
               WHERE code = $1 AND status = 'published' AND workspace_id = $2 AND deleted_at IS NULL
               ORDER BY version DESC
               LIMIT 1"#
        )))
        .bind(code)
        .bind(self.workspace_id.0)
        .fetch_optional(&self.pool)
        .await?
        .into_domain();

        self.with_attributes(blueprint).await
    }

    pub async fn get_blueprint_by_code_including_drafts(
        &self,
        code: &str,
    ) -> Result<Option<BlueprintWithAttributes>, RepositoryError> {
        validate_code(code)?;
        let blueprint = sqlx::query_as::<_, Db<Blueprint>>(AssertSqlSafe(format!(
            r#"SELECT {BLUEPRINT_COLUMNS}
               FROM blueprints
               WHERE code = $1 AND workspace_id = $2 AND deleted_at IS NULL
               ORDER BY version DESC
               LIMIT 1"#
        )))
        .bind(code)
        .bind(self.workspace_id.0)
        .fetch_optional(&self.pool)
        .await?
        .into_domain();
        self.with_attributes(blueprint).await
    }

    pub async fn get_blueprint_by_code_and_version(
        &self,
        code: &str,
        version: i64,
    ) -> Result<Option<BlueprintWithAttributes>, RepositoryError> {
        validate_code(code)?;
        if let Some(family) = self.revision_family(code, version).await? {
            if let Some(revision) = self
                .cached_decorated_revision(&self.revision_key(family, version))
                .await?
            {
                return Ok(Some(revision));
            }
            let blueprint = self.blueprint_revision_row(family, version).await?;
            return self.with_attributes(blueprint).await;
        }
        // A family not found may be cached from before it was created.
        let blueprint = sqlx::query_as::<_, Db<Blueprint>>(AssertSqlSafe(format!(
            r#"SELECT {BLUEPRINT_COLUMNS}
               FROM blueprints
               WHERE code = $1 AND version = $2 AND workspace_id = $3 AND deleted_at IS NULL"#
        )))
        .bind(code)
        .bind(version)
        .bind(self.workspace_id.0)
        .fetch_optional(&self.pool)
        .await?
        .into_domain();

        self.with_attributes(blueprint).await
    }

    pub async fn get_published_blueprint_by_code_and_version(
        &self,
        code: &str,
        version: i64,
    ) -> Result<Option<BlueprintWithAttributes>, RepositoryError> {
        validate_code(code)?;
        if let Some(family) = self.revision_family(code, version).await? {
            // Only published revisions are cached.
            if let Some(revision) = self
                .cached_decorated_revision(&self.revision_key(family, version))
                .await?
            {
                return Ok(Some(revision));
            }
            let blueprint = self
                .blueprint_revision_row(family, version)
                .await?
                .filter(|blueprint| blueprint.status == RevisionStatus::Published);
            return self.with_attributes(blueprint).await;
        }
        // A family not found may be cached from before it was created.
        let blueprint = sqlx::query_as::<_, Db<Blueprint>>(
            AssertSqlSafe(format!(r#"SELECT {BLUEPRINT_COLUMNS}
               FROM blueprints
               WHERE code = $1 AND version = $2 AND status = 'published' AND workspace_id = $3 AND deleted_at IS NULL"#)),
        )
        .bind(code)
        .bind(version)
        .bind(self.workspace_id.0)
        .fetch_optional(&self.pool)
        .await?
        .into_domain();
        self.with_attributes(blueprint).await
    }

    pub async fn list_attributes(
        &self,
        blueprint_id: Uuid,
        blueprint_version: i64,
    ) -> Result<Vec<Attribute>, RepositoryError> {
        if let Some(revision) = self
            .cached_revision(&self.revision_key(blueprint_id, blueprint_version))
            .await
        {
            return Ok(revision.1.clone());
        }
        Ok(sqlx::query_as::<_, Db<Attribute>>(AssertSqlSafe(format!(
            r#"SELECT {ATTRIBUTE_COLUMNS}
               FROM attributes
               WHERE blueprint_id = $1 AND blueprint_version = $2 AND workspace_id = $3 AND deleted_at IS NULL
               ORDER BY position"#
        )))
        .bind(blueprint_id)
        .bind(blueprint_version)
        .bind(self.workspace_id.0)
        .fetch_all(&self.pool)
        .await?
        .into_domain())
    }

    /// The latest published revision of blueprint `code` with its attributes,
    /// as a relationship path reaching it sees it. It skips the read-time
    /// decoration, whose table paths would follow paths of their own, but
    /// fills the revision cache that decorated reads share.
    pub(super) async fn latest_published_path_blueprint(
        &self,
        code: &str,
    ) -> Result<Option<super::relationship_paths::PathBlueprint>, RepositoryError> {
        let latest = match self.latest_published_revision(LatestBy::Code(code)).await? {
            Some(latest) => latest,
            None => self.query_latest_published(LatestBy::Code(code)).await?,
        };
        let Some((id, version)) = latest else {
            return Ok(None);
        };
        let (name, attributes) = match self.cached_revision(&self.revision_key(id, version)).await {
            Some(revision) => (revision.0.name.clone(), revision.1.clone()),
            None => match self.blueprint_revision_row(id, version).await? {
                Some(blueprint) => (
                    blueprint.name.clone(),
                    self.revision_attributes(&blueprint).await?,
                ),
                None => return Ok(None),
            },
        };
        Ok(Some(super::relationship_paths::PathBlueprint {
            id,
            code: code.to_owned(),
            name: Some(name),
            attributes: attributes.into(),
        }))
    }
}

#[derive(Clone, Copy)]
enum LatestBy<'a> {
    Id(Uuid),
    Code(&'a str),
}

/// A published revision's row and attributes.
pub(super) type CachedRevision = (Blueprint, Vec<Attribute>);

impl AttricatRepository {
    /// `(provider, type, version, primitive)` of every attribute type declared
    /// by an enabled extension, each manifest decoded once.
    pub(super) async fn enabled_extension_attribute_types(
        &self,
    ) -> Result<HashSet<(String, String, String, String)>, RepositoryError> {
        let enabled = sqlx::query_as::<_, (String, Uuid)>(
            "SELECT i.extension_id, i.installed_release_id FROM extension_installations i JOIN workspaces w ON w.id = i.workspace_id WHERE i.workspace_id = $1 AND i.state = 'enabled' AND w.extensions_enabled",
        )
        .bind(self.workspace_id.0)
        .fetch_all(&self.pool)
        .await?;
        let mut types = HashSet::new();
        for (extension_id, release_id) in enabled {
            // An undecodable manifest declares no available type.
            let Ok(manifest) = self.cached_release_manifest(release_id).await else {
                continue;
            };
            types.extend(manifest.attribute_types.iter().map(|declaration| {
                (
                    extension_id.clone(),
                    declaration.id.clone(),
                    declaration.version.clone(),
                    declaration.primitive.clone(),
                )
            }));
        }
        Ok(types)
    }
}

pub(super) fn blueprint_event(
    repository: &AttricatRepository,
    event_type: &str,
    blueprint: &Blueprint,
) -> NewDomainEvent {
    NewDomainEvent {
        event_type: event_type.to_owned(),
        aggregate_kind: "blueprint".to_owned(),
        aggregate_id: blueprint.id,
        correlation_id: repository
            .audit_context
            .as_ref()
            .map(|audit| audit.correlation_id)
            .unwrap_or_else(Uuid::new_v4),
        causation_id: None,
        source: EventSource {
            kind: EventSourceKind::Api,
            name: "attricat_api".to_owned(),
        },
        metadata: json!({}),
        payload: serde_json::to_value(BlueprintRevisionV1 {
            blueprint_id: blueprint.id,
            code: blueprint.code.clone(),
            kind: blueprint.kind.clone(),
            version: blueprint.version,
        })
        .expect("blueprint event payload is serializable"),
    }
}

/// The entries a stored revision's `view` lists under `extensions`. Stored
/// views were validated when the revision was saved; anything else lists none.
pub(crate) fn view_extensions(views: &serde_json::Value, view: ContributionView) -> Vec<String> {
    views
        .get(view.as_str())
        .and_then(|definition| definition.get("extensions"))
        .and_then(serde_json::Value::as_array)
        .map(|entries| {
            entries
                .iter()
                .filter_map(|entry| entry.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}
