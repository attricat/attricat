use attricat_domain::permissions::Permission;
use axum::http::Method;
use uuid::Uuid;

#[derive(Clone, Copy)]
pub(super) struct Policy {
    pub(super) permission: Permission,
    pub(super) target: TargetKind,
}

#[derive(Clone, Copy)]
pub(super) enum TargetKind {
    None,
    BlueprintId,
    BlueprintCode,
    RecordId,
    FileRead,
    /// Interactive extension runs: the handler authorizes every selected
    /// record, so record- and blueprint-scoped grants work as for record reads.
    ExtensionRun,
    /// Record batches: the handler authorizes every operation against its own
    /// record, so record-scoped grants work as for single-record writes.
    RecordBatch,
    /// Record label lookups: the handler keeps only the requested records
    /// the caller may read, so record- and blueprint-scoped grants work.
    RecordList,
    WorkspaceNavigation,
    ContextId,
    ContextCode,
    ContextList,
    PublicationChannelContext,
}

// Some operations need both workspace-member management and the narrower
// authority to grant roles. Keep the extra check at the HTTP boundary so PATs
// cannot inherit it implicitly from their owner's RBAC grants.
pub(super) fn additional_permission(path: &str) -> Option<Permission> {
    match path {
        "/workspace/members/{member_id}/grants"
        | "/workspace/members/{member_id}/grants/{grant_id}" => Some(Permission::RolesGrant),
        _ => None,
    }
}

