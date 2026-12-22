use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

use attricat_cache::{CacheKey, Policy};
use serde::{Deserialize, Serialize};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use super::generations::{Generation, advance_generation};
use super::{AttricatRepository, RepositoryError};
use attricat_domain::navigation::{MAX_EXPLORE_NAVIGATION_SECTION_CHARS, is_valid_section_label};
use attricat_domain::permissions::Permission;

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq, schemars::JsonSchema)]
pub struct ExploreNavigationEntry {
    pub blueprint_code: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub visible_to_role_codes: Vec<String>,
    /// The declared section this shortcut is grouped under; shortcuts without
    /// one are listed first. The label may contain lexicon references.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub section: Option<String>,
}

/// Where the shortcuts are stored in `workspaces.settings`.
pub(super) const EXPLORE_NAVIGATION_SETTING: &str = "explore_navigation";

/// Where the ordered section names are stored, beside the shortcuts.
pub(super) const SECTIONS_SETTING: &str = "explore_navigation_sections";

/// Workspace navigation as administrators edit it: the shortcuts, and the
/// sections in sidebar order, including those without shortcuts yet.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ConfiguredExploreNavigation {
    pub explore_navigation: Vec<ExploreNavigationEntry>,
    #[serde(default)]
    pub sections: Vec<String>,
}

/// The workspace-wide part of Explore navigation.
#[derive(Debug, Deserialize, Serialize)]
struct ExploreNavigationConfiguration {
    /// Shortcuts in sidebar order: ungrouped first, then by declared section.
    entries: Vec<ExploreNavigationEntry>,
    /// Latest published name and tile color by blueprint code.
    names: HashMap<String, (String, Option<String>)>,
}

#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct ExploreNavigationItem {
    pub blueprint_code: String,
    pub blueprint_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub section: Option<String>,
}

/// Orders shortcuts as the sidebar lists them: those without a section first,
/// then each declared section in turn, then sections that were never
/// declared (from data written before sections were declared) in the order of
/// their first shortcut. The saved order is kept within each group.
fn in_sidebar_order(
    entries: Vec<ExploreNavigationEntry>,
    sections: &[String],
) -> Vec<ExploreNavigationEntry> {
    let mut rank: HashMap<&str, usize> = sections
        .iter()
        .enumerate()
        .map(|(index, name)| (name.as_str(), index + 1))
        .collect();
    let mut keyed = Vec::with_capacity(entries.len());
    for (position, entry) in entries.iter().enumerate() {
        let group = match entry.section.as_deref() {
            None => 0,
            Some(name) => {
                let next = rank.len() + 1;
                *rank.entry(name).or_insert(next)
            }
        };
        keyed.push((group, position));
    }
    keyed.sort_unstable();
    let mut entries: Vec<Option<ExploreNavigationEntry>> = entries.into_iter().map(Some).collect();
    keyed
        .into_iter()
        .filter_map(|(_, position)| entries[position].take())
        .collect()
}

fn read_navigation_settings(settings: &serde_json::Value) -> ConfiguredExploreNavigation {
    ConfiguredExploreNavigation {
        explore_navigation: settings
            .get(EXPLORE_NAVIGATION_SETTING)
            .cloned()
            .and_then(|value| serde_json::from_value(value).ok())
            .unwrap_or_default(),
        sections: settings
            .get(SECTIONS_SETTING)
            .cloned()
            .and_then(|value| serde_json::from_value(value).ok())
            .unwrap_or_default(),
    }
}

