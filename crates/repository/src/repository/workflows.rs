use super::*;
use crate::model::{CreateWorkflow, Workflow};
use crate::persistence_rows::{Db, IntoDomain};
use attricat_domain::states::RevisionStatus;
use chrono::Utc;
use sqlx::AssertSqlSafe;
use uuid::Uuid;

const WORKFLOW_FIELDS: &str = "w.id, w.code, w.name, w.version, w.status, w.definition, w.definition_hash, w.compiled_plan, w.published_at, w.created_at, l.enabled_version, (w.compiled_plan @> '{\"triggers\":[{\"type\":\"manual\"}]}'::jsonb) AS manual_enabled";

impl AttricatRepository {
    pub async fn list_workflows(&self) -> Result<Vec<Workflow>, RepositoryError> {
        let q = format!(
            "SELECT {WORKFLOW_FIELDS} FROM workflows w LEFT JOIN workflow_lifecycles l ON l.workflow_id=w.id WHERE w.workspace_id=$1 ORDER BY w.created_at DESC, w.version DESC"
        );
        Ok(sqlx::query_as::<_, Db<Workflow>>(AssertSqlSafe(q.as_str()))
            .bind(self.workspace_id.0)
            .fetch_all(&self.pool)
            .await?
            .into_domain())
    }
    pub async fn list_workflow_revisions(
        &self,
        id: Uuid,
    ) -> Result<Vec<Workflow>, RepositoryError> {
        let q = format!(
            "SELECT {WORKFLOW_FIELDS} FROM workflows w LEFT JOIN workflow_lifecycles l ON l.workflow_id=w.id WHERE w.id=$1 AND w.workspace_id=$2 ORDER BY w.version DESC"
        );
        Ok(sqlx::query_as::<_, Db<Workflow>>(AssertSqlSafe(q.as_str()))
            .bind(id)
            .bind(self.workspace_id.0)
            .fetch_all(&self.pool)
            .await?
            .into_domain())
    }
    pub async fn get_workflow_revision(
        &self,
        id: Uuid,
        version: i64,
    ) -> Result<Option<Workflow>, RepositoryError> {
        let q = format!(
            "SELECT {WORKFLOW_FIELDS} FROM workflows w LEFT JOIN workflow_lifecycles l ON l.workflow_id=w.id WHERE w.id=$1 AND w.version=$2 AND w.workspace_id=$3"
        );
        Ok(sqlx::query_as::<_, Db<Workflow>>(AssertSqlSafe(q.as_str()))
            .bind(id)
            .bind(version)
            .bind(self.workspace_id.0)
            .fetch_optional(&self.pool)
            .await?
            .into_domain())
    }
    pub async fn get_workflow(&self, id: Uuid) -> Result<Option<Workflow>, RepositoryError> {
        let q = format!(
            "SELECT {WORKFLOW_FIELDS} FROM workflows w LEFT JOIN workflow_lifecycles l ON l.workflow_id=w.id WHERE w.id=$1 AND w.workspace_id=$2 ORDER BY w.version DESC LIMIT 1"
        );
        Ok(sqlx::query_as::<_, Db<Workflow>>(AssertSqlSafe(q.as_str()))
            .bind(id)
            .bind(self.workspace_id.0)
            .fetch_optional(&self.pool)
            .await?
            .into_domain())
    }
    /// Runs every check a save runs, for the editor's live diagnostics,
    /// without saving anything.
    pub async fn validate_workflow(
        &self,
        input: &CreateWorkflow,
    ) -> Result<attricat_workflow::CompiledWorkflow, RepositoryError> {
        let compiled = attricat_workflow::compile(&input.definition)
            .map_err(|e| RepositoryError::InvalidWorkflowDefinition(e.to_string()))?;
        let mut conn = self.pool.acquire().await?;
        check_trigger_scope(&mut conn, self.workspace_id.0, &compiled).await?;
        Ok(compiled)
    }
    pub async fn create_workflow(
        &self,
        input: CreateWorkflow,
    ) -> Result<Workflow, RepositoryError> {
        let mut tx = self.pool.begin().await?;
        let id = self
            .create_workflow_in_transaction(&mut tx, Uuid::new_v4(), input)
            .await?;
        self.commit_mutation(tx).await?;
        self.get_workflow_revision(id, 1)
            .await?
            .ok_or(RepositoryError::NotFound("workflow"))
    }
    /// Shared mutation seam for callers that create a workflow with a chosen
    /// id as part of a larger transaction, such as seed application.
    pub(super) async fn create_workflow_in_transaction(
        &self,
        tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
        id: Uuid,
        input: CreateWorkflow,
    ) -> Result<Uuid, RepositoryError> {
        let compiled = attricat_workflow::compile(&input.definition)
            .map_err(|e| RepositoryError::InvalidWorkflowDefinition(e.to_string()))?;
        let ws = self.workspace_id.0;
        check_trigger_scope(tx, ws, &compiled).await?;
        // A versioned primary key cannot express a unique workflow family code.
        // Serialize first revisions by workspace and code, as blueprint creation does.
        lock_workflow_code(tx, ws, &compiled.code).await?;
        let exists: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM workflows WHERE workspace_id=$1 AND code=$2)",
        )
        .bind(ws)
        .bind(&compiled.code)
        .fetch_one(&mut **tx)
        .await?;
        if exists {
            return Err(RepositoryError::CodeTaken(CodedResource::Workflow));
        }
        let plan = serde_json::to_value(&compiled)
            .map_err(|e| RepositoryError::InvalidWorkflowDefinition(e.to_string()))?;
        sqlx::query("INSERT INTO workflows (id,workspace_id,code,name,version,definition,definition_hash,compiled_plan) VALUES($1,$2,$3,$4,1,$5,$6,$7)").bind(id).bind(ws).bind(&compiled.code).bind(&compiled.name).bind(input.definition).bind(&compiled.raw_definition_hash).bind(plan).execute(&mut **tx).await?;
        sqlx::query("INSERT INTO workflow_lifecycles(workflow_id,workspace_id) VALUES($1,$2)")
            .bind(id)
            .bind(ws)
            .execute(&mut **tx)
            .await?;
        Ok(id)
    }
    pub async fn create_workflow_revision(
        &self,
        id: Uuid,
        input: CreateWorkflow,
    ) -> Result<Workflow, RepositoryError> {
        let compiled = attricat_workflow::compile(&input.definition)
            .map_err(|e| RepositoryError::InvalidWorkflowDefinition(e.to_string()))?;
        let ws = self.workspace_id.0;
        let mut tx = self.pool.begin().await?;
        // Serialize on the first revision, which never changes, then read the
        // latest in its own statement: a waiter locking the latest would
        // resume on a superseded revision and reuse its successor's version.
        sqlx::query("SELECT 1 FROM workflows WHERE id=$1 AND workspace_id=$2 ORDER BY version LIMIT 1 FOR UPDATE").bind(id).bind(ws).execute(&mut *tx).await?;
        let previous:Option<(i64,String)>=sqlx::query_as("SELECT version,code FROM workflows WHERE id=$1 AND workspace_id=$2 ORDER BY version DESC LIMIT 1").bind(id).bind(ws).fetch_optional(&mut *tx).await?;
        let Some((version, code)) = previous else {
            return Err(RepositoryError::NotFound("workflow"));
        };
        check_trigger_scope(&mut tx, ws, &compiled).await?;
        if code != compiled.code {
            return Err(RepositoryError::InvalidWorkflowDefinition(
                "workflow code cannot change across revisions".into(),
            ));
        };
        let plan = serde_json::to_value(&compiled)
            .map_err(|e| RepositoryError::InvalidWorkflowDefinition(e.to_string()))?;
        sqlx::query("INSERT INTO workflows (id,workspace_id,code,name,version,definition,definition_hash,compiled_plan) VALUES($1,$2,$3,$4,$5,$6,$7,$8)").bind(id).bind(ws).bind(&compiled.code).bind(&compiled.name).bind(version+1).bind(input.definition).bind(&compiled.raw_definition_hash).bind(plan).execute(&mut *tx).await?;
        self.commit_mutation(tx).await?;
        self.get_workflow_revision(id, version + 1)
            .await?
            .ok_or(RepositoryError::NotFound("workflow"))
    }
    pub async fn publish_workflow_revision(
        &self,
        id: Uuid,
        version: i64,
    ) -> Result<Workflow, RepositoryError> {
        let mut tx = self.pool.begin().await?;
        self.publish_workflow_revision_in_transaction(&mut tx, id, version)
            .await?;
        self.commit_mutation(tx).await?;
        self.get_workflow_revision(id, version)
            .await?
            .ok_or(RepositoryError::NotFound("workflow revision"))
    }
    pub(super) async fn publish_workflow_revision_in_transaction(
        &self,
        tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
        id: Uuid,
        version: i64,
    ) -> Result<(), RepositoryError> {
        let ws = self.workspace_id.0;
        let affected=sqlx::query("UPDATE workflows SET status='published',published_at=COALESCE(published_at,now()) WHERE id=$1 AND version=$2 AND workspace_id=$3").bind(id).bind(version).bind(ws).execute(&mut **tx).await?;
        if affected.rows_affected() == 0 {
            return Err(RepositoryError::NotFound("workflow revision"));
        };
        Ok(())
    }
    pub async fn enable_workflow_revision(
        &self,
        id: Uuid,
        version: i64,
    ) -> Result<Workflow, RepositoryError> {
        let mut tx = self.pool.begin().await?;
        self.enable_workflow_revision_in_transaction(&mut tx, id, version)
            .await?;
        self.commit_mutation(tx).await?;
        self.get_workflow_revision(id, version)
            .await?
            .ok_or(RepositoryError::NotFound("workflow revision"))
    }
    pub(super) async fn enable_workflow_revision_in_transaction(
        &self,
        tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
        id: Uuid,
        version: i64,
    ) -> Result<(), RepositoryError> {
        let ws = self.workspace_id.0;
        let published:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM workflows WHERE id=$1 AND version=$2 AND workspace_id=$3 AND status='published')").bind(id).bind(version).bind(ws).fetch_one(&mut **tx).await?;
        if !published {
            return Err(RepositoryError::WorkflowNotPublished);
        };
        // Lock the lifecycle before the outbox boundary. A running action
        // holds the lifecycle shared and takes the boundary when its record
        // write appends an event, so the opposite order could deadlock.
        sqlx::query(
            "SELECT 1 FROM workflow_lifecycles WHERE workflow_id=$1 AND workspace_id=$2 FOR UPDATE",
        )
        .bind(id)
        .bind(ws)
        .execute(&mut **tx)
        .await?;
        // Event enqueue acquires this same transaction-scoped workspace lock before
        // allocating an outbox sequence. Holding it through the high-water read and
        // lifecycle update prevents a later-committing event from falling below the
        // activation boundary.
        super::domain_events::lock_outbox_boundary(tx, ws).await?;
        sqlx::query("UPDATE workflow_lifecycles SET enabled_version=$2, activation_sequence=(SELECT COALESCE(max(sequence), 0) FROM domain_events WHERE workspace_id=$3), enabled_at=now(), disabled_at=NULL, updated_at=now() WHERE workflow_id=$1 AND workspace_id=$3").bind(id).bind(version).bind(ws).execute(&mut **tx).await?;
        // Create schedule cursors in the enable transaction. A scheduler that starts
        // later observes a durable post-enable boundary instead of inventing one.
        let plan: Value = sqlx::query_scalar(
            "SELECT compiled_plan FROM workflows WHERE id=$1 AND version=$2 AND workspace_id=$3",
        )
        .bind(id)
        .bind(version)
        .bind(ws)
        .fetch_one(&mut **tx)
        .await?;
        let compiled: attricat_workflow::CompiledWorkflow = serde_json::from_value(plan)
            .map_err(|error| RepositoryError::InvalidWorkflowDefinition(error.to_string()))?;
        for (trigger_index, trigger) in compiled.triggers.iter().enumerate() {
            let attricat_workflow::Trigger::Schedule { cron, .. } = trigger else {
                continue;
            };
            let schedule = attricat_workflow::parse_six_field_cron(cron).map_err(|_| {
                RepositoryError::InvalidWorkflowDefinition("stored schedule cron is invalid".into())
            })?;
            let next = schedule.after(&Utc::now()).next().ok_or_else(|| {
                RepositoryError::InvalidWorkflowDefinition(
                    "schedule has no future occurrence".into(),
                )
            })?;
            sqlx::query("INSERT INTO workflow_schedule_states(workspace_id,workflow_id,workflow_version,trigger_index,next_run_at) VALUES($1,$2,$3,$4,$5) ON CONFLICT DO NOTHING")
                .bind(ws).bind(id).bind(version).bind(trigger_index as i32).bind(next).execute(&mut **tx).await?;
        }
        Ok(())
    }
    pub async fn disable_workflow(&self, id: Uuid) -> Result<Workflow, RepositoryError> {
        let ws = self.workspace_id.0;
        let mut tx = self.pool.begin().await?;
        // This conflicts with the shared lock that fan-out and action
        // execution hold, making disable a durable execution fence.
        let lifecycle_id: Option<Uuid> = sqlx::query_scalar(
            "SELECT workflow_id FROM workflow_lifecycles WHERE workflow_id=$1 AND workspace_id=$2 FOR UPDATE",
        )
        .bind(id)
        .bind(ws)
        .fetch_optional(&mut *tx)
        .await?;
        if lifecycle_id.is_none() {
            return Err(RepositoryError::NotFound("workflow"));
        }
        let n=sqlx::query("UPDATE workflow_lifecycles SET enabled_version=NULL,disabled_at=now(),updated_at=now() WHERE workflow_id=$1 AND workspace_id=$2").bind(id).bind(ws).execute(&mut *tx).await?;
        if n.rows_affected() == 0 {
            return Err(RepositoryError::NotFound("workflow"));
        };
        // Cancel queued envelopes in this same lifecycle transaction. Leased
        // tasks remain token-owned until their next action boundary observes
        // the cancelled domain row, so disable never races a stale worker.
        let cancelled: Vec<Uuid> = sqlx::query_scalar("UPDATE workflow_runs SET status='cancelled',cancelled_at=clock_timestamp(),updated_at=clock_timestamp() WHERE workspace_id=$1 AND workflow_id=$2 AND status='pending' RETURNING id")
            .bind(ws).bind(id).fetch_all(&mut *tx).await?;
        self.cancel_queued_tasks_for_subjects(
            &mut tx,
            ws,
            crate::task_queue::TaskKind::WorkflowRunV1,
            &cancelled,
        )
        .await?;
        self.commit_mutation(tx).await?;
        self.get_workflow(id)
            .await?
            .ok_or(RepositoryError::NotFound("workflow"))
    }
}

