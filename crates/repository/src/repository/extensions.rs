use sqlx::AssertSqlSafe;
use std::{
    collections::{BTreeSet, HashMap, HashSet},
    sync::Arc,
};

use attricat_cache::{CacheKey, Policy};
use chrono::{DateTime, Utc};
use semver::{Version, VersionReq};
use serde_json::{Value, json};
use sqlx::{FromRow, Postgres, Transaction};
use uuid::Uuid;

use crate::{
    extension_installer::{dev_artifact_key, installed_artifact_key},
    extension_policy,
    extensions::{
        ActionCondition, ActionConfirmation, ActionInvocation, CellDeclaration,
        ContributionPlacement, ContributionTranslation, ContributionView, EditorDeclaration,
        FORM_ASSIST_CAPABILITY, HostPermission, InteractiveScope, Manifest,
        RECORD_FIELD_NOTES_CAPABILITY, RenderingMode, SUPPORTED_HOST_API, UiContributionKind,
        UiOutlet, valid_contribution_key,
    },
};

use super::generations::{Generation, advance_generation};
use super::{AttricatRepository, RepositoryError};

/// The most lifecycle records one page returns.
const MAX_LIFECYCLE_PAGE: i64 = 200;
/// `extension_grants.grant_kind` values.
pub const GRANT_KIND_CAPABILITY: &str = "capability";
pub const GRANT_KIND_HOST_PERMISSION: &str = "host_permission";
const GRANT_KIND_EVENT_PUBLISH: &str = "event_publish";
const GRANT_KIND_EVENT_SUBSCRIBE: &str = "event_subscribe";
/// Longest diagnostic code a quarantine records, in bytes.
const MAX_QUARANTINE_DIAGNOSTIC_CODE_BYTES: usize = 128;
/// Longest lifecycle `source` description, in bytes.
const MAX_EXTENSION_SOURCE_BYTES: usize = 512;
/// The only `version` of the workspace extension layout settings document.
const WORKSPACE_EXTENSION_LAYOUT_VERSION: u64 = 1;
/// Where the workspace extension layout is stored in `workspaces.settings`.
pub(super) const EXTENSION_LAYOUT_SETTING: &str = "extension_layout";

/// The layout used when a workspace has not configured one.
pub(crate) fn empty_workspace_extension_layout() -> Value {
    json!({"version": WORKSPACE_EXTENSION_LAYOUT_VERSION, "outlets": {}})
}

fn event_contract_grant_id(provider: &str, contract: &str) -> String {
    format!("{provider}:{contract}")
}

/// The grants that still mean the same in `next`: what it declares, and host
/// permissions only while their rule is unchanged, because a rule's ID says
/// nothing about where it may send data.
fn grants_surviving_upgrade(
    prior: &Manifest,
    next: &Manifest,
    grants: Vec<(String, String)>,
) -> Vec<(String, String)> {
    let rules = |manifest: &'_ Manifest| {
        manifest
            .host_permissions
            .iter()
            .chain(&manifest.optional_host_permissions)
            .map(|rule| (rule.id.clone(), serde_json::to_value(rule).ok()))
            .collect::<HashMap<_, _>>()
    };
    let (prior_rules, next_rules) = (rules(prior), rules(next));
    grants
        .into_iter()
        .filter(|(kind, id)| match kind.as_str() {
            GRANT_KIND_CAPABILITY => next
                .permissions
                .iter()
                .chain(&next.optional_permissions)
                .any(|item| item == id),
            GRANT_KIND_HOST_PERMISSION => {
                next_rules.contains_key(id) && next_rules.get(id) == prior_rules.get(id)
            }
            GRANT_KIND_EVENT_PUBLISH => next
                .event_contracts
                .exports
                .iter()
                .any(|item| &item.id == id),
            GRANT_KIND_EVENT_SUBSCRIBE => next
                .event_contracts
                .consumes
                .iter()
                .any(|item| &event_contract_grant_id(&item.provider, &item.contract) == id),
            _ => false,
        })
        .collect()
}