/// Checks the declared sections: valid, distinct labels that every shortcut's
/// section names.
fn validate_sections(navigation: &ConfiguredExploreNavigation) -> Result<(), RepositoryError> {
    let mut declared = HashSet::new();
    for section in &navigation.sections {
        if !is_valid_section_label(section) {
            return Err(RepositoryError::InvalidExploreNavigation(format!(
                "section labels must be 1-{MAX_EXPLORE_NAVIGATION_SECTION_CHARS} characters without surrounding whitespace"
            )));
        }
        if !declared.insert(section.as_str()) {
            return Err(RepositoryError::InvalidExploreNavigation(format!(
                "section \"{section}\" is listed more than once"
            )));
        }
    }
    for entry in &navigation.explore_navigation {
        if let Some(section) = &entry.section
            && !declared.contains(section.as_str())
        {
            return Err(RepositoryError::InvalidExploreNavigation(format!(
                "shortcut section \"{section}\" must be listed in sections"
            )));
        }
    }
    Ok(())
}

impl AttricatRepository {
    async fn require_workspace_navigation_permission(
        &self,
        actor_id: Uuid,
        workspace_id: Uuid,
    ) -> Result<(), RepositoryError> {
        if self
            .is_authorized(
                actor_id,
                workspace_id,
                Permission::WorkspaceNavigationManage,
                None,
                None,
            )
            .await?
        {
            Ok(())
        } else {
            Err(RepositoryError::NotFound("permission"))
        }
    }

    pub async fn list_explore_navigation(
        &self,
        actor_id: Uuid,
        workspace_id: Uuid,
    ) -> Result<Vec<ExploreNavigationItem>, RepositoryError> {
        let configuration = self.explore_navigation_configuration(workspace_id).await?;
        if configuration.entries.is_empty() {
            return Ok(Vec::new());
        }
        let held_roles: Vec<String> = sqlx::query_scalar(
            "SELECT DISTINCT r.code FROM workspace_memberships m JOIN role_grants g ON g.membership_id = m.id AND g.workspace_id = m.workspace_id JOIN roles r ON r.id = g.role_id WHERE m.user_id = $1 AND m.workspace_id = $2 AND m.state = 'active'",
        )
        .bind(actor_id)
        .bind(workspace_id)
        .fetch_all(&self.pool)
        .await?;
        let held_roles: HashSet<_> = held_roles.into_iter().collect();
        let entries: Vec<&ExploreNavigationEntry> = configuration
            .entries
            .iter()
            .filter(|entry| {
                entry.visible_to_role_codes.is_empty()
                    || entry
                        .visible_to_role_codes
                        .iter()
                        .any(|role| held_roles.contains(role))
            })
            .collect();
        if entries.is_empty() {
            return Ok(Vec::new());
        }
        let codes: Vec<String> = entries
            .iter()
            .map(|entry| entry.blueprint_code.clone())
            .collect();
        let readable = self
            .authorized_target_codes(actor_id, workspace_id, Permission::RecordsRead, &codes)
            .await?;
        let names = &configuration.names;
        let mut items = Vec::new();
        for entry in entries {
            if !readable.contains(&entry.blueprint_code) {
                continue;
            }
            if let Some((blueprint_name, color)) = names.get(&entry.blueprint_code) {
                items.push(ExploreNavigationItem {
                    color: color.clone(),
                    blueprint_name: blueprint_name.clone(),
                    blueprint_code: entry.blueprint_code.clone(),
                    section: entry.section.clone(),
                });
            }
        }
        Ok(items)
    }