pub(super) fn policy(method: &Method, path: &str) -> Option<Policy> {
    let read = |target| Policy {
        permission: Permission::RecordsRead,
        target,
    };
    let write = |target| Policy {
        permission: Permission::RecordsWrite,
        target,
    };
    let blueprint = if method == Method::GET {
        Permission::BlueprintsRead
    } else if path.ends_with("/publish")
        || path == "/blueprints/{blueprint_id}/archive"
        || path == "/blueprints/{blueprint_id}/restore"
        || path.ends_with("/safe-migration-batches")
        || path.ends_with("/sequences/{attribute_code}/advance")
    {
        Permission::BlueprintsPublish
    } else {
        Permission::BlueprintsWrite
    };
    // This POST carries read selectors in its body; it is not a record edit.
    if method == Method::POST && path == "/v1/records/{record_id}/incoming-relationships" {
        return Some(read(TargetKind::RecordId));
    }
    // Commenting is available to every record reader, including viewers.
    // Editing additionally enforces authorship in the repository transaction.
    if path == "/v1/records/{record_id}/comments"
        || path == "/v1/records/{record_id}/comments/count"
        || path == "/v1/records/{record_id}/comments/{comment_id}"
    {
        return Some(read(TargetKind::RecordId));
    }
    // A record's readers see its findings and the rules behind them, so the
    // people who fix the data see what to fix. The workspace-wide lists stay
    // behind `rules.read`.
    if method == Method::GET
        && (path == "/v1/records/{record_id}/rule-findings"
            || path == "/v1/records/{record_id}/rule-findings/count"
            || path == "/v1/records/{record_id}/rule-runs"
            || path == "/v1/records/{record_id}/rules")
    {
        return Some(read(TargetKind::RecordId));
    }
    // Every catalog reader needs translations to render labels; editing them
    // is part of maintaining the catalog model.
    if path == "/lexicon/entries" && method == Method::GET {
        return Some(read(TargetKind::None));
    }
    // Every catalog reader renders tags in their workspace colors; choosing
    // the colors is managed on its own.
    if path == "/workspace/tag-colors" {
        return Some(if method == Method::GET {
            read(TargetKind::None)
        } else {
            Policy {
                permission: Permission::TagColorsManage,
                target: TargetKind::None,
            }
        });
    }
    // Assignment pickers and renderers resolve users and teams for every
    // catalog reader; managing teams is part of managing members. Every name
    // they show links to that member's profile.
    if (path == "/directory" || path == "/directory/users/{user_id}") && method == Method::GET {
        return Some(read(TargetKind::None));
    }
    if path.starts_with("/lexicon/") {
        return Some(Policy {
            permission: if method == Method::GET {
                Permission::BlueprintsRead
            } else {
                Permission::BlueprintsWrite
            },
            target: TargetKind::None,
        });
    }
    if path == "/saved-views"
        || path == "/saved-views/{id}"
        || path == "/view-state-links"
        || path == "/view-state-links/{id}"
    {
        return Some(read(TargetKind::None));
    }
    if path == "/solution-packs/inspect"
        || (method == Method::GET && path == "/presentation-assets")
        || (method == Method::GET && path == "/presentation-assets/{asset_id}")
        || (method == Method::GET && path == "/presentation-assets/{asset_id}/content")
        || (method == Method::POST && path == "/solution-packs/plans")
        || (method == Method::GET && path == "/solution-packs/plans/{plan_id}")
        || (method == Method::POST && path == "/solution-packs/plans/{plan_id}/apply")
        || (method == Method::GET && path == "/solution-packs/applications")
        || (method == Method::GET && path == "/solution-packs/applications/{application_id}")
        || (method == Method::POST
            && path == "/solution-packs/applications/{application_id}/abandon")
        || path == "/solution-packs/applications/{application_id}/checks"
        || (method == Method::GET
            && path == "/solution-packs/applications/{application_id}/checks/{run_id}")
    {
        return Some(Policy {
            permission: Permission::SolutionPacksManage,
            target: TargetKind::None,
        });
    }
    if path == "/extension-registries/discover"
        || path == "/extension-registries/updates"
        || path.starts_with("/extension-registries/extensions/")
    {
        return Some(Policy {
            permission: Permission::ExtensionsRead,
            target: TargetKind::None,
        });
    }
    if path == "/extension-registries" || path.starts_with("/extension-registries/") {
        return Some(Policy {
            permission: Permission::ExtensionsManage,
            target: TargetKind::None,
        });
    }
    // The preview runs an extension command, which needs `records.write` like
    // the command route. The handler also requires a workspace-wide
    // `records.read` grant because the command reads with the extension's
    // catalog access.
    if path == "/extensions/{extension_id}/exports/{export_id}/preview" {
        return Some(Policy {
            permission: Permission::RecordsWrite,
            target: TargetKind::None,
        });
    }
    if path == "/export-status" {
        return Some(Policy {
            permission: Permission::DataHealthRead,
            target: TargetKind::None,
        });
    }
    if path == "/blueprints/{blueprint_id}/connector-jobs"
        || path.starts_with("/blueprint-connector-jobs/")
        || path == "/extension-operation-runs"
        || path.starts_with("/extension-operation-runs/")
        || path == "/extension-operation-schedules"
        || path.starts_with("/extension-operation-schedules/")
        || path == "/extensions/{extension_id}/operation-schedules"
        || path == "/extensions/{extension_id}/operations"
    {
        return Some(Policy {
            permission: Permission::ExtensionsManage,
            target: TargetKind::None,
        });
    }
    // Interactive runs are user-scoped. Handlers additionally authorize every
    // selected record and restrict run access to the initiator or operators.
    if path == "/extensions/{extension_id}/{contribution_id}/operations"
        || path == "/extension-runs"
        || path.starts_with("/extension-runs/")
    {
        return Some(Policy {
            permission: Permission::RecordsRead,
            target: TargetKind::ExtensionRun,
        });
    }
    // Starting from a file means importing it, so it needs the same grant as an
    // extension command. The handler also checks the action accepts a file.
    if path == "/extensions/{extension_id}/{contribution_id}/command"
        || path == "/extensions/{extension_id}/{contribution_id}/input-uploads"
    {
        return Some(Policy {
            permission: Permission::RecordsWrite,
            target: TargetKind::None,
        });
    }
    if path == "/extensions/runtime"
        || path == "/extensions/{extension_id}/field-notes-source"
        || path == "/extensions/{extension_id}/{contribution_id}/artifact"
        || path == "/extensions/{extension_id}/{contribution_id}/frame-failures"
        || path == "/extensions/{extension_id}/{contribution_id}/storage/{release_id}"
    {
        return Some(Policy {
            permission: Permission::RecordsRead,
            target: TargetKind::None,
        });
    }
    // Even secret names are management data, as they were when secrets
    // belonged to the workspace.
    if path == "/extensions/{extension_id}/secrets"
        || path == "/extensions/{extension_id}/secrets/{name}"
    {
        return Some(Policy {
            permission: Permission::ExtensionsManage,
            target: TargetKind::None,
        });
    }
    if path == "/extensions"
        || path == "/extensions/sideload"
        || path.starts_with("/extensions/{extension_id}")
        || path.starts_with("/extension-failures/")
    {
        return Some(Policy {
            permission: if method == Method::GET {
                Permission::ExtensionsRead
            } else {
                Permission::ExtensionsManage
            },
            target: TargetKind::None,
        });
    }
    if path == "/rules"
        || path == "/rules/validate"
        || path.starts_with("/rules/")
        || path == "/rule-runs"
        || path.starts_with("/rule-runs/")
        || path == "/rule-findings"
        || path.starts_with("/rule-findings/")
    {
        return Some(Policy {
            permission: if method == Method::GET {
                Permission::RulesRead
            } else {
                Permission::RulesManage
            },
            target: TargetKind::None,
        });
    }
    if path == "/workflows"
        || path == "/workflows/validate"
        || path.starts_with("/workflows/")
        || path == "/workflow-runs"
        || path.starts_with("/workflow-runs/")
    {
        return Some(Policy {
            permission: if method == Method::GET {
                Permission::WorkflowsRead
            } else {
                Permission::WorkflowsManage
            },
            target: TargetKind::None,
        });
    }
    if path.starts_with("/agent/") {
        return Some(Policy {
            permission: Permission::AgentsRun,
            target: TargetKind::None,
        });
    }
    if path == "/workspace/invitations/accept" {
        return None;
    }
    // A failed delivery's error can quote the record values it was handling,
    // which `data_health.read` alone, held by viewers, does not cover.
    if path.starts_with("/event-deliveries/") {
        return Some(Policy {
            permission: Permission::RolesManage,
            target: TargetKind::None,
        });
    }
    if path == "/audit-events" {
        return Some(Policy {
            permission: Permission::AuditRead,
            target: TargetKind::None,
        });
    }
    if path == "/workspace/extension-layout" {
        return Some(Policy {
            permission: Permission::ExtensionsManage,
            target: TargetKind::None,
        });
    }
    if path == "/workspace/extensions-mode" {
        return Some(Policy {
            permission: Permission::ExtensionsManage,
            target: TargetKind::None,
        });
    }
    if path == "/workspace/assignable-roles" || path.starts_with("/workspace/grant-targets/") {
        return Some(Policy {
            permission: Permission::MembersManage,
            target: TargetKind::None,
        });
    }
    if path == "/workspace/navigation/sidebar" {
        return Some(Policy {
            permission: Permission::RecordsRead,
            target: TargetKind::WorkspaceNavigation,
        });
    }
    if path == "/workspace/navigation" {
        return Some(Policy {
            permission: Permission::WorkspaceNavigationManage,
            target: TargetKind::None,
        });
    }
    if path == "/workspace/identity-provider"
        || path == "/workspace/members/{member_id}/identity"
        || path == "/workspace/catalog-reset"
    {
        return Some(Policy {
            permission: Permission::WorkspaceManage,
            target: TargetKind::None,
        });
    }
    if path == "/workspace/agent-settings" {
        return Some(Policy {
            permission: Permission::AgentsManage,
            target: TargetKind::None,
        });
    }
    if path == "/workspace/token-permissions" {
        return Some(Policy {
            permission: Permission::TokensManage,
            target: TargetKind::None,
        });
    }
    if path == "/workspace/roles"
        || path == "/workspace/permissions"
        || path.starts_with("/workspace/roles/")
    {
        return Some(Policy {
            permission: Permission::RolesManage,
            target: TargetKind::None,
        });
    }
    if path == "/workspace/users"
        || path == "/workspace/members"
        || path.starts_with("/workspace/members/")
        || path == "/workspace/invitations"
        || path.starts_with("/workspace/invitations/")
        || path == "/workspace/teams"
        || path.starts_with("/workspace/teams/")
    {
        return Some(Policy {
            permission: Permission::MembersManage,
            target: TargetKind::None,
        });
    }
    if path == "/personal-access-tokens" || path.starts_with("/personal-access-tokens/") {
        return Some(Policy {
            permission: Permission::TokensManage,
            target: TargetKind::None,
        });
    }
    if path == "/system/health" || path.starts_with("/data-health/") {
        return Some(Policy {
            permission: Permission::DataHealthRead,
            target: TargetKind::None,
        });
    }
    if path == "/reusable-attributes"
        || path.starts_with("/reusable-attributes/")
        || path.starts_with("/reusable-attribute-revisions/")
        || path == "/reusable-attribute-groups"
        || path == "/reusable-attribute-groups/{group_id}"
    {
        return Some(Policy {
            permission: if method == Method::GET {
                Permission::BlueprintsRead
            } else {
                Permission::BlueprintsWrite
            },
            target: TargetKind::None,
        });
    }
    if path == "/v1/records/{record_id}/reusable-attributes"
        || path == "/v1/records/{record_id}/reusable-attribute-groups/{group_id}"
    {
        return Some(write(TargetKind::RecordId));
    }
    if path == "/blueprints/{blueprint_id}/versions/{version}/record-publications"
        || path == "/blueprints/{blueprint_id}/versions/{version}/record-publications/publish-all"
    {
        return Some(Policy {
            permission: Permission::RecordsPublish,
            target: TargetKind::BlueprintId,
        });
    }
    // Files uploaded before their record exists are part of creating it, so
    // they need the same permission as `POST /v1/records`.
    if path == "/blueprints/{blueprint_id}/file-attributes/{attribute_code}/staged-uploads" {
        return Some(write(TargetKind::None));
    }
    if path.starts_with("/blueprints/by-code/{code}") {
        return Some(Policy {
            permission: blueprint,
            target: TargetKind::BlueprintCode,
        });
    }
    if path.starts_with("/blueprints/{blueprint_id}") {
        return Some(Policy {
            permission: blueprint,
            target: TargetKind::BlueprintId,
        });
    }
    if path == "/blueprints" || path == "/blueprints/catalogue" || path == "/blueprints/validate" {
        return Some(Policy {
            permission: blueprint,
            target: TargetKind::None,
        });
    }
    if path == "/publication-channels" {
        return Some(Policy {
            permission: Permission::ContextsRead,
            target: TargetKind::None,
        });
    }
    if path == "/publication-channels/{context_id}" {
        return Some(Policy {
            permission: Permission::ContextsWrite,
            target: TargetKind::PublicationChannelContext,
        });
    }
    if path == "/contexts/{code}" {
        return Some(Policy {
            permission: if method == Method::GET {
                Permission::ContextsRead
            } else {
                Permission::ContextsWrite
            },
            target: TargetKind::ContextCode,
        });
    }
    if path == "/contexts/id/{id}" {
        return Some(Policy {
            permission: if method == Method::GET {
                Permission::ContextsRead
            } else {
                Permission::ContextsWrite
            },
            target: TargetKind::ContextId,
        });
    }
    if path == "/contexts" {
        return Some(Policy {
            permission: if method == Method::GET {
                Permission::ContextsRead
            } else {
                Permission::ContextsWrite
            },
            target: if method == Method::GET {
                TargetKind::ContextList
            } else {
                TargetKind::None
            },
        });
    }
    // Placing or releasing a hold changes retention for every referencing
    // record, so it is a workspace-level permission rather than record write.
    if path.starts_with("/files/{file_id}/retention-holds") && method != Method::GET {
        return Some(Policy {
            permission: Permission::FilesHold,
            target: TargetKind::None,
        });
    }
    if path.starts_with("/files/{file_id}") {
        return Some(read(TargetKind::FileRead));
    }
    if path == "/v1/records/{record_id}/status-unlock" {
        return Some(Policy {
            permission: Permission::RecordsUnlock,
            target: TargetKind::RecordId,
        });
    }
    if path.starts_with("/v1/records/{record_id}/publications") && method != Method::GET {
        return Some(Policy {
            permission: Permission::RecordsPublish,
            target: TargetKind::RecordId,
        });
    }
    // Duplicating creates a record, which needs a workspace grant like any create.
    if path == "/v1/records/{record_id}/duplicate" {
        return Some(write(TargetKind::None));
    }
    if path.starts_with("/v1/records/{record_id}") || path.starts_with("/records/{record_id}") {
        return Some(if method == Method::DELETE {
            Policy {
                permission: Permission::RecordsDelete,
                target: TargetKind::RecordId,
            }
        } else if method == Method::GET {
            read(TargetKind::RecordId)
        } else {
            write(TargetKind::RecordId)
        });
    }
    if path == "/v1/records" {
        return Some(write(TargetKind::None));
    }
    if path == "/v1/records/batch" {
        return Some(write(TargetKind::RecordBatch));
    }
    if path == "/v1/records/labels"
        || path == "/v1/records/publications"
        || path == "/records/extension-field-notes"
    {
        return Some(read(TargetKind::RecordList));
    }
    if path == "/v1/records/search"
        || path == "/v1/records/default-values"
        || path == "/v1/records/form-assists"
        || path == "/v1/records/form-assist"
        || path == "/v1/records/facets/relationship-tree/children"
        || path == "/v1/records/facets/system-tags"
        || path == "/v1/records/reusable-attributes"
        || path == "/records"
    {
        return Some(read(TargetKind::None));
    }
    None
}

