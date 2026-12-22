//! Durable installs of registry packs: what is being installed, in which
//! order, and how far it got. [`crate::solution_pack_installs`] decides what
//! to install and runs it.

use attricat_domain::states::{SolutionPackInstallPackState, SolutionPackInstallState};

use super::*;
use crate::{
    repository::{AuditContext, AuthorizationActor, ErrorCode, Permission},
    task_queue::{TaskInsert, TaskKind},
};

/// Longest diagnostic stored on an install, in characters.
const MAX_INSTALL_DIAGNOSTIC_CHARS: usize = 1024;
/// The partial unique index that allows one active install per workspace.
const ACTIVE_INSTALL_INDEX: &str = "solution_pack_installs_active_key";

/// One pack an install will apply.
#[derive(Clone, Debug)]
pub struct NewSolutionPackInstallPack {
    pub pack_id: String,
    pub name: String,
    pub version: String,
    pub archive_sha256: String,
    pub prefix: String,
}

#[derive(Clone, Debug, Serialize, sqlx::FromRow, schemars::JsonSchema)]
pub struct SolutionPackInstall {
    pub id: Uuid,
    #[sqlx(try_from = "String")]
    pub state: SolutionPackInstallState,
    pub include_sample_data: bool,
    /// An error code of the API contract, when the last attempt failed. While
    /// the install is still running it is the failure being retried.
    pub diagnostic_code: Option<String>,
    pub diagnostic_message: Option<String>,
    pub diagnostic_details: Option<Value>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub started_at: Option<DateTime<Utc>>,
    pub completed_at: Option<DateTime<Utc>>,
    #[sqlx(skip)]
    pub packs: Vec<SolutionPackInstallPack>,
}

#[derive(Clone, Debug, Serialize, schemars::JsonSchema)]
pub struct SolutionPackInstallPack {
    pub position: i32,
    pub pack_id: String,
    pub name: String,
    pub version: String,
    pub prefix: String,
    pub state: SolutionPackInstallPackState,
    pub plan_id: Option<Uuid>,
    pub application_id: Option<Uuid>,
    /// Extensions the plan installs before its steps.
    pub extension_installs: i64,
    pub completed_steps: i64,
    pub total_steps: i64,
    #[serde(skip_serializing)]
    pub archive_sha256: String,
    #[serde(skip_serializing)]
    pub plan_accepted: bool,
}

#[derive(sqlx::FromRow)]
struct InstallPackRow {
    install_id: Uuid,
    position: i32,
    pack_id: String,
    pack_name: String,
    pack_version: String,
    archive_sha256: String,
    prefix: String,
    plan_id: Option<Uuid>,
    plan_accepted: bool,
    application_id: Option<Uuid>,
    application_state: Option<String>,
    extension_installs: i64,
    completed_steps: i64,
    planned_steps: i64,
    total_steps: i64,
}

/// An install a worker is running, and the person it acts for.
pub struct SolutionPackInstallRun {
    pub install: SolutionPackInstall,
    pub audit: AuditContext,
}

const INSTALL_COLUMNS: &str = "id,state,include_sample_data,diagnostic_code,diagnostic_message,diagnostic_details,created_at,updated_at,started_at,completed_at";

/// The audit action of everything an install's worker changes.
const INSTALL_AUDIT_ACTION: &str = "attricat.solution_packs.installs.create_or_apply";

/// Where one pack stands, when work has not passed it. `current` is the pack
/// the install is at: the one being installed, or the one that failed.
fn pack_state(
    install: SolutionPackInstallState,
    application: Option<SolutionPackApplicationState>,
    current: bool,
) -> SolutionPackInstallPackState {
    use SolutionPackInstallPackState::{Completed, Failed, Installing, Pending, Skipped, Undone};
    match application {
        Some(SolutionPackApplicationState::Completed) => return Completed,
        Some(SolutionPackApplicationState::Undone) => return Undone,
        _ => {}
    }
    match install {
        SolutionPackInstallState::Completed => Skipped,
        SolutionPackInstallState::Running if current => Installing,
        SolutionPackInstallState::Failed if current => Failed,
        _ => Pending,
    }
}