    /// The configured entries and their blueprints' latest published names,
    /// or every listed blueprint while nothing is configured; the same for
    /// every member. Navigation writes and publications advance
    /// the attricat generation the cache key carries.
    async fn explore_navigation_configuration(
        &self,
        workspace_id: Uuid,
    ) -> Result<Arc<ExploreNavigationConfiguration>, RepositoryError> {
        let load = || async {
            // Stored configuration is written only by the validated method
            // below. Treat malformed legacy data as no navigation rather than
            // failing sidebar rendering.
            let settings: serde_json::Value = sqlx::query_scalar(
                "SELECT settings FROM workspaces WHERE id = $1 AND deleted_at IS NULL",
            )
            .bind(workspace_id)
            .fetch_optional(&self.pool)
            .await?
            .unwrap_or(serde_json::json!({}));
            let navigation = read_navigation_settings(&settings);
            let entries = in_sidebar_order(navigation.explore_navigation, &navigation.sections);
            if entries.is_empty() {
                return self.default_explore_navigation(workspace_id).await;
            }
            let codes: Vec<&str> = entries
                .iter()
                .map(|entry| entry.blueprint_code.as_str())
                .collect();
            let names = sqlx::query_as::<_, (String, String, Option<String>)>(
                "SELECT DISTINCT ON (code) code, name, color FROM blueprints WHERE workspace_id = $1 AND code = ANY($2) AND kind = 'record' AND status = 'published' AND deleted_at IS NULL ORDER BY code, version DESC",
            )
            .bind(workspace_id)
            .bind(&codes)
            .fetch_all(&self.pool)
            .await?
            .into_iter()
            .map(|(code, name, color)| (code, (name, color)))
            .collect();
            Ok::<_, RepositoryError>(ExploreNavigationConfiguration { entries, names })
        };
        // The generations belong to this repository's workspace.
        match self
            .generations()
            .filter(|_| workspace_id == self.workspace_id.0)
        {
            Some(generations) => {
                self.cache
                    .fetch(
                        CacheKey::new(
                            "explore_navigation",
                            &[&workspace_id, &generations.attricat_generation],
                        ),
                        &[],
                        Policy::Generation,
                        load,
                    )
                    .await
            }
            None => load().await.map(Arc::new),
        }
    }

    /// What a workspace with no shortcuts shows: every published record
    /// blueprint the Explorer lists, by name, so a new workspace's sidebar
    /// and dashboard lead to its records before anyone arranges them.
    /// Archived blueprints and those with `views.explorer.listed: false`
    /// are left out, as in the Explorer's blueprint select.
    async fn default_explore_navigation(
        &self,
        workspace_id: Uuid,
    ) -> Result<ExploreNavigationConfiguration, RepositoryError> {
        let rows = sqlx::query_as::<_, (String, String, Option<String>)>(
            "SELECT latest.code, latest.name, latest.color FROM (SELECT DISTINCT ON (code) id, code, name, color, views FROM blueprints WHERE workspace_id = $1 AND kind = 'record' AND status = 'published' AND deleted_at IS NULL ORDER BY code, version DESC) latest LEFT JOIN blueprint_archives ar ON ar.workspace_id = $1 AND ar.blueprint_id = latest.id WHERE ar.blueprint_id IS NULL AND COALESCE(latest.views->'explorer'->>'listed', 'true') <> 'false' ORDER BY lower(latest.name), latest.code",
        )
        .bind(workspace_id)
        .fetch_all(&self.pool)
        .await?;
        Ok(ExploreNavigationConfiguration {
            entries: rows
                .iter()
                .map(|(code, _, _)| ExploreNavigationEntry {
                    blueprint_code: code.clone(),
                    visible_to_role_codes: Vec::new(),
                    section: None,
                })
                .collect(),
            names: rows
                .into_iter()
                .map(|(code, name, color)| (code, (name, color)))
                .collect(),
        })
    }

    /// The shortcuts and declared sections. Sections a shortcut uses but that
    /// were never declared are listed after the declared ones, so saving
    /// them back is valid.
    pub async fn configured_explore_navigation(
        &self,
        actor_id: Uuid,
        workspace_id: Uuid,
    ) -> Result<ConfiguredExploreNavigation, RepositoryError> {
        self.require_workspace_navigation_permission(actor_id, workspace_id)
            .await?;
        let settings: serde_json::Value = sqlx::query_scalar(
            "SELECT settings FROM workspaces WHERE id = $1 AND deleted_at IS NULL",
        )
        .bind(workspace_id)
        .fetch_optional(&self.pool)
        .await?
        .unwrap_or(serde_json::json!({}));
        let mut navigation = read_navigation_settings(&settings);
        for entry in &navigation.explore_navigation {
            if let Some(section) = &entry.section
                && !navigation.sections.contains(section)
            {
                navigation.sections.push(section.clone());
            }
        }
        Ok(navigation)
    }