/// The target a route authorizes against, read from the concrete `path` at
/// the position of the target's named parameter in the matched `route`
/// template.
pub(super) fn target(route: &str, path: &str, kind: TargetKind) -> (Option<Uuid>, Option<String>) {
    let parameter = |name: &str| {
        let placeholder = format!("{{{name}}}");
        let position = route
            .split('/')
            .position(|segment| segment == placeholder)?;
        path.split('/').nth(position)
    };
    let id = |name| parameter(name).and_then(|value| value.parse().ok());
    let code = |name| parameter(name).map(str::to_owned);
    match kind {
        TargetKind::None
        | TargetKind::FileRead
        | TargetKind::WorkspaceNavigation
        | TargetKind::ExtensionRun
        | TargetKind::RecordBatch
        | TargetKind::RecordList => (None, None),
        TargetKind::BlueprintId => (id("blueprint_id"), None),
        TargetKind::BlueprintCode => (None, code("code")),
        TargetKind::RecordId => (id("record_id"), None),
        TargetKind::ContextId => (id("id"), None),
        TargetKind::PublicationChannelContext => (id("context_id"), None),
        TargetKind::ContextCode => (None, code("code")),
        TargetKind::ContextList => (None, Some("__context_list__".to_owned())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn incoming_relationship_queries_are_record_reads() {
        let policy = policy(
            &Method::POST,
            "/v1/records/{record_id}/incoming-relationships",
        )
        .unwrap();
        assert_eq!(policy.permission, Permission::RecordsRead);
        assert!(matches!(policy.target, TargetKind::RecordId));
    }

    #[test]
    fn record_publication_lookups_are_reads_filtered_by_the_handler() {
        let lookup = policy(&Method::POST, "/v1/records/publications").unwrap();
        assert_eq!(lookup.permission, Permission::RecordsRead);
        assert!(matches!(lookup.target, TargetKind::RecordList));
    }

    #[test]
    fn record_labels_are_reads_filtered_by_the_handler() {
        let labels = policy(&Method::POST, "/v1/records/labels").unwrap();
        assert_eq!(labels.permission, Permission::RecordsRead);
        assert!(matches!(labels.target, TargetKind::RecordList));
        assert_eq!(
            target(
                "/v1/records/labels",
                "/v1/records/labels",
                TargetKind::RecordList
            ),
            (None, None)
        );
    }

    #[test]
    fn role_grants_require_both_member_and_grant_permissions() {
        for path in [
            "/workspace/members/{member_id}/grants",
            "/workspace/members/{member_id}/grants/{grant_id}",
        ] {
            assert_eq!(
                policy(&Method::POST, path).unwrap().permission,
                Permission::MembersManage
            );
            assert_eq!(additional_permission(path), Some(Permission::RolesGrant));
        }
    }

    #[test]
    fn extension_secrets_need_extension_management_even_to_list() {
        for (method, path) in [
            (Method::GET, "/extensions/{extension_id}/secrets"),
            (Method::PUT, "/extensions/{extension_id}/secrets/{name}"),
            (Method::DELETE, "/extensions/{extension_id}/secrets/{name}"),
        ] {
            assert_eq!(
                policy(&method, path).map(|policy| policy.permission),
                Some(Permission::ExtensionsManage)
            );
        }
    }

    #[test]
    fn identity_provider_needs_workspace_management() {
        for method in [Method::GET, Method::PUT, Method::PATCH, Method::DELETE] {
            assert_eq!(
                policy(&method, "/workspace/identity-provider").map(|policy| policy.permission),
                Some(Permission::WorkspaceManage)
            );
        }
    }

    #[test]
    fn agent_settings_need_agent_management() {
        for method in [Method::GET, Method::PUT] {
            assert_eq!(
                policy(&method, "/workspace/agent-settings").map(|policy| policy.permission),
                Some(Permission::AgentsManage)
            );
        }
    }

    #[test]
    fn directory_is_readable_and_teams_need_member_management() {
        for path in ["/directory", "/directory/users/{user_id}"] {
            assert_eq!(
                policy(&Method::GET, path).unwrap().permission,
                Permission::RecordsRead
            );
        }
        for (method, path) in [
            (Method::GET, "/workspace/teams"),
            (Method::POST, "/workspace/teams"),
            (Method::PATCH, "/workspace/teams/{team_id}"),
            (Method::DELETE, "/workspace/teams/{team_id}"),
        ] {
            assert_eq!(
                policy(&method, path).unwrap().permission,
                Permission::MembersManage,
                "{method} {path}"
            );
        }
    }

    #[test]
    fn workflow_routes_require_read_or_manage_permissions() {
        assert_eq!(
            policy(&Method::GET, "/workflows").unwrap().permission,
            Permission::WorkflowsRead
        );
        assert_eq!(
            policy(&Method::GET, "/workflows/{workflow_id}/versions/1")
                .unwrap()
                .permission,
            Permission::WorkflowsRead
        );
        assert_eq!(
            policy(&Method::POST, "/workflows/validate")
                .unwrap()
                .permission,
            Permission::WorkflowsManage
        );
        assert_eq!(
            policy(&Method::POST, "/workflows/{workflow_id}/disable")
                .unwrap()
                .permission,
            Permission::WorkflowsManage
        );
    }

    #[test]
    fn publication_channel_routes_target_their_context() {
        let context_id = Uuid::new_v4();
        let route = "/publication-channels/{context_id}";
        let policy = policy(&Method::PUT, route).unwrap();
        assert_eq!(policy.permission, Permission::ContextsWrite);
        assert!(matches!(
            policy.target,
            TargetKind::PublicationChannelContext
        ));
        assert_eq!(
            target(
                route,
                &format!("/publication-channels/{context_id}"),
                policy.target
            ),
            (Some(context_id), None)
        );
    }

    #[test]
    fn record_batches_are_authorized_per_operation_by_their_handler() {
        let batch = policy(&Method::POST, "/v1/records/batch").unwrap();
        assert_eq!(batch.permission, Permission::RecordsWrite);
        assert!(matches!(batch.target, TargetKind::RecordBatch));
        assert_eq!(
            target(
                "/v1/records/batch",
                "/v1/records/batch",
                TargetKind::RecordBatch
            ),
            (None, None)
        );
    }

    #[test]
    fn staged_uploads_require_the_record_create_permission() {
        let staged = policy(
            &Method::POST,
            "/blueprints/{blueprint_id}/file-attributes/{attribute_code}/staged-uploads",
        )
        .unwrap();
        let create = policy(&Method::POST, "/v1/records").unwrap();
        assert_eq!(staged.permission, create.permission);
        assert!(matches!(staged.target, TargetKind::None));
        assert!(matches!(create.target, TargetKind::None));
    }

    #[test]
    fn generated_sequence_routes_read_with_blueprints_and_advance_with_publish() {
        let list = policy(&Method::GET, "/blueprints/{blueprint_id}/sequences").unwrap();
        assert_eq!(list.permission, Permission::BlueprintsRead);
        assert!(matches!(list.target, TargetKind::BlueprintId));
        let advance = policy(
            &Method::POST,
            "/blueprints/{blueprint_id}/sequences/{attribute_code}/advance",
        )
        .unwrap();
        assert_eq!(advance.permission, Permission::BlueprintsPublish);
        assert!(matches!(advance.target, TargetKind::BlueprintId));
    }

    #[test]
    fn reusable_attribute_group_changes_require_write_permission() {
        for method in [Method::PATCH, Method::DELETE] {
            assert_eq!(
                policy(&method, "/reusable-attribute-groups/{group_id}")
                    .unwrap()
                    .permission,
                Permission::BlueprintsWrite,
                "{method}"
            );
        }
    }

    #[test]
    fn definition_validation_routes_require_write_permission() {
        for path in [
            "/blueprints/validate",
            "/blueprints/{blueprint_id}/versions/validate",
            "/reusable-attributes/validate",
            "/reusable-attributes/{definition_id}/versions/validate",
        ] {
            assert_eq!(
                policy(&Method::POST, path).unwrap().permission,
                Permission::BlueprintsWrite,
                "{path}"
            );
        }
    }

    #[test]
    fn blueprint_record_publication_routes_require_publish_permission() {
        assert_eq!(
            policy(
                &Method::POST,
                "/blueprints/{blueprint_id}/versions/{version}/record-publications"
            )
            .unwrap()
            .permission,
            Permission::RecordsPublish
        );
        assert_eq!(
            policy(
                &Method::POST,
                "/blueprints/{blueprint_id}/versions/{version}/record-publications/publish-all"
            )
            .unwrap()
            .permission,
            Permission::RecordsPublish
        );
    }

    #[test]
    fn record_publication_routes_require_publish_permission() {
        assert_eq!(
            policy(&Method::POST, "/v1/records/{record_id}/publications")
                .unwrap()
                .permission,
            Permission::RecordsPublish
        );
        assert_eq!(
            policy(
                &Method::POST,
                "/v1/records/{record_id}/publications/publish-all"
            )
            .unwrap()
            .permission,
            Permission::RecordsPublish
        );
    }

    #[test]
    fn solution_pack_inspection_requires_manage_permission() {
        for (method, path) in [
            (Method::POST, "/solution-packs/inspect"),
            (Method::GET, "/presentation-assets"),
            (Method::GET, "/presentation-assets/{asset_id}"),
            (Method::GET, "/presentation-assets/{asset_id}/content"),
            (Method::POST, "/solution-packs/plans"),
            (Method::GET, "/solution-packs/plans/{plan_id}"),
            (Method::POST, "/solution-packs/plans/{plan_id}/apply"),
            (Method::GET, "/solution-packs/applications"),
            (Method::GET, "/solution-packs/applications/{application_id}"),
            (
                Method::POST,
                "/solution-packs/applications/{application_id}/abandon",
            ),
            (
                Method::GET,
                "/solution-packs/applications/{application_id}/checks",
            ),
            (
                Method::POST,
                "/solution-packs/applications/{application_id}/checks",
            ),
            (
                Method::GET,
                "/solution-packs/applications/{application_id}/checks/{run_id}",
            ),
        ] {
            assert_eq!(
                policy(&method, path).unwrap().permission,
                Permission::SolutionPacksManage
            );
        }
        assert!(policy(&Method::POST, "/solution-packs/apply").is_none());
        assert!(policy(&Method::GET, "/solution-packs/future").is_none());
    }

    #[test]
    fn interactive_runs_are_user_scoped_and_annotation_repair_is_managed() {
        for (method, path) in [
            (
                Method::POST,
                "/extensions/{extension_id}/{contribution_id}/operations",
            ),
            (Method::GET, "/extension-runs"),
            (Method::GET, "/extension-runs/{run_id}"),
            (Method::POST, "/extension-runs/{run_id}/cancel"),
            (
                Method::GET,
                "/extension-runs/{run_id}/artifacts/{artifact_id}/download",
            ),
        ] {
            assert_eq!(
                policy(&method, path).unwrap().permission,
                Permission::RecordsRead
            );
        }
        assert_eq!(
            policy(
                &Method::GET,
                "/extensions/{extension_id}/annotation-namespace"
            )
            .unwrap()
            .permission,
            Permission::ExtensionsRead
        );
        for path in [
            "/extensions/{extension_id}/annotation-namespace",
            "/extensions/{extension_id}/annotation-namespace/records/{record_id}",
        ] {
            assert_eq!(
                policy(&Method::POST, path).unwrap().permission,
                Permission::ExtensionsManage
            );
        }
    }

    #[test]
    fn extension_management_routes_require_extension_permissions() {
        for path in [
            "/blueprints/{blueprint_id}/connector-jobs",
            "/blueprint-connector-jobs/{id}/run",
            "/extension-operation-schedules",
            "/extension-operation-schedules/{id}",
            "/extensions/{extension_id}/operation-schedules",
        ] {
            assert_eq!(
                policy(&Method::PATCH, path).unwrap().permission,
                Permission::ExtensionsManage
            );
        }
        assert_eq!(
            policy(&Method::GET, "/extension-registries/updates")
                .unwrap()
                .permission,
            Permission::ExtensionsRead
        );
        assert_eq!(
            policy(&Method::GET, "/extensions").unwrap().permission,
            Permission::ExtensionsRead
        );
        // The configuration editor is part of the management page.
        for path in [
            "/extensions/{extension_id}/configuration-editor",
            "/extensions/{extension_id}/configuration-editor-artifact",
        ] {
            assert_eq!(
                policy(&Method::GET, path).unwrap().permission,
                Permission::ExtensionsRead
            );
        }
        assert_eq!(
            policy(&Method::POST, "/extensions").unwrap().permission,
            Permission::ExtensionsManage
        );
        assert_eq!(
            policy(&Method::POST, "/extensions/sideload")
                .unwrap()
                .permission,
            Permission::ExtensionsManage
        );
        assert_eq!(
            policy(&Method::POST, "/extensions/{extension_id}/upgrade-archive")
                .unwrap()
                .permission,
            Permission::ExtensionsManage
        );
        assert_eq!(
            policy(
                &Method::POST,
                "/extensions/{extension_id}/{contribution_id}/input-uploads"
            )
            .unwrap()
            .permission,
            Permission::RecordsWrite
        );
        for method in [Method::GET, Method::PUT] {
            assert_eq!(
                policy(&method, "/workspace/extension-layout")
                    .unwrap()
                    .permission,
                Permission::ExtensionsManage
            );
        }
        assert_eq!(
            policy(&Method::POST, "/extensions/{extension_id}/enable")
                .unwrap()
                .permission,
            Permission::ExtensionsManage
        );
        for path in [
            "/extensions/{extension_id}/operations",
            "/extension-operation-runs",
            "/extension-operation-runs/{id}/cancel",
            "/extension-operation-runs/{id}/replay",
        ] {
            assert_eq!(
                policy(&Method::POST, path).unwrap().permission,
                Permission::ExtensionsManage
            );
        }
        assert_eq!(
            policy(
                &Method::GET,
                "/extensions/{extension_id}/{contribution_id}/artifact"
            )
            .unwrap()
            .permission,
            Permission::RecordsRead
        );
        assert_eq!(
            policy(
                &Method::POST,
                "/extensions/{extension_id}/{contribution_id}/storage/{release_id}"
            )
            .unwrap()
            .permission,
            Permission::RecordsRead
        );
        assert_eq!(
            policy(
                &Method::POST,
                "/extensions/{extension_id}/{contribution_id}/frame-failures"
            )
            .unwrap()
            .permission,
            Permission::RecordsRead
        );
        assert_eq!(
            policy(
                &Method::POST,
                "/extensions/{extension_id}/{contribution_id}/command"
            )
            .unwrap()
            .permission,
            Permission::RecordsWrite
        );
    }
}
