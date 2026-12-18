//! What the deployment operator needs to install a pack into a workspace it
//! provisions: one install decision at a time per workspace, the application
//! that already occupies the workspace, and starting an application whose
//! steps run later.

use super::*;
use crate::repository::operator_workspaces::operator_metadata;

/// The audit action of every write an operator install makes.
const OPERATOR_INSTALL_ACTION: &str = "solution_pack.operator_install";

/// Namespace of the advisory lock that serializes operator installs.
const OPERATOR_INSTALL_LOCK: &str = "solution-pack-operator-install";

/// Application states that no longer hold a workspace: a new install may
/// start after them.
const RELEASED_APPLICATION_STATES: [SolutionPackApplicationState; 3] = [
    SolutionPackApplicationState::Abandoned,
    SolutionPackApplicationState::Invalid,
    SolutionPackApplicationState::Undone,
];

/// Held while an operator install decides what to do and starts its
/// application. Dropping it, also when a request is cancelled, releases it.
pub struct SolutionPackInstallLock(Transaction<'static, Postgres>);

impl SolutionPackInstallLock {
    pub async fn release(self) -> Result<(), RepositoryError> {
        self.0.commit().await?;
        Ok(())
    }
}

/// The newest application of a workspace that is not abandoned, invalid or
/// undone, whoever started it.
#[derive(Clone, Debug, sqlx::FromRow)]
pub struct CurrentSolutionPackApplication {
    pub id: Uuid,
    pub plan_id: Uuid,
    pub pack_id: String,
    #[sqlx(try_from = "String")]
    pub state: SolutionPackApplicationState,
    pub sample_data_selected: bool,
}

impl AttricatRepository {
    /// A copy whose writes the audit log attributes to the deployment
    /// operator installing this pack: no actor user, `metadata.actor` is
    /// `operator`.
    pub fn as_operator_solution_pack_install(&self, pack_id: &str, pack_version: &str) -> Self {
        self.with_workspace_audit_action(
            OPERATOR_INSTALL_ACTION,
            serde_json::json!({ "type": "workspace", "id": self.workspace_id.0 }),
            operator_metadata(serde_json::json!({
                "pack_id": pack_id,
                "pack_version": pack_version,
            })),
        )
    }

    /// Waits until no other operator install of this workspace is deciding,
    /// on any API instance.
    pub async fn lock_operator_solution_pack_installs(
        &self,
    ) -> Result<SolutionPackInstallLock, RepositoryError> {
        let mut tx = self.pool.begin().await?;
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
            .bind(format!("{OPERATOR_INSTALL_LOCK}:{}", self.workspace_id.0))
            .execute(&mut *tx)
            .await?;
        Ok(SolutionPackInstallLock(tx))
    }

    /// The workspace's newest application that is not abandoned, invalid or
    /// undone, if any.
    pub async fn current_solution_pack_application(
        &self,
    ) -> Result<Option<CurrentSolutionPackApplication>, RepositoryError> {
        let released = RELEASED_APPLICATION_STATES.map(SolutionPackApplicationState::as_str);
        Ok(sqlx::query_as::<_, CurrentSolutionPackApplication>(
            "SELECT a.id, a.plan_id, a.pack_id, a.state, p.sample_data_selected FROM solution_pack_applications a JOIN solution_pack_plans p ON p.workspace_id = a.workspace_id AND p.id = a.plan_id WHERE a.workspace_id = $1 AND a.state <> ALL($2) ORDER BY a.started_at DESC, a.id DESC LIMIT 1",
        )
        .bind(self.workspace_id.0)
        .bind(&released[..])
        .fetch_optional(&self.pool)
        .await?)
    }

    /// Creates the application of a ready plan, or finds the one that
    /// exists, without applying any step: [`Self::apply_solution_pack_plan`]
    /// applies them, also later or elsewhere. Extensions the plan installs
    /// must be installed first.
    pub async fn start_solution_pack_application(
        &self,
        plan_id: Uuid,
    ) -> Result<Uuid, RepositoryError> {
        self.prepare_solution_pack_application(plan_id).await
    }
}