    pub async fn update_explore_navigation(
        &self,
        actor_id: Uuid,
        workspace_id: Uuid,
        navigation: &ConfiguredExploreNavigation,
    ) -> Result<(), RepositoryError> {
        self.require_workspace_navigation_permission(actor_id, workspace_id)
            .await?;
        validate_sections(navigation)?;
        let entries = &navigation.explore_navigation;
        let mut tx = self.pool.begin().await?;
        self.lock_workspace_for_explore_navigation_in_transaction(&mut tx, workspace_id)
            .await?;
        self.validate_explore_navigation_entries_in_transaction(&mut tx, workspace_id, entries)
            .await?;
        sqlx::query(
            "UPDATE workspaces SET settings = jsonb_set(settings, ARRAY[$1], $2::jsonb, true) WHERE id = $3 AND deleted_at IS NULL",
        )
        .bind(SECTIONS_SETTING)
        .bind(serde_json::to_value(&navigation.sections).expect("section names serialize"))
        .bind(workspace_id)
        .execute(&mut *tx)
        .await?;
        self.write_explore_navigation_in_transaction(&mut tx, workspace_id, entries)
            .await?;
        self.commit_mutation(tx).await
    }

    async fn lock_workspace_for_explore_navigation_in_transaction(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        workspace_id: Uuid,
    ) -> Result<serde_json::Value, RepositoryError> {
        sqlx::query_scalar(
            "SELECT COALESCE(settings->$2, '[]'::jsonb) FROM workspaces WHERE id = $1 AND deleted_at IS NULL FOR UPDATE",
        )
        .bind(workspace_id)
        .bind(EXPLORE_NAVIGATION_SETTING)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or(RepositoryError::NotFound("workspace"))
    }

    pub(super) async fn lock_explore_navigation_in_transaction(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        workspace_id: Uuid,
    ) -> Result<Vec<ExploreNavigationEntry>, RepositoryError> {
        let value = self
            .lock_workspace_for_explore_navigation_in_transaction(tx, workspace_id)
            .await?;
        parse_stored_explore_navigation(value).map_err(|()| RepositoryError::SolutionPackPlanStale)
    }

    pub(super) async fn validate_explore_navigation_entries_in_transaction(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        workspace_id: Uuid,
        entries: &[ExploreNavigationEntry],
    ) -> Result<(), RepositoryError> {
        let mut codes = HashSet::new();
        let mut role_codes = HashSet::new();
        for entry in entries {
            if entry.blueprint_code.is_empty() || !codes.insert(entry.blueprint_code.as_str()) {
                return Err(RepositoryError::InvalidCode);
            }
            if let Some(section) = &entry.section
                && !is_valid_section_label(section)
            {
                return Err(RepositoryError::InvalidExploreNavigation(format!(
                    "section labels must be 1-{MAX_EXPLORE_NAVIGATION_SECTION_CHARS} characters without surrounding whitespace"
                )));
            }
            let entry_roles: HashSet<_> = entry.visible_to_role_codes.iter().collect();
            if entry_roles.len() != entry.visible_to_role_codes.len() {
                return Err(RepositoryError::InvalidCode);
            }
            role_codes.extend(entry.visible_to_role_codes.iter().map(String::as_str));
        }
        // One query each for all blueprints and all roles, however many
        // shortcuts there are; the shared locks keep them until commit.
        let codes: Vec<&str> = codes.into_iter().collect();
        let published: HashSet<String> = sqlx::query_scalar(
            "SELECT code FROM blueprints WHERE workspace_id = $1 AND code = ANY($2) AND kind = 'record' AND status = 'published' AND deleted_at IS NULL FOR SHARE",
        )
        .bind(workspace_id)
        .bind(&codes)
        .fetch_all(&mut **tx)
        .await?
        .into_iter()
        .collect();
        if published.len() != codes.len() {
            return Err(RepositoryError::NotFound("published record blueprint"));
        }
        let role_codes: Vec<&str> = role_codes.into_iter().collect();
        let known_roles: HashSet<String> = sqlx::query_scalar(
            "SELECT code FROM roles WHERE code = ANY($1) AND (is_system OR workspace_id = $2) FOR SHARE",
        )
        .bind(&role_codes)
        .bind(workspace_id)
        .fetch_all(&mut **tx)
        .await?
        .into_iter()
        .collect();
        if known_roles.len() != role_codes.len() {
            return Err(RepositoryError::NotFound("workspace role"));
        }
        Ok(())
    }

