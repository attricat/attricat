//! Per-workspace switches the deployment operator sets: which extensions a
//! workspace may install, enable and run, whether its agents run, and
//! whether it is a public demo (see [`super::demo_workspaces`]). A workspace
//! the operator never touched behaves like a self-hosted one: no allowlist,
//! agents on, not a demo.
//!
//! The allowlist joins the deployment's [`extension_policy`] and the
//! workspace's emergency gate (`workspaces.extensions_enabled`) at every
//! runtime gate, through [`workspace_admits_installation`]. Taking an
//! extension off the list stops it without touching its installation, grants
//! or data, so putting it back restores it as it was.
//!
//! [`extension_policy`]: crate::extension_policy

use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use super::{
    AttricatRepository, RepositoryError, RepositoryScope,
    demo_workspaces::has_sample_logins,
    generations::{Generation, advance_generation},
    operator_workspaces::operator_metadata,
};

/// The most extension IDs one allowlist may name.
pub const MAX_EXTENSION_ALLOWLIST_ENTRIES: usize = 500;
const CONTROLS_UPDATED_ACTION: &str = "workspace.controls.update";

/// The SQL condition, over an installation `i` joined with its workspace `w`,
/// under which the workspace lets the installation run: its emergency gate is
/// open and its allowlist, when it has one, names the extension. Every runtime
/// gate uses it, so the two workspace switches cannot drift apart.
macro_rules! workspace_admits_installation {
    () => {
        concat!(
            "(w.extensions_enabled AND ",
            $crate::repository::extension_allowlist_admits!(),
            ")"
        )
    };
}
pub(crate) use workspace_admits_installation;

/// The allowlist half of [`workspace_admits_installation`], for a caller that
/// reports the two switches apart.
macro_rules! extension_allowlist_admits {
    () => {
        "(w.extension_allowlist IS NULL OR i.extension_id = ANY(w.extension_allowlist))"
    };
}
pub(crate) use extension_allowlist_admits;

/// The operator's switches for one workspace.
#[derive(
    Clone,
    Debug,
    Default,
    Deserialize,
    Eq,
    PartialEq,
    Serialize,
    sqlx::FromRow,
    schemars::JsonSchema,
)]
pub struct WorkspaceControls {
    /// The extension IDs the workspace may install, enable and run, sorted;
    /// `None` allows every extension the deployment allows.
    pub extension_allowlist: Option<Vec<String>>,
    /// Whether members may use agents and queued agent runs start.
    pub agents_enabled: bool,
    /// A public demo: visitors share its sample accounts, so changes that
    /// could lock them out, send mail or reach beyond the workspace are
    /// refused, and its agent may only read.
    pub demo: bool,
}

impl WorkspaceControls {
    pub fn allows_extension(&self, extension_id: &str) -> bool {
        self.extension_allowlist
            .as_ref()
            .is_none_or(|allowed| allowed.iter().any(|id| id == extension_id))
    }

    /// Checks every ID and returns the controls with the allowlist sorted and
    /// without repeats, as they are stored and reported.
    fn normalized(mut self) -> Result<Self, RepositoryError> {
        if let Some(allowlist) = &mut self.extension_allowlist {
            if allowlist.len() > MAX_EXTENSION_ALLOWLIST_ENTRIES {
                return Err(RepositoryError::InvalidWorkspaceControls(format!(
                    "extension_allowlist may name at most {MAX_EXTENSION_ALLOWLIST_ENTRIES} extensions"
                )));
            }
            for id in allowlist.iter() {
                crate::extensions::valid_id(id, "each extension_allowlist entry").map_err(
                    |error| RepositoryError::InvalidWorkspaceControls(error.to_string()),
                )?;
            }
            allowlist.sort_unstable();
            allowlist.dedup();
        }
        Ok(self)
    }
}

impl<S: RepositoryScope> AttricatRepository<S> {
    /// The controls of a workspace that exists, for the operator.
    pub async fn operator_workspace_controls(
        &self,
        workspace_id: Uuid,
    ) -> Result<Option<WorkspaceControls>, RepositoryError> {
        Ok(sqlx::query_as(
            "SELECT extension_allowlist, agents_enabled, demo FROM workspaces WHERE id = $1 AND deleted_at IS NULL",
        )
        .bind(workspace_id)
        .fetch_optional(&self.pool)
        .await?)
    }

