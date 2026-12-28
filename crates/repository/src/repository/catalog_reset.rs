//! Catalog reset: returns a workspace to the catalog state of a new one while
//! keeping its people, access and installed extensions, so a solution pack can
//! be applied again from scratch.
//!
//! One transaction deletes every blueprint and what depends on it (attributes,
//! records and their values, history, files references, comments, approvals,
//! publications, movements), shared attributes, contexts other than the
//! default one, publication channels, rules, workflows, saved views, pack
//! lexicon entries, extension runs and record links, solution pack plans and
//! applications, domain events, the audit log and notifications. The
//! workspace settings a pack applies, Explore navigation with its sections
//! and the extension layout, are cleared; see [`CATALOG_SETTINGS`].
//!
//! Users, memberships, roles, teams, tokens, sign-in providers, installed
//! extensions with their grants, secrets, connections, storage and schedules,
//! workspace lexicon entries, presentation assets, files, agent
//! conversations, agent settings, tag colors and usage limits stay; usage is
//! recounted once the reset commits. Role grants and pending invitations scoped to a
//! blueprint, record or context go, since those ids never come back.
//!
//! Work already running is not waited for. Deleting its task envelope makes
//! its next heartbeat or fenced commit lose the lease, which drops the
//! handler's transactions; a write that reaches a deleted row fails its
//! foreign key. Either way nothing is retried.
//!
//! Every table the reset deletes from or keeps is listed in
//! [`CATALOG_RESET_TABLES`], which a test compares with the schema so a new
//! table must be classified before it ships.

use std::collections::BTreeMap;

use attricat_domain::{
    constants::DEFAULT_CONTEXT_CODE, permissions::Permission, task_queue::TaskKind,
};
use serde::Serialize;
use sqlx::{AssertSqlSafe, Postgres, Transaction};
use uuid::Uuid;

use super::{AttricatRepository, RepositoryError};

/// The `workspaces.settings` keys a reset removes: those solution packs
/// apply. Navigation names blueprints the reset deletes; the extension layout
/// goes so a pack applied again lays out its contributions from scratch.
pub const CATALOG_SETTINGS: &[&str] = &[
    super::workspace_navigation::EXPLORE_NAVIGATION_SETTING,
    super::workspace_navigation::SECTIONS_SETTING,
    super::extensions::EXTENSION_LAYOUT_SETTING,
];

/// The audit metadata key under which a reset records its counts.
pub const CATALOG_RESET_AUDIT_KEY: &str = "catalog_reset";

/// Task kinds whose subjects the reset deletes. Agent runs keep their
/// envelopes: their conversations stay, and the next claimant settles them.
const RESET_TASK_KINDS: [TaskKind; 7] = [
    TaskKind::EventDeliveryV1,
    TaskKind::WorkflowRunV1,
    TaskKind::RuleRunV1,
    TaskKind::BlueprintMigrationBatchV1,
    TaskKind::ExtensionOperationRunV1,
    TaskKind::RecordImportV1,
    TaskKind::SolutionPackInstallV1,
];

/// What happens to a table's rows in a reset.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CatalogResetHandling {
    /// Every row of the workspace is deleted.
    Wiped,
    /// Some rows are deleted or changed; the rest stay.
    Partial,
    /// Rows stay.
    Kept,
}