    /// Adds the `sections` the workspace has not declared yet after the ones
    /// it has, keeping the given order. Sections the `current` shortcuts use
    /// without declaring them are declared first, so they keep their place
    /// ahead of the new ones. The caller holds the workspace lock.
    pub(super) async fn declare_explore_navigation_sections_in_transaction(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        workspace_id: Uuid,
        current: &[ExploreNavigationEntry],
        sections: &[String],
    ) -> Result<(), RepositoryError> {
        if sections.is_empty() {
            return Ok(());
        }
        let stored: Option<serde_json::Value> = sqlx::query_scalar(
            "SELECT settings->$1 FROM workspaces WHERE id = $2 AND deleted_at IS NULL",
        )
        .bind(SECTIONS_SETTING)
        .bind(workspace_id)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or(RepositoryError::NotFound("workspace"))?;
        let mut declared: Vec<String> = stored
            .and_then(|value| serde_json::from_value(value).ok())
            .unwrap_or_default();
        let before = declared.len();
        let in_use = current.iter().filter_map(|entry| entry.section.as_ref());
        for section in in_use.chain(sections) {
            if !declared.contains(section) {
                declared.push(section.clone());
            }
        }
        if declared.len() == before {
            return Ok(());
        }
        sqlx::query(
            "UPDATE workspaces SET settings = jsonb_set(settings, ARRAY[$1], $2::jsonb, true) WHERE id = $3 AND deleted_at IS NULL",
        )
        .bind(SECTIONS_SETTING)
        .bind(serde_json::to_value(&declared).expect("section names serialize"))
        .bind(workspace_id)
        .execute(&mut **tx)
        .await?;
        Ok(())
    }

    /// Removes `sections` from the declared ones. The caller holds the
    /// workspace lock and has moved every shortcut out of them.
    pub(super) async fn remove_explore_navigation_sections_in_transaction(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        workspace_id: Uuid,
        sections: &[String],
    ) -> Result<(), RepositoryError> {
        if sections.is_empty() {
            return Ok(());
        }
        sqlx::query(
            "UPDATE workspaces SET settings = jsonb_set(settings, ARRAY[$1], (settings->$1) - $2::text[]) WHERE id = $3 AND deleted_at IS NULL AND jsonb_typeof(settings->$1) = 'array'",
        )
        .bind(SECTIONS_SETTING)
        .bind(sections)
        .bind(workspace_id)
        .execute(&mut **tx)
        .await?;
        Ok(())
    }

