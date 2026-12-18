use super::*;

impl<S: RepositoryScope> AttricatRepository<S> {
    pub fn pool_for_runtime(&self) -> PgPool {
        self.pool.clone()
    }

    /// Pure scope derivation: no connection acquisition, provisioning or SQL.
    pub fn for_workspace(&self, workspace_id: Uuid) -> AttricatRepository {
        AttricatRepository {
            pool: self.pool.clone(),
            workspace_id: WorkspaceScope(workspace_id),
            audit_context: self.audit_context.clone(),
            event_context: self.event_context.clone(),
            task_fence: self.task_fence.clone(),
            extension_id: self.extension_id.clone(),
            authorization_actor: self.authorization_actor,
            actor_may_create_records: self.actor_may_create_records,
            status_unlock: None,
            transition_operation: TransitionOperation::Edit,
            cache: self.cache.clone(),
            // Generations belong to the workspace they were read for.
            generations: None,
            // A tally belongs to one write in one workspace.
            staged_record_mutations: None,
            // A memo belongs to one batch in one workspace.
            batch_memo: None,
            copying_owned_records: false,
            upload_scanning: self.upload_scanning,
            editing_past_usage_limits: false,
        }
    }

    /// Explicitly leave tenant scope for process-level coordination. System
    /// repositories cannot call workspace data methods until re-scoped.
    pub fn system_scope(&self) -> SystemRepository {
        AttricatRepository::system(self.pool.clone())
            .with_cache(self.cache.clone())
            .with_upload_scanning(self.upload_scanning)
    }
}

impl From<AttricatRepository> for SystemRepository {
    fn from(repository: AttricatRepository) -> Self {
        repository.system_scope()
    }
}