/// Every table in the schema and what a reset does to it. A table missing
/// here fails `catalog_reset_classifies_every_table`.
pub const CATALOG_RESET_TABLES: &[(&str, CatalogResetHandling)] = {
    use CatalogResetHandling::{Kept, Partial, Wiped};
    &[
        ("_sqlx_migrations", Kept),
        ("agent_run_events", Kept),
        ("agent_runs", Kept),
        ("agent_tool_calls", Kept),
        ("agent_usage_budget_warnings", Kept),
        ("agent_usage_events", Kept),
        ("agent_usage_months", Kept),
        ("attribute_contexts", Partial),
        ("attribute_file_reference_history", Wiped),
        ("attribute_file_references", Wiped),
        ("attribute_sequences", Wiped),
        ("attribute_value_history", Wiped),
        ("attribute_values", Wiped),
        ("attributes", Wiped),
        ("audit_event_changes", Wiped),
        ("audit_events", Wiped),
        ("blueprint_archives", Wiped),
        ("blueprint_connector_jobs", Wiped),
        ("blueprint_migration_batches", Wiped),
        ("blueprints", Wiped),
        ("browser_login_rate_limits", Kept),
        ("browser_sessions", Kept),
        ("cli_login_requests", Kept),
        ("conversation_message_attachments", Kept),
        ("conversation_messages", Kept),
        ("conversations", Partial),
        ("database_identity", Kept),
        ("domain_event_retention", Partial),
        ("domain_events", Wiped),
        ("event_consumers", Kept),
        ("event_deliveries", Wiped),
        ("extension_annotation_namespaces", Kept),
        ("extension_attricat_batch_intents", Wiped),
        ("extension_connections", Kept),
        ("extension_dev_artifacts", Kept),
        ("extension_dev_server_artifacts", Kept),
        ("extension_export_mappings", Wiped),
        ("extension_export_retry_requests", Wiped),
        ("extension_file_links", Wiped),
        ("extension_grants", Kept),
        ("extension_handler_attempts", Wiped),
        ("extension_host_permission_budgets", Kept),
        ("extension_installations", Kept),
        ("extension_lifecycle_records", Kept),
        ("extension_operation_artifacts", Wiped),
        ("extension_operation_http_deliveries", Wiped),
        ("extension_operation_http_exchanges", Wiped),
        ("extension_operation_http_inputs", Wiped),
        ("extension_operation_object_cleanup", Partial),
        ("extension_operation_output_chunks", Wiped),
        ("extension_operation_output_staging", Wiped),
        ("extension_operation_run_records", Wiped),
        ("extension_operation_runs", Wiped),
        ("extension_operation_schedules", Kept),
        ("extension_registry_sources", Kept),
        ("extension_scoped_configuration", Wiped),
        ("extension_secrets", Kept),
        ("extension_storage_entries", Kept),
        ("extension_webhook_endpoints", Kept),
        ("extension_webhook_receipts", Kept),
        ("external_identities", Kept),
        ("file_processing_jobs", Kept),
        ("file_retention_holds", Partial),
        ("file_text_extractions", Kept),
        ("file_upload_intents", Kept),
        ("file_variants", Kept),
        ("files", Kept),
        ("installed_extension_releases", Kept),
        ("lexicon_entries", Partial),
        ("local_password_credentials", Kept),
        ("oidc_login_requests", Kept),
        ("password_reset_rate_limits", Kept),
        ("permissions", Kept),
        ("personal_api_token_permissions", Kept),
        ("personal_api_tokens", Kept),
        ("presentation_assets", Kept),
        ("publication_channels", Wiped),
        ("record_approvals", Wiped),
        ("record_blueprint_migrations", Wiped),
        ("record_channel_publications", Wiped),
        ("record_comments", Wiped),
        ("record_extension_annotation_revisions", Wiped),
        ("record_imports", Wiped),
        ("record_movement_applications", Wiped),
        ("record_reusable_attribute_attachments", Wiped),
        ("record_status_transitions", Wiped),
        ("record_unique_key_values", Wiped),
        ("records", Wiped),
        ("reusable_attribute_definitions", Wiped),
        ("reusable_attribute_group_members", Wiped),
        ("reusable_attribute_groups", Wiped),
        ("reusable_attribute_revisions", Wiped),
        ("role_grants", Partial),
        ("role_permissions", Kept),
        ("roles", Kept),
        ("rule_dry_run_failures", Wiped),
        ("rule_findings", Wiped),
        ("rule_lifecycles", Wiped),
        ("rule_runs", Wiped),
        ("rule_schedule_states", Wiped),
        ("rules", Wiped),
        ("saved_views", Wiped),
        ("sign_in_devices", Kept),
        ("sign_in_tickets", Kept),
        ("solution_pack_application_check_definitions", Wiped),
        ("solution_pack_application_steps", Wiped),
        ("solution_pack_applications", Wiped),
        ("solution_pack_check_results", Wiped),
        ("solution_pack_check_runs", Wiped),
        ("solution_pack_install_packs", Wiped),
        ("solution_pack_installs", Wiped),
        ("solution_pack_plan_actions", Wiped),
        ("solution_pack_plan_asset_objects", Wiped),
        ("solution_pack_plan_check_definitions", Wiped),
        ("solution_pack_plan_extension_releases", Wiped),
        ("solution_pack_plan_extension_requirements", Wiped),
        ("solution_pack_plan_mappings", Wiped),
        ("solution_pack_plan_sample_evidence", Wiped),
        ("solution_pack_plan_sample_files", Wiped),
        ("solution_pack_plan_sample_records", Wiped),
        ("solution_pack_plans", Wiped),
        ("solution_pack_sample_dataset_reservations", Wiped),
        ("task_workspace_service", Kept),
        ("tasks", Partial),
        ("team_members", Kept),
        ("teams", Kept),
        ("user_lifecycle_action_tokens", Kept),
        ("user_notifications", Wiped),
        ("user_recovery_codes", Kept),
        ("user_totp_credentials", Kept),
        ("users", Kept),
        ("workflow_lifecycles", Wiped),
        ("workflow_run_action_targets", Wiped),
        ("workflow_run_actions", Wiped),
        ("workflow_runs", Wiped),
        ("workflow_schedule_states", Wiped),
        ("workflows", Wiped),
        ("workspace_default_extensions", Kept),
        ("workspace_deletion_objects", Kept),
        ("workspace_deletion_users", Kept),
        ("workspace_deletions", Kept),
        ("workspace_discovery_rate_limits", Kept),
        ("workspace_export_entries", Kept),
        ("workspace_export_parts", Kept),
        ("workspace_exports", Kept),
        ("workspace_identity_providers", Kept),
        ("workspace_invitation_onboarding", Kept),
        ("workspace_invitations", Partial),
        ("workspace_memberships", Kept),
        ("workspace_sample_accounts", Kept),
        ("workspace_sample_logins", Kept),
        ("workspace_sign_in_domains", Kept),
        // Recounted once the reset commits; the limits stay.
        ("workspace_usage", Kept),
        ("workspace_usage_changes", Kept),
        ("workspaces", Partial),
    ]
};