/// Whether a release relies on the same other extensions as `prior`, so what
/// enabled `prior` still holds for it.
fn same_extension_requirements(prior: &Manifest, next: &Manifest) -> bool {
    let requirements = |manifest: &'_ Manifest| {
        (
            serde_json::to_value(&manifest.dependencies).ok(),
            serde_json::to_value(&manifest.event_contracts.consumes).ok(),
        )
    };
    requirements(prior) == requirements(next)
}

/// Every `(grant_kind, grant_id)` a release needs before it can be enabled.
/// Optional permissions are excluded.
pub fn required_extension_grants(manifest: &Manifest) -> Vec<(&'static str, String)> {
    manifest
        .permissions
        .iter()
        .map(|id| (GRANT_KIND_CAPABILITY, id.clone()))
        .chain(
            manifest
                .host_permissions
                .iter()
                .map(|permission| (GRANT_KIND_HOST_PERMISSION, permission.id.clone())),
        )
        .chain(
            manifest
                .event_contracts
                .exports
                .iter()
                .map(|contract| (GRANT_KIND_EVENT_PUBLISH, contract.id.clone())),
        )
        .chain(manifest.event_contracts.consumes.iter().map(|contract| {
            (
                GRANT_KIND_EVENT_SUBSCRIBE,
                event_contract_grant_id(&contract.provider, &contract.contract),
            )
        }))
        .collect()
}

/// Digest recorded as `installed_extension_releases.manifest_sha256`.
pub fn extension_manifest_sha256(manifest: &Manifest) -> Result<String, RepositoryError> {
    attricat_domain::canonical_json::canonical_json_sha256(manifest)
        .map_err(|error| RepositoryError::InvalidExtension(error.to_string()))
}

/// A stored layout without placements in outlets the host no longer has, so
/// removing an outlet does not leave the layout unreadable or unsaveable.
pub(crate) fn without_removed_outlets(mut layout: Value) -> Value {
    if let Some(outlets) = layout.get_mut("outlets").and_then(Value::as_object_mut) {
        // Blueprint views place record and Explorer contributions, so the
        // workspace layout no longer keeps entries for those outlets.
        outlets.retain(|outlet, _| {
            serde_json::from_value::<UiOutlet>(Value::String(outlet.clone()))
                .is_ok_and(|outlet| outlet.blueprint_view().is_none())
        });
    }
    layout
}