impl AttricatRepository {
    /// Saves a reviewed install. Its first pack is already planned; the others
    /// are planned once their prerequisites are applied.
    pub async fn create_solution_pack_install(
        &self,
        packs: &[NewSolutionPackInstallPack],
        first_plan_id: Uuid,
        include_sample_data: bool,
    ) -> Result<SolutionPackInstall, RepositoryError> {
        let workspace_id = self.workspace_id.0;
        let id = Uuid::new_v4();
        let audit = self.audit_context.as_ref();
        let request_id = audit.map_or_else(Uuid::new_v4, |audit| audit.request_id);
        let mut tx = self.pool.begin().await?;
        sqlx::query("INSERT INTO solution_pack_installs (id,workspace_id,actor_user_id,actor_token_id,request_id,correlation_id,state,include_sample_data) VALUES ($1,$2,$3,$4,$5,$6,$7,$8)")
            .bind(id)
            .bind(workspace_id)
            .bind(audit.and_then(|audit| audit.actor_user_id))
            .bind(audit.and_then(|audit| audit.actor_token_id))
            .bind(request_id)
            .bind(audit.map_or(request_id, |audit| audit.correlation_id))
            .bind(SolutionPackInstallState::Review.as_str())
            .bind(include_sample_data)
            .execute(&mut *tx)
            .await?;
        for (position, pack) in packs.iter().enumerate() {
            sqlx::query("INSERT INTO solution_pack_install_packs (install_id,workspace_id,position,pack_id,pack_name,pack_version,archive_sha256,prefix,plan_id) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9)")
                .bind(id)
                .bind(workspace_id)
                .bind(position as i32)
                .bind(&pack.pack_id)
                .bind(&pack.name)
                .bind(&pack.version)
                .bind(&pack.archive_sha256)
                .bind(&pack.prefix)
                .bind((position == 0).then_some(first_plan_id))
                .execute(&mut *tx)
                .await?;
        }
        self.commit_mutation(tx).await?;
        self.get_solution_pack_install(id)
            .await?
            .ok_or(RepositoryError::NotFound("solution-pack install"))
    }

    /// Queues a reviewed install, or a failed one again, for the person in
    /// this request's audit context.
    pub async fn start_solution_pack_install(
        &self,
        install_id: Uuid,
    ) -> Result<SolutionPackInstall, RepositoryError> {
        let workspace_id = self.workspace_id.0;
        let install = self
            .get_solution_pack_install(install_id)
            .await?
            .ok_or(RepositoryError::NotFound("solution-pack install"))?;
        // What an undo removed is installed again by a new install.
        if install
            .packs
            .iter()
            .any(|pack| pack.state == SolutionPackInstallPackState::Undone)
        {
            return Err(RepositoryError::SolutionPackInstallNotStartable);
        }
        if install.state == SolutionPackInstallState::Review {
            self.ensure_first_install_plan_applies(&install).await?;
        }
        let audit = self.audit_context.as_ref();
        let request_id = audit.map_or_else(Uuid::new_v4, |audit| audit.request_id);
        let correlation_id = audit.map_or(request_id, |audit| audit.correlation_id);
        // Only a start that had a plan to look at accepts it.
        let accepts = install.state == SolutionPackInstallState::Review
            || install.diagnostic_code.as_deref()
                == Some(ErrorCode::SolutionPackInstallReviewNeeded.as_str());
        let mut tx = self.pool.begin().await?;
        let attempt = sqlx::query_scalar::<_, i32>(
            "UPDATE solution_pack_installs SET state='queued',attempt=attempt+1,actor_user_id=$3,actor_token_id=$4,request_id=$5,correlation_id=$6,diagnostic_code=NULL,diagnostic_message=NULL,diagnostic_details=NULL,started_at=COALESCE(started_at,clock_timestamp()),updated_at=clock_timestamp() WHERE workspace_id=$1 AND id=$2 AND state IN ('review','failed') RETURNING attempt",
        )
        .bind(workspace_id)
        .bind(install_id)
        .bind(audit.and_then(|audit| audit.actor_user_id))
        .bind(audit.and_then(|audit| audit.actor_token_id))
        .bind(request_id)
        .bind(correlation_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|error| match &error {
            sqlx::Error::Database(database)
                if database.constraint() == Some(ACTIVE_INSTALL_INDEX) =>
            {
                RepositoryError::SolutionPackInstallActive
            }
            _ => error.into(),
        })?
        .ok_or(RepositoryError::SolutionPackInstallNotStartable)?;
        if accepts {
            sqlx::query("UPDATE solution_pack_install_packs SET plan_accepted=TRUE WHERE workspace_id=$1 AND install_id=$2 AND plan_id IS NOT NULL")
                .bind(workspace_id)
                .bind(install_id)
                .execute(&mut *tx)
                .await?;
        }
        self.enqueue_task(
            &mut tx,
            TaskInsert {
                workspace_id,
                kind: TaskKind::SolutionPackInstallV1,
                subject_id: install_id,
                generation: attempt,
                payload: serde_json::json!({"install_id": install_id.to_string()}),
                correlation_id: Some(correlation_id),
                causation_id: None,
            },
        )
        .await?;
        self.commit_mutation(tx).await?;
        self.get_solution_pack_install(install_id)
            .await?
            .ok_or(RepositoryError::NotFound("solution-pack install"))
    }