/// Workspace-scoped tables deleted in full, in an order that satisfies every
/// foreign key: none of them cascade into rows the reset keeps.
const WIPED_IN_ORDER: &[&str] = &[
    "extension_handler_attempts",
    "extension_operation_http_deliveries",
    "extension_operation_http_exchanges",
    "extension_operation_http_inputs",
    "extension_operation_output_staging",
    "extension_operation_output_chunks",
    "extension_operation_artifacts",
    "extension_operation_run_records",
    "extension_operation_runs",
    "workflow_run_action_targets",
    "workflow_runs",
    "workflow_schedule_states",
    "workflow_lifecycles",
    "workflows",
    "rule_dry_run_failures",
    "rule_findings",
    "rule_runs",
    "rule_schedule_states",
    "rule_lifecycles",
    "rules",
    "audit_event_changes",
    "audit_events",
    "user_notifications",
    "record_movement_applications",
    "record_extension_annotation_revisions",
    "record_comments",
    "record_imports",
    "record_channel_publications",
    "record_approvals",
    "record_status_transitions",
    "record_unique_key_values",
    "record_reusable_attribute_attachments",
    "record_blueprint_migrations",
    "blueprint_migration_batches",
    "blueprint_archives",
    "extension_export_mappings",
    "extension_export_retry_requests",
    "extension_attricat_batch_intents",
    "extension_file_links",
    "extension_scoped_configuration",
    "attribute_file_reference_history",
    "attribute_file_references",
    "attribute_value_history",
    "attribute_values",
    "blueprint_connector_jobs",
    "attribute_sequences",
    "attributes",
    "reusable_attribute_group_members",
    "reusable_attribute_groups",
    "reusable_attribute_revisions",
    "reusable_attribute_definitions",
    "records",
    "blueprints",
    "publication_channels",
    "saved_views",
    "solution_pack_install_packs",
    "solution_pack_installs",
    "solution_pack_check_results",
    "solution_pack_check_runs",
    "solution_pack_application_check_definitions",
    "solution_pack_application_steps",
    "solution_pack_applications",
    "solution_pack_sample_dataset_reservations",
    "solution_pack_plan_actions",
    "solution_pack_plan_asset_objects",
    "solution_pack_plan_check_definitions",
    "solution_pack_plan_extension_releases",
    "solution_pack_plan_extension_requirements",
    "solution_pack_plan_mappings",
    "solution_pack_plan_sample_evidence",
    "solution_pack_plan_sample_files",
    "solution_pack_plan_sample_records",
    "solution_pack_plans",
];