/// Configuration is data only: outlet names and stable contribution keys. It
/// deliberately cannot contain selectors, component names, or placement rules.
pub(crate) fn validate_workspace_extension_layout(layout: &Value) -> Result<(), RepositoryError> {
    let object = layout.as_object().ok_or(RepositoryError::InvalidCode)?;
    if object.len() != 2
        || object.get("version").and_then(Value::as_u64) != Some(WORKSPACE_EXTENSION_LAYOUT_VERSION)
        || !object.get("outlets").is_some_and(Value::is_object)
    {
        return Err(RepositoryError::InvalidCode);
    }
    let mut assigned_keys = HashSet::new();
    for (outlet, value) in object["outlets"].as_object().expect("validated object") {
        if serde_json::from_value::<UiOutlet>(Value::String(outlet.clone()))
            .map_or(true, |outlet| outlet.blueprint_view().is_some())
        {
            return Err(RepositoryError::InvalidCode);
        }
        let item = value.as_object().ok_or(RepositoryError::InvalidCode)?;
        let navigation = outlet == "navigation";
        if item
            .keys()
            .any(|key| key != "order" && key != "hidden" && (key != "promoted" || !navigation))
        {
            return Err(RepositoryError::InvalidCode);
        }
        let expected = if navigation {
            ["order", "hidden", "promoted"].as_slice()
        } else {
            ["order", "hidden"].as_slice()
        };
        let ordered: HashSet<_> = item
            .get("order")
            .and_then(Value::as_array)
            .ok_or(RepositoryError::InvalidCode)?
            .iter()
            .filter_map(Value::as_str)
            .collect();
        let hidden: HashSet<_> = item
            .get("hidden")
            .and_then(Value::as_array)
            .ok_or(RepositoryError::InvalidCode)?
            .iter()
            .filter_map(Value::as_str)
            .collect();
        if navigation
            && item
                .get("promoted")
                .and_then(Value::as_array)
                .ok_or(RepositoryError::InvalidCode)?
                .iter()
                .any(|entry| entry.as_str().is_none_or(|entry| !ordered.contains(entry)))
        {
            return Err(RepositoryError::InvalidCode);
        }
        if !ordered.is_disjoint(&hidden)
            || ordered
                .iter()
                .chain(&hidden)
                .any(|entry| !assigned_keys.insert(*entry))
        {
            return Err(RepositoryError::InvalidCode);
        }
        let mut classified = HashSet::new();
        for key in expected {
            let entries = item
                .get(*key)
                .and_then(Value::as_array)
                .ok_or(RepositoryError::InvalidCode)?;
            let mut seen = HashSet::new();
            if entries.iter().any(|entry| {
                let Some(entry) = entry.as_str() else {
                    return true;
                };
                !valid_contribution_key(entry) || !seen.insert(entry)
            }) {
                return Err(RepositoryError::InvalidCode);
            }
            if *key != "order"
                && entries.iter().filter_map(Value::as_str).any(|entry| {
                    !classified.insert(entry)
                        || (*key == "promoted"
                            && item
                                .get("hidden")
                                .and_then(Value::as_array)
                                .is_some_and(|hidden| {
                                    hidden
                                        .iter()
                                        .any(|candidate| candidate.as_str() == Some(entry))
                                }))
                })
            {
                return Err(RepositoryError::InvalidCode);
            }
        }
    }
    Ok(())
}

/// A retry request or kept webhook payload reaches only the extension it names.
fn addressed_to(extension_id: &str, event: &crate::domain_events::DomainEvent) -> bool {
    !ADDRESSED_EVENT_TYPES.contains(&event.event_type.as_str())
        || event.payload.get("extension_id").and_then(Value::as_str) == Some(extension_id)
}

/// Core events that concern one extension, named by their payload's
/// `extension_id`: no other extension receives them.
const ADDRESSED_EVENT_TYPES: &[&str] = &[
    crate::domain_events::EXPORT_RETRY_REQUESTED_V1,
    crate::domain_events::WEBHOOK_RECEIVED_V1,
];

/// Core Attricat events retain existing subscription semantics. Extension-owned
/// events additionally require a matching declared provider contract.
fn event_contract_subscription_allowed(
    manifest: &Manifest,
    event: &crate::domain_events::DomainEvent,
) -> bool {
    let Some(provider) = event.source_name.strip_prefix("extension:") else {
        return true;
    };
    let Some(contract) = event
        .metadata
        .get("event_contract")
        .and_then(|value| value.as_str())
    else {
        return false;
    };
    manifest
        .event_contracts
        .consumes
        .iter()
        .any(|item| item.provider == provider && item.contract == contract)
}

pub use attricat_domain::states::ExtensionState;

mod artifacts;
mod contributions;
mod lifecycle;
mod runtime;

#[derive(Clone, Debug, FromRow)]
pub struct ExtensionInstallation {
    pub id: Uuid,
    pub workspace_id: Uuid,
    pub extension_id: String,
    pub installed_release_id: Uuid,
    #[sqlx(try_from = "String")]
    pub state: ExtensionState,
    pub configuration: Value,
    pub configuration_version: Option<i32>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Clone, Debug, FromRow)]