    /// Refuses an install whose reviewed plan can no longer be applied, while
    /// the person is there to see it.
    async fn ensure_first_install_plan_applies(
        &self,
        install: &SolutionPackInstall,
    ) -> Result<(), RepositoryError> {
        let Some(plan_id) = install.packs.first().and_then(|pack| pack.plan_id) else {
            return Err(RepositoryError::SolutionPackPlanNotReady);
        };
        // Reports an unready or expired plan as its own error.
        self.solution_pack_extension_installs(plan_id).await?;
        Ok(())
    }

    pub async fn get_solution_pack_install(
        &self,
        install_id: Uuid,
    ) -> Result<Option<SolutionPackInstall>, RepositoryError> {
        let install = sqlx::query_as::<_, SolutionPackInstall>(AssertSqlSafe(format!(
            "SELECT {INSTALL_COLUMNS} FROM solution_pack_installs WHERE workspace_id=$1 AND id=$2"
        )))
        .bind(self.workspace_id.0)
        .bind(install_id)
        .fetch_optional(&self.pool)
        .await?;
        let mut installs: Vec<_> = install.into_iter().collect();
        self.load_install_packs(&mut installs).await?;
        Ok(installs.pop())
    }

    /// Started installs, newest first. One that was only reviewed changed
    /// nothing and is left out.
    pub async fn list_solution_pack_installs(
        &self,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<SolutionPackInstall>, RepositoryError> {
        let mut installs = sqlx::query_as::<_, SolutionPackInstall>(AssertSqlSafe(format!(
            "SELECT {INSTALL_COLUMNS} FROM solution_pack_installs WHERE workspace_id=$1 AND state <> 'review' ORDER BY created_at DESC,id DESC LIMIT $2 OFFSET $3"
        )))
        .bind(self.workspace_id.0)
        .bind(limit)
        .bind(offset)
        .fetch_all(&self.pool)
        .await?;
        self.load_install_packs(&mut installs).await?;
        Ok(installs)
    }

    async fn load_install_packs(
        &self,
        installs: &mut [SolutionPackInstall],
    ) -> Result<(), RepositoryError> {
        if installs.is_empty() {
            return Ok(());
        }
        let ids: Vec<Uuid> = installs.iter().map(|install| install.id).collect();
        let rows = sqlx::query_as::<_, InstallPackRow>(
            "SELECT p.install_id,p.position,p.pack_id,p.pack_name,p.pack_version,p.archive_sha256,p.prefix,p.plan_id,p.plan_accepted,a.id AS application_id,a.state AS application_state,\
             (SELECT count(*) FROM solution_pack_plan_extension_releases r WHERE r.workspace_id=p.workspace_id AND r.plan_id=p.plan_id) AS extension_installs,\
             (SELECT count(*) FROM solution_pack_application_steps s WHERE s.workspace_id=p.workspace_id AND s.application_id=a.id AND s.state='completed') AS completed_steps,\
             (SELECT count(*) FROM solution_pack_plan_actions c WHERE c.workspace_id=p.workspace_id AND c.plan_id=p.plan_id AND c.action IN ('create','map','append','satisfied')) AS planned_steps,\
             (SELECT count(*) FROM solution_pack_application_steps s WHERE s.workspace_id=p.workspace_id AND s.application_id=a.id) AS total_steps \
             FROM solution_pack_install_packs p LEFT JOIN solution_pack_applications a ON a.workspace_id=p.workspace_id AND a.plan_id=p.plan_id WHERE p.workspace_id=$1 AND p.install_id=ANY($2) ORDER BY p.install_id,p.position",
        )
        .bind(self.workspace_id.0)
        .bind(&ids)
        .fetch_all(&self.pool)
        .await?;
        for install in installs {
            let rows: Vec<_> = rows
                .iter()
                .filter(|row| row.install_id == install.id)
                .collect();
            // Work is at the last pack with a plan, or at the one after it
            // once that plan is applied.
            let current = rows
                .iter()
                .rposition(|row| row.plan_id.is_some())
                .map_or(0, |planned| {
                    let applied = rows[planned].application_state.as_deref()
                        == Some(SolutionPackApplicationState::Completed.as_str());
                    planned + usize::from(applied)
                });
            for (index, row) in rows.into_iter().enumerate() {
                let application_state = row
                    .application_state
                    .clone()
                    .map(stored_code::<SolutionPackApplicationState>)
                    .transpose()?;
                let state = if index < current
                    && !matches!(
                        application_state,
                        Some(
                            SolutionPackApplicationState::Completed
                                | SolutionPackApplicationState::Undone
                        )
                    ) {
                    SolutionPackInstallPackState::Skipped
                } else {
                    pack_state(install.state, application_state, index == current)
                };
                install.packs.push(SolutionPackInstallPack {
                    position: row.position,
                    pack_id: row.pack_id.clone(),
                    name: row.pack_name.clone(),
                    version: row.pack_version.clone(),
                    prefix: row.prefix.clone(),
                    state,
                    plan_id: row.plan_id,
                    plan_accepted: row.plan_accepted,
                    application_id: row.application_id,
                    extension_installs: row.extension_installs,
                    completed_steps: row.completed_steps,
                    total_steps: if row.application_id.is_some() {
                        row.total_steps
                    } else {
                        row.planned_steps
                    },
                    archive_sha256: row.archive_sha256.clone(),
                });
            }
        }
        Ok(())
    }

    /// Marks a claimed install running. Returns none when there is nothing
    /// left to run.
    pub async fn begin_solution_pack_install(
        &self,
        install_id: Uuid,
    ) -> Result<Option<SolutionPackInstallRun>, RepositoryError> {
        let mut tx = self.pool.begin().await?;
        self.ensure_task_fence(&mut tx).await?;
        let actor = sqlx::query_as::<_, (Option<Uuid>, Option<Uuid>, Uuid, Uuid)>(
            "UPDATE solution_pack_installs SET state='running',updated_at=clock_timestamp() WHERE workspace_id=$1 AND id=$2 AND state IN ('queued','running') RETURNING actor_user_id,actor_token_id,request_id,correlation_id",
        )
        .bind(self.workspace_id.0)
        .bind(install_id)
        .fetch_optional(&mut *tx)
        .await?;
        tx.commit().await?;
        let Some((actor_user_id, actor_token_id, request_id, correlation_id)) = actor else {
            return Ok(None);
        };
        let install = self
            .get_solution_pack_install(install_id)
            .await?
            .ok_or(RepositoryError::NotFound("solution-pack install"))?;
        Ok(Some(SolutionPackInstallRun {
            install,
            audit: AuditContext {
                actor_user_id,
                actor_token_id,
                request_id,
                correlation_id,
                action: INSTALL_AUDIT_ACTION.to_owned(),
                authorization_scope: serde_json::json!({
                    "permission": Permission::SolutionPacksManage,
                }),
                target: serde_json::json!({"type": "solution_pack_install", "id": install_id}),
                metadata: serde_json::json!({}),
                agent: None,
            },
        }))
    }

    /// Checks that the person an install acts for may still manage packs. The
    /// install can outlive their access by a queue delay or a retry.
    pub async fn ensure_install_actor_may_manage(&self) -> Result<(), RepositoryError> {
        let actor = self.audit_context.as_ref().and_then(|audit| {
            audit.actor_user_id.map(|user_id| AuthorizationActor {
                user_id,
                token_id: audit.actor_token_id,
            })
        });
        let allowed = match actor {
            Some(actor) => {
                self.principal_may(
                    actor,
                    self.workspace_id.0,
                    Permission::SolutionPacksManage,
                    None,
                    None,
                )
                .await?
            }
            None => false,
        };
        if allowed {
            Ok(())
        } else {
            Err(RepositoryError::SolutionPackInstallForbidden)
        }
    }

    /// Records the plan an install made for one of its packs, so a retry
    /// applies the same one.
    pub async fn set_solution_pack_install_plan(
        &self,
        install_id: Uuid,
        position: i32,
        plan_id: Uuid,
    ) -> Result<(), RepositoryError> {
        let mut tx = self.pool.begin().await?;
        self.ensure_task_fence(&mut tx).await?;
        sqlx::query("UPDATE solution_pack_install_packs SET plan_id=$4,plan_accepted=FALSE WHERE workspace_id=$1 AND install_id=$2 AND position=$3")
            .bind(self.workspace_id.0)
            .bind(install_id)
            .bind(position)
            .bind(plan_id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }

    pub async fn complete_solution_pack_install(
        &self,
        install_id: Uuid,
    ) -> Result<(), RepositoryError> {
        let mut tx = self.pool.begin().await?;
        sqlx::query("UPDATE solution_pack_installs SET state='completed',completed_at=clock_timestamp(),updated_at=clock_timestamp(),diagnostic_code=NULL,diagnostic_message=NULL,diagnostic_details=NULL WHERE workspace_id=$1 AND id=$2 AND state='running'")
            .bind(self.workspace_id.0)
            .bind(install_id)
            .execute(&mut *tx)
            .await?;
        self.commit_mutation(tx).await
    }

    /// Records why an attempt stopped. A failure that will be retried keeps
    /// the install running; `terminal` ends it.
    pub async fn record_solution_pack_install_failure(
        &self,
        install_id: Uuid,
        error: &RepositoryError,
        terminal: bool,
    ) -> Result<(), RepositoryError> {
        let description = error.describe();
        let mut tx = self.pool.begin().await?;
        self.ensure_task_fence(&mut tx).await?;
        sqlx::query("UPDATE solution_pack_installs SET state=CASE WHEN $3 THEN 'failed' ELSE state END,diagnostic_code=$4,diagnostic_message=$5,diagnostic_details=$6,updated_at=clock_timestamp() WHERE workspace_id=$1 AND id=$2 AND state='running'")
            .bind(self.workspace_id.0)
            .bind(install_id)
            .bind(terminal)
            .bind(description.code.as_str())
            .bind(
                description
                    .message
                    .chars()
                    .take(MAX_INSTALL_DIAGNOSTIC_CHARS)
                    .collect::<String>(),
            )
            .bind(description.details.filter(Value::is_object))
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }

    /// Ends an install whose task ran out of attempts, keeping the last
    /// failure it recorded.
    pub async fn exhaust_solution_pack_install(
        &self,
        install_id: Uuid,
        message: &str,
    ) -> Result<(), RepositoryError> {
        let fallback = RepositoryError::SolutionPackApplicationFailed(message.to_owned());
        let description = fallback.describe();
        sqlx::query("UPDATE solution_pack_installs SET state='failed',diagnostic_code=COALESCE(diagnostic_code,$3),diagnostic_message=COALESCE(diagnostic_message,$4),updated_at=clock_timestamp() WHERE workspace_id=$1 AND id=$2 AND state IN ('queued','running')")
            .bind(self.workspace_id.0)
            .bind(install_id)
            .bind(description.code.as_str())
            .bind(
                description
                    .message
                    .chars()
                    .take(MAX_INSTALL_DIAGNOSTIC_CHARS)
                    .collect::<String>(),
            )
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// The packs applied in this workspace: pack ID, version and application,
    /// newest first.
    pub async fn installed_solution_packs(
        &self,
    ) -> Result<Vec<(String, String, Uuid)>, RepositoryError> {
        Ok(sqlx::query_as(
            "SELECT pack_id,pack_version,id FROM solution_pack_applications WHERE workspace_id=$1 AND state='completed' ORDER BY completed_at DESC,id",
        )
        .bind(self.workspace_id.0)
        .fetch_all(&self.pool)
        .await?)
    }
}