/// What a reset removed or changed, by table. A dry run reports the same
/// counts and changes nothing.
#[derive(Clone, Debug, Default, Serialize, schemars::JsonSchema)]
pub struct CatalogResetSummary {
    pub dry_run: bool,
    /// Rows deleted, by table; tables with none are left out.
    pub deleted: BTreeMap<&'static str, u64>,
    /// Rows changed in place, such as conversations unlinked from their
    /// record, by table; tables with none are left out.
    pub updated: BTreeMap<&'static str, u64>,
}

impl CatalogResetSummary {
    pub(super) fn deleted(&mut self, table: &'static str, rows: u64) {
        if rows > 0 {
            *self.deleted.entry(table).or_default() += rows;
        }
    }

    pub(super) fn updated(&mut self, table: &'static str, rows: u64) {
        if rows > 0 {
            *self.updated.entry(table).or_default() += rows;
        }
    }
}

impl AttricatRepository {
    /// Resets the scoped workspace's catalog (see the module documentation).
    /// `confirm` must equal the workspace's login identifier unless
    /// `dry_run`, which rolls the same deletes back to report their counts.
    pub async fn reset_catalog(
        &self,
        actor_id: Uuid,
        confirm: Option<&str>,
        dry_run: bool,
    ) -> Result<CatalogResetSummary, RepositoryError> {
        let workspace_id = self.workspace_id();
        if !self
            .is_authorized(
                actor_id,
                workspace_id,
                Permission::WorkspaceManage,
                None,
                None,
            )
            .await?
        {
            return Err(RepositoryError::NotFound("permission"));
        }
        let mut tx = self.pool.begin().await?;
        // Serializes resets with every writer that locks the workspace row.
        let login_identifier: Option<String> = sqlx::query_scalar(
            "SELECT login_identifier FROM workspaces WHERE id = $1 AND deleted_at IS NULL FOR UPDATE",
        )
        .bind(workspace_id)
        .fetch_optional(&mut *tx)
        .await?;
        let Some(login_identifier) = login_identifier else {
            return Err(RepositoryError::NotFound("workspace"));
        };
        if !dry_run && confirm != Some(login_identifier.as_str()) {
            return Err(RepositoryError::CatalogResetNotConfirmed);
        }
        let mut summary = CatalogResetSummary {
            dry_run,
            ..CatalogResetSummary::default()
        };
        wipe(&mut tx, workspace_id, &mut summary).await?;
        if dry_run {
            tx.rollback().await?;
            return Ok(summary);
        }
        let counts = serde_json::to_value(&summary).expect("reset summary serializes");
        self.commit_mutation_with_audit_metadata(tx, CATALOG_RESET_AUDIT_KEY, counts)
            .await?;
        self.recount_usage_after_catalog_change().await;
        Ok(summary)
    }
}