pub struct ExtensionLifecycleRecord {
    pub id: Uuid,
    pub workspace_id: Uuid,
    pub installation_id: Option<Uuid>,
    pub extension_id: String,
    pub installed_release_id: Option<Uuid>,
    pub operation: String,
    pub prior_state: Option<String>,
    pub new_state: Option<String>,
    pub outcome: String,
    pub actor_user_id: Option<Uuid>,
    pub actor_display_name: Option<String>,
    pub actor_email: Option<String>,
    pub actor_token_id: Option<Uuid>,
    pub source: Option<String>,
    pub diagnostics: Value,
    pub created_at: DateTime<Utc>,
}

/// Management-safe view of an installed release. The immutable manifest is
/// included so callers can show requested permissions before changing grants.
#[derive(Clone, Debug, FromRow)]
pub struct InstalledExtension {
    pub id: Uuid,
    pub extension_id: String,
    pub installed_release_id: Uuid,
    #[sqlx(try_from = "String")]
    pub state: ExtensionState,
    pub configuration: Value,
    pub configuration_version: Option<i32>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub version: String,
    pub manifest: Value,
    pub manifest_sha256: String,
    pub source: String,
}

#[derive(Clone, Debug, FromRow, serde::Serialize, schemars::JsonSchema)]
pub struct ExtensionGrant {
    pub grant_kind: String,
    pub grant_id: String,
    /// The `host:port` approved with a private or configured host
    /// permission.
    pub destination: Option<String>,
    pub granted_at: DateTime<Utc>,
}

/// An export destination of an enabled extension, as the export status
/// surfaces name it.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
pub struct ExportDestinationDescriptor {
    pub extension_id: String,
    pub extension_name: String,
    pub export_id: String,
    pub title: String,
    pub connection_kind: Option<String>,
    /// Whether the destination previews a record's payload.
    pub preview: bool,
    pub resync_operation: Option<String>,
    pub reconcile_operation: Option<String>,
}

/// Immutable snapshot plus invocation-time state used by the WASM runtime.
/// It deliberately contains grants, never secret values.
#[derive(Clone, Debug)]
pub struct ExtensionRuntimeInstallation {
    pub extension_id: String,
    pub installed_release_id: Uuid,
    pub configuration: Value,
    pub manifest: Arc<Manifest>,
    pub capability_grants: HashSet<String>,
    pub host_permission_grants: HashSet<String>,
    /// The `host:port` approved with each private or configured host
    /// permission grant.
    pub host_permission_destinations: HashMap<String, String>,
    /// The development build of the server component that replaces the
    /// release's own, when `acli extension dev` stored one.
    pub dev_server_revision: Option<String>,
}

impl ExtensionRuntimeInstallation {
    /// The host permission `id` when it is granted and, for a rule that
    /// needs an approved destination, the approval still names the
    /// destination the rule and configuration resolve to now.
    pub fn granted_host_permission(&self, id: &str) -> Option<&HostPermission> {
        self.manifest
            .host_permission(id)
            .filter(|rule| self.host_permission_grants.contains(&rule.id))
            .filter(|rule| {
                destination_approved(
                    rule,
                    &self.configuration,
                    self.host_permission_destinations
                        .get(&rule.id)
                        .map(String::as_str),
                )
            })
    }
}

/// Whether `approved` covers `rule` under `configuration`: always for a rule
/// that needs no approval, otherwise only while it names the destination
/// the rule resolves to now. A changed configured host needs approval again.
pub fn destination_approved(
    rule: &HostPermission,
    configuration: &Value,
    approved: Option<&str>,
) -> bool {
    if !rule.needs_approval() {
        return true;
    }
    rule.destination(configuration)
        .ok()
        .flatten()
        .is_some_and(|destination| approved == Some(destination.as_str()))
}

/// What the host knows of a record when it judges an action's `when`.
#[derive(Clone, Debug, FromRow)]
pub struct RecordActionTarget {
    pub record_id: Uuid,
    pub blueprint_id: Uuid,
    pub blueprint_version: i64,
    pub system_tags: Vec<String>,
}