    /// Replaces a workspace's controls and returns them as stored. A change
    /// advances the extensions generation, so cached runtime descriptors and
    /// export destinations follow it at once. Demo cannot be turned off while
    /// the workspace publishes sample sign-ins: their password is public.
    pub async fn set_operator_workspace_controls(
        &self,
        workspace_id: Uuid,
        controls: WorkspaceControls,
    ) -> Result<WorkspaceControls, RepositoryError> {
        let controls = controls.normalized()?;
        let mut tx = self.pool.begin().await?;
        let previous: Option<WorkspaceControls> = sqlx::query_as(
            "SELECT extension_allowlist, agents_enabled, demo FROM workspaces WHERE id = $1 AND deleted_at IS NULL FOR UPDATE",
        )
        .bind(workspace_id)
        .fetch_optional(&mut *tx)
        .await?;
        let previous = previous.ok_or(RepositoryError::NotFound("workspace"))?;
        if previous == controls {
            return Ok(controls);
        }
        if previous.demo && !controls.demo && has_sample_logins(&mut tx, workspace_id).await? {
            return Err(RepositoryError::DemoSampleAccountsExist);
        }
        sqlx::query("UPDATE workspaces SET extension_allowlist = $2, agents_enabled = $3, demo = $4, updated_at = clock_timestamp() WHERE id = $1")
            .bind(workspace_id)
            .bind(&controls.extension_allowlist)
            .bind(controls.agents_enabled)
            .bind(controls.demo)
            .execute(&mut *tx)
            .await?;
        advance_generation(&mut tx, workspace_id, Generation::Extensions).await?;
        self.for_workspace(workspace_id)
            .with_workspace_audit_action(
                CONTROLS_UPDATED_ACTION,
                json!({ "type": "workspace", "id": workspace_id }),
                operator_metadata(json!({
                    "extension_allowlist": controls.extension_allowlist,
                    "agents_enabled": controls.agents_enabled,
                    "demo": controls.demo,
                })),
            )
            .commit_mutation(tx)
            .await?;
        Ok(controls)
    }
}

impl AttricatRepository {
    /// The operator's controls of this repository's workspace.
    pub async fn workspace_controls(&self) -> Result<WorkspaceControls, RepositoryError> {
        self.operator_workspace_controls(self.workspace_id())
            .await?
            .ok_or(RepositoryError::NotFound("workspace"))
    }

    /// Refuses an agent request when the operator turned agents off.
    pub async fn require_agents_enabled(&self) -> Result<(), RepositoryError> {
        if self.workspace_controls().await?.agents_enabled {
            Ok(())
        } else {
            Err(RepositoryError::AgentsDisabled)
        }
    }

    /// Refuses an extension the workspace's allowlist leaves out, before an
    /// installer stages its artifacts. Lifecycle transactions check again
    /// with [`Self::require_extension_allowed_on`].
    pub async fn require_extension_allowed(
        &self,
        extension_id: &str,
    ) -> Result<(), RepositoryError> {
        if self
            .workspace_controls()
            .await?
            .allows_extension(extension_id)
        {
            Ok(())
        } else {
            Err(RepositoryError::ExtensionNotAllowed(
                extension_id.to_owned(),
            ))
        }
    }

    /// [`Self::require_extension_allowed`] in a lifecycle transaction. It
    /// key-share-locks the workspace row, so the operator's `FOR UPDATE`
    /// waits and the allowlist cannot change before the install, upgrade or
    /// enable commits. A key share does not block the lifecycle's own update
    /// of the row's extensions generation, so concurrent lifecycle changes do
    /// not deadlock on it.
    pub(crate) async fn require_extension_allowed_on(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        extension_id: &str,
    ) -> Result<(), RepositoryError> {
        let allowlist: Option<Vec<String>> = sqlx::query_scalar(
            "SELECT extension_allowlist FROM workspaces WHERE id = $1 FOR KEY SHARE",
        )
        .bind(self.workspace_id())
        .fetch_one(&mut **tx)
        .await?;
        let controls = WorkspaceControls {
            extension_allowlist: allowlist,
            ..WorkspaceControls::default()
        };
        if controls.allows_extension(extension_id) {
            Ok(())
        } else {
            Err(RepositoryError::ExtensionNotAllowed(
                extension_id.to_owned(),
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{MAX_EXTENSION_ALLOWLIST_ENTRIES, WorkspaceControls};

    fn allowlist(ids: &[&str]) -> WorkspaceControls {
        WorkspaceControls {
            extension_allowlist: Some(ids.iter().map(|id| (*id).to_owned()).collect()),
            agents_enabled: true,
            demo: false,
        }
    }

    #[test]
    fn no_allowlist_allows_every_extension() {
        assert!(WorkspaceControls::default().allows_extension("acme.anything"));
    }

    #[test]
    fn an_allowlist_allows_only_the_extensions_it_names() {
        let controls = allowlist(&["acme.one"]);
        assert!(controls.allows_extension("acme.one"));
        assert!(!controls.allows_extension("acme.two"));
        assert!(!allowlist(&[]).allows_extension("acme.one"));
    }

    #[test]
    fn allowlists_are_sorted_without_repeats_and_checked() {
        let normalized = allowlist(&["b.two", "a.one", "b.two"])
            .normalized()
            .unwrap();
        assert_eq!(
            normalized.extension_allowlist,
            Some(vec!["a.one".to_owned(), "b.two".to_owned()])
        );
        assert!(allowlist(&["not an id"]).normalized().is_err());
        assert!(allowlist(&[""]).normalized().is_err());
        let too_many: Vec<String> = (0..=MAX_EXTENSION_ALLOWLIST_ENTRIES)
            .map(|index| format!("acme.e{index}"))
            .collect();
        let too_many: Vec<&str> = too_many.iter().map(String::as_str).collect();
        assert!(allowlist(&too_many).normalized().is_err());
    }
}