pub(super) async fn wipe(
    tx: &mut Transaction<'_, Postgres>,
    workspace_id: Uuid,
    summary: &mut CatalogResetSummary,
) -> Result<(), RepositoryError> {
    // Stored extension outputs go to the cleanup queue before their rows,
    // as when a run's outputs expire.
    let queued = sqlx::query(
        "INSERT INTO extension_operation_object_cleanup (object_key, workspace_id) \
         SELECT object_key, workspace_id FROM extension_operation_output_chunks WHERE workspace_id = $1 \
         UNION SELECT object_key, workspace_id FROM extension_operation_artifacts WHERE workspace_id = $1 AND object_key IS NOT NULL \
           AND (object_key LIKE 'extension-operation-artifacts/v1/%' OR object_key LIKE 'extension-operation-http-inputs/v1/%') \
         ON CONFLICT DO NOTHING",
    )
    .bind(workspace_id)
    .execute(&mut **tx)
    .await?
    .rows_affected();
    // So do staged solution-pack assets no presentation asset claimed: the
    // reconciliation that would delete them finds them through plan rows the
    // reset removes.
    let queued_assets = sqlx::query(
        "INSERT INTO extension_operation_object_cleanup (object_key, workspace_id) \
         SELECT o.object_key, o.workspace_id FROM solution_pack_plan_asset_objects o \
         WHERE o.workspace_id = $1 AND o.state IN ('uploading', 'staged', 'cleanup_pending') \
           AND NOT EXISTS (SELECT 1 FROM presentation_assets a WHERE a.workspace_id = o.workspace_id AND a.object_key = o.object_key) \
         ON CONFLICT DO NOTHING",
    )
    .bind(workspace_id)
    .execute(&mut **tx)
    .await?
    .rows_affected();
    summary.updated("extension_operation_object_cleanup", queued + queued_assets);

    let deliveries = sqlx::query(
        "DELETE FROM event_deliveries d WHERE d.event_id IN (SELECT id FROM domain_events WHERE workspace_id = $1) \
         OR d.consumer_id IN (SELECT id FROM event_consumers WHERE workspace_id = $1)",
    )
    .bind(workspace_id)
    .execute(&mut **tx)
    .await?
    .rows_affected();
    summary.deleted("event_deliveries", deliveries);

    let kinds: Vec<&str> = RESET_TASK_KINDS.iter().map(|kind| kind.as_str()).collect();
    let tasks = sqlx::query("DELETE FROM tasks WHERE workspace_id = $1 AND kind = ANY($2)")
        .bind(workspace_id)
        .bind(&kinds)
        .execute(&mut **tx)
        .await?
        .rows_affected();
    summary.deleted("tasks", tasks);

    // Conversations stay, without the record or context they were about.
    let conversations = sqlx::query(
        "UPDATE conversations SET record_id = NULL, context_id = NULL, updated_at = now() \
         WHERE workspace_id = $1 AND (record_id IS NOT NULL OR context_id IS NOT NULL)",
    )
    .bind(workspace_id)
    .execute(&mut **tx)
    .await?
    .rows_affected();
    summary.updated("conversations", conversations);

    let holds = sqlx::query(
        "DELETE FROM file_retention_holds WHERE workspace_id = $1 AND record_id IS NOT NULL",
    )
    .bind(workspace_id)
    .execute(&mut **tx)
    .await?
    .rows_affected();
    summary.deleted("file_retention_holds", holds);

    for table in WIPED_IN_ORDER {
        let rows = delete_workspace_rows(tx, table, workspace_id).await?;
        summary.deleted(table, rows);
    }
    // After the deliveries, handler outcomes and workflow runs that name them.
    delete_domain_events(tx, workspace_id, summary).await?;

    let contexts =
        sqlx::query("DELETE FROM attribute_contexts WHERE workspace_id = $1 AND code <> $2")
            .bind(workspace_id)
            .bind(DEFAULT_CONTEXT_CODE)
            .execute(&mut **tx)
            .await?
            .rows_affected();
    summary.deleted("attribute_contexts", contexts);
    let default_context = sqlx::query(
        "UPDATE attribute_contexts SET data = '{}'::jsonb WHERE workspace_id = $1 AND code = $2 AND data <> '{}'::jsonb",
    )
    .bind(workspace_id)
    .bind(DEFAULT_CONTEXT_CODE)
    .execute(&mut **tx)
    .await?
    .rows_affected();
    summary.updated("attribute_contexts", default_context);

    let lexicon = sqlx::query(
        "DELETE FROM lexicon_entries WHERE workspace_id = $1 AND source = 'solution_pack'",
    )
    .bind(workspace_id)
    .execute(&mut **tx)
    .await?
    .rows_affected();
    summary.deleted("lexicon_entries", lexicon);

    // Narrower grants name blueprint, record or context ids that are gone.
    let grants = sqlx::query(
        "DELETE FROM role_grants WHERE workspace_id = $1 AND scope_type <> 'workspace'",
    )
    .bind(workspace_id)
    .execute(&mut **tx)
    .await?
    .rows_affected();
    summary.deleted("role_grants", grants);
    let invitations = sqlx::query(
        "UPDATE workspace_invitations SET revoked_at = now() \
         WHERE workspace_id = $1 AND scope_type <> 'workspace' AND accepted_at IS NULL AND revoked_at IS NULL",
    )
    .bind(workspace_id)
    .execute(&mut **tx)
    .await?
    .rows_affected();
    summary.updated("workspace_invitations", invitations);

    // Every generation-keyed cache of the workspace starts over, and packs
    // applied from now on generate IDs the deleted rows never had.
    sqlx::query(
        "UPDATE workspaces SET settings = CASE WHEN jsonb_typeof(settings) = 'object' \
                 THEN settings - $2::text[] ELSE '{}'::jsonb END, \
             attricat_generation = attricat_generation + 1, \
             contexts_generation = contexts_generation + 1, \
             extensions_generation = extensions_generation + 1, \
             access_generation = access_generation + 1, \
             catalog_epoch = catalog_epoch + 1, \
             updated_at = now() \
         WHERE id = $1",
    )
    .bind(workspace_id)
    .bind(CATALOG_SETTINGS)
    .execute(&mut **tx)
    .await?;
    summary.updated("workspaces", 1);
    Ok(())
}