    pub(super) async fn write_explore_navigation_in_transaction(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        workspace_id: Uuid,
        entries: &[ExploreNavigationEntry],
    ) -> Result<(), RepositoryError> {
        let updated = sqlx::query(
            "UPDATE workspaces SET settings = jsonb_set(settings, ARRAY[$3], $1::jsonb, true), updated_at = now() WHERE id = $2 AND deleted_at IS NULL",
        )
        .bind(serde_json::to_value(entries).expect("navigation entries serialize"))
        .bind(workspace_id)
        .bind(EXPLORE_NAVIGATION_SETTING)
        .execute(&mut **tx)
        .await?;
        if updated.rows_affected() != 1 {
            return Err(RepositoryError::NotFound("workspace"));
        }
        advance_generation(tx, workspace_id, Generation::Attricat).await?;
        Ok(())
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StoredExploreNavigationEntry {
    blueprint_code: String,
    #[serde(default)]
    visible_to_role_codes: Vec<String>,
    #[serde(default)]
    section: Option<String>,
}

pub(super) fn parse_stored_explore_navigation(
    value: serde_json::Value,
) -> Result<Vec<ExploreNavigationEntry>, ()> {
    let entries = serde_json::from_value::<Vec<StoredExploreNavigationEntry>>(value)
        .map_err(|_| ())?
        .into_iter()
        .map(|entry| ExploreNavigationEntry {
            blueprint_code: entry.blueprint_code,
            visible_to_role_codes: entry.visible_to_role_codes,
            section: entry.section,
        })
        .collect::<Vec<_>>();
    let mut blueprint_codes = HashSet::new();
    for entry in &entries {
        if entry.blueprint_code.is_empty() || !blueprint_codes.insert(&entry.blueprint_code) {
            return Err(());
        }
        if entry
            .section
            .as_deref()
            .is_some_and(|section| !is_valid_section_label(section))
        {
            return Err(());
        }
        let role_codes = entry.visible_to_role_codes.iter().collect::<HashSet<_>>();
        if role_codes.len() != entry.visible_to_role_codes.len() {
            return Err(());
        }
    }
    Ok(entries)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn entry(code: &str, section: Option<&str>) -> ExploreNavigationEntry {
        ExploreNavigationEntry {
            blueprint_code: code.into(),
            visible_to_role_codes: Vec::new(),
            section: section.map(Into::into),
        }
    }

    #[test]
    fn sidebar_order_follows_declared_sections_then_undeclared_ones() {
        let ordered = in_sidebar_order(
            vec![
                entry("a", Some("Sales")),
                entry("b", Some("Legacy")),
                entry("c", None),
                entry("d", Some("Stock")),
                entry("e", Some("Sales")),
            ],
            &["Stock".into(), "Empty".into(), "Sales".into()],
        );
        let codes: Vec<_> = ordered.iter().map(|e| e.blueprint_code.as_str()).collect();
        assert_eq!(codes, ["c", "d", "a", "e", "b"]);
    }

    #[test]
    fn sections_must_be_distinct_valid_and_declared() {
        let navigation = |sections: &[&str], entries| ConfiguredExploreNavigation {
            explore_navigation: entries,
            sections: sections.iter().map(|s| (*s).into()).collect(),
        };
        assert!(
            validate_sections(&navigation(
                &["Sales", "Empty"],
                vec![entry("a", Some("Sales"))]
            ))
            .is_ok()
        );
        assert!(validate_sections(&navigation(&["Sales", "Sales"], vec![])).is_err());
        assert!(validate_sections(&navigation(&[" Sales"], vec![])).is_err());
        assert!(validate_sections(&navigation(&[], vec![entry("a", Some("Sales"))])).is_err());
    }

    #[sqlx::test(migrator = "crate::TEST_MIGRATOR")]
    async fn workspace_lock_serializes_navigation_mutations(pool: sqlx::PgPool) {
        let workspace_id = AttricatRepository::DEFAULT_WORKSPACE_ID;
        let repository = AttricatRepository::new(pool, AttricatRepository::DEFAULT_WORKSPACE_ID);
        let mut first = repository.pool.begin().await.unwrap();
        repository
            .lock_explore_navigation_in_transaction(&mut first, workspace_id)
            .await
            .unwrap();

        let concurrent_repository = repository.clone();
        let mut concurrent = tokio::spawn(async move {
            let mut tx = concurrent_repository.pool.begin().await.unwrap();
            concurrent_repository
                .lock_explore_navigation_in_transaction(&mut tx, workspace_id)
                .await
                .unwrap();
            tx.commit().await.unwrap();
        });
        assert!(
            tokio::time::timeout(Duration::from_millis(50), &mut concurrent)
                .await
                .is_err()
        );
        first.rollback().await.unwrap();
        tokio::time::timeout(Duration::from_secs(2), concurrent)
            .await
            .unwrap()
            .unwrap();
    }
}