/// Client-safe descriptor for an enabled contribution. It deliberately omits
/// source identity, grants, server components, and secrets.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct ClientExtensionContribution {
    /// Stable identity used by host-owned layout configuration. Release IDs are
    /// intentionally excluded so a configured placement survives upgrades.
    pub contribution_key: String,
    /// The host-computed position after workspace layout and stable tie-breaking.
    pub display_order: u32,
    /// Navigation placement is host-owned; extensions are grouped unless an
    /// administrator explicitly promotes their stable contribution key.
    pub navigation_group: Option<String>,
    pub extension_id: String,
    pub extension_name: String,
    pub installed_release_id: Uuid,
    pub configuration: Value,
    pub capabilities: Vec<String>,
    pub id: String,
    pub version: u32,
    pub kind: UiContributionKind,
    pub outlet: Option<UiOutlet>,
    /// The blueprint view whose `extensions` list places the contribution.
    pub view: Option<ContributionView>,
    pub route: Option<String>,
    pub title: Option<String>,
    /// What a host-rendered action invokes.
    pub invoke: Option<ActionInvocation>,
    pub when: Option<ActionCondition>,
    pub confirm: Option<ActionConfirmation>,
    pub accepts: Vec<String>,
    /// Where an Explorer action appears without a view listing it.
    pub placement: Option<ContributionPlacement>,
    /// The scope of the operation an action starts.
    pub operation_scope: Option<InteractiveScope>,
    pub icon: Option<String>,
    pub translations: std::collections::BTreeMap<String, ContributionTranslation>,
    /// How the host draws a `cell` contribution.
    pub cell: Option<CellDeclaration>,
    /// The value types and props of an `editor` contribution.
    pub editor: Option<EditorDeclaration>,
    /// Who draws the contribution's code; `None` when the host draws it alone.
    pub rendering: Option<RenderingMode>,
    /// The UI kit version the host draws a native contribution with.
    pub ui_kit: Option<String>,
    /// The development build that replaces the release's native artifact.
    pub dev_revision: Option<String>,
    pub artifact_key: Option<String>,
}

/// The contributions a blueprint revision's `detail` and `table` views list
/// under `extensions`, in order.
pub(crate) struct ViewPlacements {
    detail: Vec<String>,
    table: Vec<String>,
}

impl ViewPlacements {
    pub(crate) fn of(views: &Value) -> Self {
        Self {
            detail: super::blueprints::view_extensions(views, ContributionView::Detail),
            table: super::blueprints::view_extensions(views, ContributionView::Table),
        }
    }

    /// Where `view` lists the contribution, when it declares that view.
    pub(crate) fn position(
        &self,
        contribution: &ClientExtensionContribution,
        view: ContributionView,
    ) -> Option<usize> {
        placement_position(
            match view {
                ContributionView::Detail => &self.detail,
                ContributionView::Table => &self.table,
            },
            &contribution.extension_id,
            &contribution.id,
            contribution.view,
            view,
        )
    }
}

/// Where `entries` place a contribution of `view`: a contribution must
/// declare the view it is listed in.
pub(crate) fn placement_position(
    entries: &[String],
    extension_id: &str,
    contribution_id: &str,
    declared: Option<ContributionView>,
    view: ContributionView,
) -> Option<usize> {
    if declared != Some(view) {
        return None;
    }
    entries.iter().position(|entry| {
        attricat_blueprint::view_extension_key(entry) == Some((extension_id, contribution_id))
    })
}

/// An enabled installation with its capability grants and any development
/// build of its native artifact.
#[derive(FromRow)]
struct ClientInstallationRow {
    extension_id: String,
    installed_release_id: Uuid,
    configuration: Value,
    capabilities: Vec<String>,
    dev_revision: Option<String>,
}

#[derive(FromRow)]
struct RuntimeInstallationRow {
    extension_id: String,
    installed_release_id: Uuid,
    configuration: Value,
    grant_kinds: Vec<String>,
    grant_ids: Vec<String>,
    grant_destinations: Vec<Option<String>>,
    dev_server_revision: Option<String>,
}