/// Deletes the workspace's domain events and records the highest deleted
/// sequence as purged, so change-feed cursors issued before the reset are
/// rejected as they are after retention.
async fn delete_domain_events(
    tx: &mut Transaction<'_, Postgres>,
    workspace_id: Uuid,
    summary: &mut CatalogResetSummary,
) -> Result<(), RepositoryError> {
    let (deleted, purged_through): (i64, Option<i64>) = sqlx::query_as(
        "WITH deleted AS (DELETE FROM domain_events WHERE workspace_id = $1 RETURNING sequence) \
         SELECT count(*), max(sequence) FROM deleted",
    )
    .bind(workspace_id)
    .fetch_one(&mut **tx)
    .await?;
    summary.deleted("domain_events", u64::try_from(deleted).unwrap_or_default());
    if let Some(purged_through) = purged_through {
        sqlx::query(
            "INSERT INTO domain_event_retention (workspace_id, scan_after_sequence, purged_through_sequence) VALUES ($1, 0, $2) \
             ON CONFLICT (workspace_id) DO UPDATE SET scan_after_sequence = 0, \
                 purged_through_sequence = GREATEST(domain_event_retention.purged_through_sequence, EXCLUDED.purged_through_sequence)",
        )
        .bind(workspace_id)
        .bind(purged_through)
        .execute(&mut **tx)
        .await?;
        summary.updated("domain_event_retention", 1);
    }
    Ok(())
}

async fn delete_workspace_rows(
    tx: &mut Transaction<'_, Postgres>,
    table: &'static str,
    workspace_id: Uuid,
) -> Result<u64, RepositoryError> {
    Ok(sqlx::query(AssertSqlSafe(format!(
        "DELETE FROM {table} WHERE workspace_id = $1"
    )))
    .bind(workspace_id)
    .execute(&mut **tx)
    .await?
    .rows_affected())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wiped_tables_are_classified_as_wiped() {
        for table in WIPED_IN_ORDER {
            assert_eq!(
                CATALOG_RESET_TABLES
                    .iter()
                    .find(|(name, _)| name == table)
                    .map(|(_, handling)| *handling),
                Some(CatalogResetHandling::Wiped),
                "{table}"
            );
        }
    }

    #[test]
    fn classified_tables_are_sorted_and_unique() {
        assert!(
            CATALOG_RESET_TABLES
                .windows(2)
                .all(|pair| pair[0].0 < pair[1].0)
        );
    }
}