/// Rejects a trigger that names a blueprint code the workspace does not have,
/// so a typo cannot silently stop a workflow from running. When every trigger
/// names its blueprints, the attribute writes on the trigger record must name
/// an attribute one of those blueprints declares, in its latest published
/// revision (or latest revision before the first publish), or a reusable
/// attribute a record can carry. Writes on referencing records are not
/// checked: those records can be of any blueprint.
async fn check_trigger_scope(
    conn: &mut sqlx::PgConnection,
    ws: Uuid,
    compiled: &attricat_workflow::CompiledWorkflow,
) -> Result<(), RepositoryError> {
    let scoped: Vec<&[String]> = compiled
        .triggers
        .iter()
        .map(|trigger| match trigger {
            attricat_workflow::Trigger::Event { blueprints, .. } => blueprints.as_slice(),
            _ => &[],
        })
        .collect();
    let codes: Vec<&str> = scoped
        .iter()
        .copied()
        .flatten()
        .map(String::as_str)
        .collect();
    if codes.is_empty() {
        return Ok(());
    }
    let known: Vec<String> = sqlx::query_scalar(
        "SELECT DISTINCT code FROM blueprints WHERE workspace_id = $1 AND code = ANY($2) AND deleted_at IS NULL",
    )
    .bind(ws)
    .bind(&codes)
    .fetch_all(&mut *conn)
    .await?;
    if let Some(code) = codes
        .iter()
        .find(|code| !known.iter().any(|known| known == *code))
    {
        return Err(RepositoryError::InvalidWorkflowDefinition(format!(
            "trigger names unknown blueprint '{code}'"
        )));
    }
    if scoped.iter().any(|blueprints| blueprints.is_empty()) {
        return Ok(());
    }
    let written: Vec<&str> = compiled
        .actions
        .iter()
        .filter_map(|action| match action {
            attricat_workflow::Action::AttributeWrite { attribute_code, .. } => {
                Some(attribute_code.as_str())
            }
            _ => None,
        })
        .collect();
    if written.is_empty() {
        return Ok(());
    }
    let declared: Vec<String> = sqlx::query_scalar(
        "WITH scoped AS (
             SELECT DISTINCT ON (id) id, version FROM blueprints
              WHERE workspace_id = $1 AND code = ANY($2) AND deleted_at IS NULL
              ORDER BY id, (status = $4) DESC, version DESC)
         SELECT a.code FROM attributes a JOIN scoped s ON a.blueprint_id = s.id AND a.blueprint_version = s.version
          WHERE a.workspace_id = $1 AND a.code = ANY($3) AND a.deleted_at IS NULL
         UNION
         SELECT code FROM reusable_attribute_definitions
          WHERE workspace_id = $1 AND code = ANY($3) AND deleted_at IS NULL",
    )
    .bind(ws)
    .bind(&codes)
    .bind(&written)
    .bind(RevisionStatus::Published.as_str())
    .fetch_all(&mut *conn)
    .await?;
    match written
        .iter()
        .find(|code| !declared.iter().any(|declared| declared == *code))
    {
        Some(code) => Err(RepositoryError::InvalidWorkflowDefinition(format!(
            "action writes attribute '{code}' that none of the trigger blueprints ({}) declares",
            known.join(", ")
        ))),
        None => Ok(()),
    }
}

/// Serializes the first revisions of one workflow code in a workspace, which
/// a versioned primary key cannot keep unique.
pub(super) async fn lock_workflow_code(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    workspace_id: Uuid,
    code: &str,
) -> Result<(), RepositoryError> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(format!("workflow-code:{workspace_id}:{code}"))
        .execute(&mut **tx)
        .await?;
    Ok(())
}