impl AttricatRepository {
    /// Changes only the workspace emergency gate; installations and grants are
    /// deliberately untouched so recovery is explicit and reversible.
    pub async fn set_workspace_extensions_enabled(
        &self,
        enabled: bool,
    ) -> Result<(), RepositoryError> {
        let mut transaction = self.pool.begin().await?;
        sqlx::query("UPDATE workspaces SET extensions_enabled = $2, extensions_generation = extensions_generation + 1, updated_at = clock_timestamp() WHERE id = $1")
            .bind(self.workspace_id())
            .bind(enabled)
            .execute(&mut *transaction)
            .await?;
        self.with_workspace_audit_action(
            "workspace.extensions_mode.set",
            json!({"type": "workspace", "id": self.workspace_id()}),
            json!({"extensions_enabled": enabled}),
        )
        .write_audit_event(&mut transaction)
        .await?;
        transaction.commit().await?;
        Ok(())
    }

    pub async fn installed_extensions(&self) -> Result<Vec<InstalledExtension>, RepositoryError> {
        Ok(sqlx::query_as("SELECT i.id, i.extension_id, i.installed_release_id, i.state, i.configuration, i.configuration_version, i.created_at, i.updated_at, r.version, r.manifest, r.manifest_sha256, r.source FROM extension_installations i JOIN installed_extension_releases r ON r.id = i.installed_release_id WHERE i.workspace_id = $1 ORDER BY i.extension_id")
            .bind(self.workspace_id()).fetch_all(&self.pool).await?)
    }

    pub async fn installed_extension(
        &self,
        extension_id: &str,
    ) -> Result<InstalledExtension, RepositoryError> {
        sqlx::query_as("SELECT i.id, i.extension_id, i.installed_release_id, i.state, i.configuration, i.configuration_version, i.created_at, i.updated_at, r.version, r.manifest, r.manifest_sha256, r.source FROM extension_installations i JOIN installed_extension_releases r ON r.id = i.installed_release_id WHERE i.workspace_id = $1 AND i.extension_id = $2")
            .bind(self.workspace_id()).bind(extension_id).fetch_optional(&self.pool).await?
            .ok_or(RepositoryError::NotFound("extension installation"))
    }

    pub async fn extension_grants(
        &self,
        extension_id: &str,
    ) -> Result<Vec<ExtensionGrant>, RepositoryError> {
        let installation = self.installed_extension(extension_id).await?;
        Ok(sqlx::query_as("SELECT grant_kind, grant_id, destination, granted_at FROM extension_grants WHERE installation_id = $1 ORDER BY grant_kind, grant_id")
            .bind(installation.id).fetch_all(&self.pool).await?)
    }
}

#[cfg(test)]
mod layout_tests {
    use super::*;

    #[test]
    fn view_extension_entries_take_ids_as_long_as_the_manifest_allows() {
        assert_eq!(
            attricat_blueprint::MAX_VIEW_EXTENSION_ID_BYTES,
            crate::extensions::MAX_EXTENSION_IDENTIFIER_BYTES
        );
    }

    #[test]
    fn stored_layouts_drop_placements_in_removed_outlets() {
        // Removed outlets, and outlets that blueprint views now place.
        let layout = without_removed_outlets(json!({
            "version": 1,
            "outlets": {
                "record_preview_panel": {"order": ["acme.x:panel"], "hidden": []},
                "record_tab": {"order": ["acme.x:tab"], "hidden": []},
                "blueprint_panel": {"order": ["acme.x:summary"], "hidden": []},
            },
        }));
        assert_eq!(
            layout["outlets"],
            json!({"blueprint_panel": {"order": ["acme.x:summary"], "hidden": []}})
        );
        assert!(validate_workspace_extension_layout(&layout).is_ok());
    }
}
