//! The member API's routes by area, mounted by [`super::router`].

use super::*;

/// Every route behind member authorization.
pub(super) fn member_routes() -> Router<AppState> {
    Router::new()
        .merge(agent_routes())
        .merge(extensions_routes())
        .merge(solution_packs_routes())
        .merge(account_routes())
        .merge(workspace_routes())
        .merge(automation_routes())
        .merge(blueprints_routes())
        .merge(records_routes())
}

/// Agent conversations, runs and approvals.
fn agent_routes() -> Router<AppState> {
    Router::new()
        .route("/agent/conversations", post(agents::create_conversation))
        .route(
            "/agent/conversations/search",
            get(agents::search_conversations),
        )
        .route(
            "/agent/conversations/{conversation_id}",
            get(agents::get_conversation)
                .patch(agents::update_conversation)
                .delete(agents::delete_conversation),
        )
        .route(
            "/agent/conversations/{conversation_id}/auto-approval",
            put(agents::set_auto_approval),
        )
        .route(
            "/agent/conversations/{conversation_id}/messages",
            get(agents::list_messages).post(agents::send_message),
        )
        .route(
            "/agent/conversations/{conversation_id}/uploads",
            // The handler streams each file to disk and enforces
            // `max_upload_file_bytes` and `max_upload_files` itself.
            post(files::upload_conversation)
                .layer(axum::extract::DefaultBodyLimit::disable())
                .layer(axum::middleware::from_fn(
                    multipart_limit::limit_multipart_framing,
                )),
        )
        .route(
            "/agent/conversations/{conversation_id}/runs",
            get(agents::list_runs),
        )
        .route("/agent/runs/{run_id}", get(agents::get_run))
        .route("/agent/runs/{run_id}/events", get(agents::stream_events))
        .route("/agent/approvals", get(agents::list_pending_approvals))
        .route(
            "/agent/tool-calls/{tool_call_id}/approve",
            post(agents::approve),
        )
        .route(
            "/agent/tool-calls/{tool_call_id}/reject",
            post(agents::reject),
        )
        .route("/agent/smart-fill", post(records::smart_fill_record_form))
        .route_layer(axum::middleware::from_fn(agents::require_agents_enabled))
}

/// Extensions: registries, lifecycle, operations, connections and exports.
fn extensions_routes() -> Router<AppState> {
    Router::new()
        .route(
            "/extension-registries",
            get(extension_registries::list).post(extension_registries::create),
        )
        .route(
            "/extension-registries/discover",
            get(extension_registries::discover),
        )
        .route(
            "/extension-registries/updates",
            get(extension_registries::updates),
        )
        .route(
            "/extension-registries/extensions/{owner}/{repository}",
            get(extension_registries::extension_details),
        )
        .route(
            "/extension-registries/extensions/{owner}/{repository}/icon",
            get(extension_registries::extension_icon),
        )
        .route(
            "/extension-registries/{id}",
            axum::routing::delete(extension_registries::remove),
        )
        .route(
            "/extensions",
            get(extensions::list).post(extensions::install),
        )
        .route(
            "/extensions/{extension_id}/upgrade-archive",
            post(extensions::upgrade_archive).layer(axum::extract::DefaultBodyLimit::max(
                MAX_EXTENSION_ARCHIVE_BYTES,
            )),
        )
        .route(
            "/extensions/sideload",
            post(extensions::sideload).layer(axum::extract::DefaultBodyLimit::max(
                MAX_EXTENSION_ARCHIVE_BYTES,
            )),
        )
        .route("/extensions/runtime", get(extensions::runtime))
        .route(
            "/extension-operation-runs",
            get(extensions::list_operation_runs),
        )
        .route(
            "/extension-operation-runs/{id}",
            get(extensions::get_operation_run),
        )
        .route(
            "/extension-operation-runs/{run_id}/artifacts",
            get(extensions::list_operation_artifacts),
        )
        .route(
            "/extension-operation-runs/{run_id}/deliveries",
            get(extensions::list_operation_deliveries),
        )
        .route(
            "/extension-operation-runs/{run_id}/artifacts/{artifact_id}/download",
            get(extensions::download_operation_artifact),
        )
        .route(
            "/extension-operation-runs/{id}/cancel",
            post(extensions::cancel_operation),
        )
        .route(
            "/extension-operation-runs/{id}/replay",
            post(extensions::replay_operation),
        )
        .route(
            "/workspace/extensions-mode",
            put(extensions::set_workspace_mode),
        )
        .route(
            "/workspace/extension-allowlist",
            get(extensions::workspace_extension_allowlist),
        )
        .route(
            "/extensions/{extension_id}",
            get(extensions::detail).delete(extensions::remove),
        )
        .route(
            "/extensions/{extension_id}/configuration-editor",
            get(extensions::configuration_editor),
        )
        .route(
            "/extensions/{extension_id}/configuration-editor-artifact",
            get(extensions::configuration_editor_artifact),
        )
        .route(
            "/extensions/{extension_id}/upgrade",
            post(extensions::upgrade),
        )
        .route(
            "/extensions/{extension_id}/configure",
            put(extensions::configure),
        )
        .route("/extensions/{extension_id}/grants", post(extensions::grant))
        .route(
            "/extensions/{extension_id}/grants/{grant_kind}/{grant_id}",
            axum::routing::delete(extensions::revoke),
        )
        .route(
            "/extensions/{extension_id}/enable",
            post(extensions::enable),
        )
        .route(
            "/extensions/{extension_id}/disable",
            post(extensions::disable),
        )
        .route(
            "/extensions/{extension_id}/quarantine",
            post(extensions::quarantine),
        )
        .route(
            "/extensions/{extension_id}/operations",
            post(extensions::start_operation),
        )
        .route(
            "/extensions/{extension_id}/operation-schedules",
            post(extensions::create_operation_schedule),
        )
        .route(
            "/blueprints/{blueprint_id}/connector-jobs",
            get(extensions::list_blueprint_connector_jobs),
        )
        .route(
            "/blueprint-connector-jobs/{id}/run",
            post(extensions::run_blueprint_connector_job),
        )
        .route(
            "/extension-operation-schedules",
            get(extensions::list_operation_schedules),
        )
        .route(
            "/extension-operation-schedules/{id}",
            axum::routing::patch(extensions::update_operation_schedule),
        )
        .route(
            "/extensions/{extension_id}/dev-server-artifact",
            axum::routing::put(extensions::dev_server_artifact).layer(
                axum::extract::DefaultBodyLimit::max(MAX_EXTENSION_ARCHIVE_BYTES),
            ),
        )
        .route(
            "/extensions/{extension_id}/{contribution_id}/input-uploads",
            // Streams and limits the file itself, like record uploads.
            post(files::upload_extension_input)
                .layer(axum::extract::DefaultBodyLimit::disable())
                .layer(axum::middleware::from_fn(
                    multipart_limit::limit_multipart_framing,
                )),
        )
        .route(
            "/extensions/{extension_id}/dev-artifact",
            axum::routing::put(extensions::dev_artifact).layer(
                axum::extract::DefaultBodyLimit::max(crate::extensions::MAX_NATIVE_ARTIFACT_BYTES),
            ),
        )
        .route(
            "/extensions/{extension_id}/{contribution_id}/command",
            post(extensions::command),
        )
        .route(
            "/extensions/{extension_id}/{contribution_id}/operations",
            post(extension_runs::start),
        )
        .route(
            "/extensions/{extension_id}/export-status",
            get(extension_exports::extension_export_status),
        )
        .route(
            "/extensions/{extension_id}/failures/runs",
            get(extension_failures::run_failures),
        )
        .route(
            "/extensions/{extension_id}/failures/deliveries",
            get(extension_failures::delivery_failures),
        )
        .route(
            "/extension-failures/runs",
            get(extension_failures::all_run_failures),
        )
        .route(
            "/extension-failures/deliveries",
            get(extension_failures::all_delivery_failures),
        )
        .route(
            "/extensions/{extension_id}/lifecycle",
            get(extensions::lifecycle),
        )
        .route(
            "/extensions/{extension_id}/export-status/retry",
            post(extension_exports::retry_export),
        )
        .route(
            "/export-status",
            get(extension_exports::workspace_export_status),
        )
        .route(
            "/extensions/{extension_id}/connections",
            get(extension_exports::list_connections).post(extension_exports::create_connection),
        )
        .route(
            "/extensions/{extension_id}/connections/{connection}",
            axum::routing::patch(extension_exports::update_connection)
                .delete(extension_exports::delete_connection),
        )
        .route(
            "/extensions/{extension_id}/connections/{connection}/device-authorization",
            post(extension_exports::start_device_authorization),
        )
        .route(
            "/extensions/{extension_id}/connections/{connection}/device-authorization/poll",
            post(extension_exports::poll_device_authorization),
        )
        .route(
            "/extensions/{extension_id}/connections/{connection}/authorization",
            post(extension_exports::start_browser_authorization),
        )
        .route(
            "/extensions/{extension_id}/connections/{connection}/authorization-code",
            post(extension_exports::exchange_authorization_code),
        )
        .route(
            "/extensions/{extension_id}/connections/{connection}/test",
            post(extension_exports::test_connection),
        )
        .route(
            "/extensions/{extension_id}/host-permission-budgets",
            get(extension_exports::list_budgets),
        )
        .route(
            "/extensions/{extension_id}/host-permission-budgets/{host_permission_id}",
            put(extension_exports::set_budget).delete(extension_exports::clear_budget),
        )
        .route(
            "/blueprint-connector-jobs/{id}/resync",
            post(extension_exports::resync_connector_job),
        )
        .route(
            "/extensions/{extension_id}/exports/{export_id}/preview",
            post(extension_exports::preview_export),
        )
        .route(
            "/public/extension-files/{token}",
            get(extension_exports::public_file),
        )
        .route(
            "/public/extension-oauth/callback",
            get(extension_exports::oauth_callback),
        )
        .route(
            "/public/extension-webhooks/{token}",
            get(extension_webhooks::receive).post(extension_webhooks::receive),
        )
        .route(
            "/extensions/{extension_id}/secrets",
            get(extension_secrets::list),
        )
        .route(
            "/extensions/{extension_id}/secrets/{name}",
            put(extension_secrets::put).delete(extension_secrets::delete),
        )
        .route(
            "/extensions/{extension_id}/webhook-endpoints",
            get(extension_webhooks::list_endpoints).post(extension_webhooks::create_endpoint),
        )
        .route(
            "/extensions/{extension_id}/webhook-endpoints/{endpoint}",
            axum::routing::delete(extension_webhooks::delete_endpoint),
        )
        .route(
            "/extensions/{extension_id}/webhook-endpoints/{endpoint}/rotate",
            post(extension_webhooks::rotate_endpoint),
        )
        .route(
            "/extensions/{extension_id}/annotation-namespace",
            get(extension_runs::annotation_namespace)
                .post(extension_runs::adopt_annotation_namespace),
        )
        .route(
            "/extensions/{extension_id}/annotation-namespace/records/{record_id}",
            post(extension_runs::repair_annotations),
        )
        .route("/extension-runs", get(extension_runs::list))
        .route("/extension-runs/{run_id}", get(extension_runs::detail))
        .route(
            "/extension-runs/{run_id}/cancel",
            post(extension_runs::cancel),
        )
        .route(
            "/extension-runs/{run_id}/artifacts/{artifact_id}/download",
            get(extension_runs::download),
        )
        .route(
            "/extensions/{extension_id}/{contribution_id}/storage/{release_id}",
            post(extensions::storage),
        )
        .route(
            "/extensions/{extension_id}/{contribution_id}/artifact",
            get(extensions::artifact),
        )
        .route(
            "/extensions/{extension_id}/{contribution_id}/frame-failures",
            post(extensions::frame_failure),
        )
        .route(
            "/extensions/{extension_id}/field-notes-source",
            get(extension_field_notes::client_source),
        )
        .route(
            "/workspace/extension-layout",
            get(extensions::workspace_extension_layout)
                .put(extensions::update_workspace_extension_layout),
        )
        .route(
            "/publication-channels",
            get(contexts::list_publication_channels),
        )
        .route(
            "/publication-channels/{context_id}",
            put(contexts::set_publication_channel),
        )
}

/// Solution packs and presentation assets.
fn solution_packs_routes() -> Router<AppState> {
    Router::new()
        .route("/presentation-assets", get(presentation_assets::list))
        .route(
            "/presentation-assets/{asset_id}",
            get(presentation_assets::get),
        )
        .route(
            "/presentation-assets/{asset_id}/content",
            get(presentation_assets::content),
        )
        .route(
            "/solution-packs/inspect",
            post(solution_packs::inspect).layer(axum::extract::DefaultBodyLimit::max(
                MAX_SOLUTION_PACK_ARCHIVE_BYTES,
            )),
        )
        .route(
            "/solution-packs/catalog",
            get(solution_pack_installs::catalog),
        )
        .route(
            "/solution-packs/catalog/{pack_id}/icon",
            get(solution_pack_installs::catalog_icon),
        )
        .route(
            "/solution-packs/installs",
            get(solution_pack_installs::list).post(solution_pack_installs::create),
        )
        .route(
            "/solution-packs/installs/{install_id}",
            get(solution_pack_installs::get),
        )
        .route(
            "/solution-packs/installs/{install_id}/start",
            post(solution_pack_installs::start),
        )
        .route(
            "/solution-packs/applications/{application_id}/undo",
            get(solution_pack_installs::preview_undo).post(solution_pack_installs::undo),
        )
        .route(
            "/solution-packs/plans",
            post(solution_packs::create_plan).layer(axum::extract::DefaultBodyLimit::max(
                MAX_SOLUTION_PACK_ARCHIVE_BYTES + SOLUTION_PACK_PLAN_FIELDS_BYTES,
            )),
        )
        .route(
            "/solution-packs/plans/{plan_id}",
            get(solution_packs::get_plan),
        )
        .route(
            "/solution-packs/plans/{plan_id}/apply",
            post(solution_packs::apply_plan),
        )
        .route(
            "/solution-packs/applications",
            get(solution_packs::list_applications),
        )
        .route(
            "/solution-packs/applications/{application_id}",
            get(solution_packs::get_application),
        )
        .route(
            "/solution-packs/applications/{application_id}/abandon",
            post(solution_packs::abandon_application),
        )
        .route(
            "/solution-packs/applications/{application_id}/checks",
            get(solution_packs::list_check_runs).post(solution_packs::rerun_checks),
        )
        .route(
            "/solution-packs/applications/{application_id}/checks/{run_id}",
            get(solution_packs::get_check_run),
        )
}

/// Sign-in, sessions, notifications and personal tokens.
fn account_routes() -> Router<AppState> {
    Router::new()
        .route("/system/health", get(system::health))
        .route("/auth/sample-logins", get(sessions::sample_logins))
        .route("/client-config", get(client_config::client_config))
        .route("/auth/discover", post(sessions::discover))
        .route("/auth/login", post(sessions::login))
        .route("/auth/login/two-step", post(sessions::login_two_step))
        .route("/auth/login/workspace", post(sessions::login_workspace))
        .route("/auth/workspaces", get(sessions::account_workspaces))
        .route("/auth/workspaces/switch", post(sessions::switch_workspace))
        .route("/auth/two-step", get(two_step::status))
        .route("/auth/two-step/totp", post(two_step::begin_totp))
        .route("/auth/two-step/totp/confirm", post(two_step::confirm_totp))
        .route(
            "/auth/two-step/recovery-codes",
            post(two_step::regenerate_recovery_codes),
        )
        .route("/auth/two-step/disable", post(two_step::disable))
        .route("/auth/two-step/verify", post(two_step::verify_session))
        .route(
            "/workspace/two-step-requirement",
            get(two_step::requirement).put(two_step::set_requirement),
        )
        .route(
            "/auth/password-reset",
            post(sessions::request_password_reset),
        )
        .route(
            "/auth/password-reset/inspect",
            post(sessions::inspect_password_reset),
        )
        .route(
            "/auth/password-reset/confirm",
            post(sessions::confirm_password_reset),
        )
        .route("/auth/session", get(sessions::current_session))
        .route("/auth/access", post(sessions::check_access))
        .route(
            "/auth/preferences",
            axum::routing::patch(sessions::update_preferences),
        )
        .route(
            "/auth/display-name",
            axum::routing::put(sessions::update_display_name).delete(sessions::clear_display_name),
        )
        .route(
            "/auth/avatar",
            axum::routing::put(files::upload_avatar)
                .delete(files::delete_avatar)
                .layer(axum::extract::DefaultBodyLimit::max(
                    files::AVATAR_MAX_BODY_BYTES,
                )),
        )
        .route("/notifications", get(notifications::list))
        .route(
            "/notifications/unread-count",
            get(notifications::unread_count),
        )
        .route(
            "/notifications/read-all",
            post(notifications::mark_all_read),
        )
        .route(
            "/notifications/{notification_id}",
            get(notifications::get)
                .patch(notifications::update)
                .delete(notifications::delete),
        )
        .route("/auth/oidc/start", post(oidc::start))
        .route("/auth/oidc/callback/{workspace_id}", get(oidc::callback))
        .route("/auth/oidc/invitation", post(oidc::invitation_options))
        .route("/auth/oidc/link", get(oidc::link_status).post(oidc::link))
        .route("/auth/cli-login/requests", post(cli_login::start))
        .route("/auth/cli-login/token", post(cli_login::redeem))
        .route("/auth/cli-login/requests/{user_code}", get(cli_login::show))
        .route(
            "/auth/cli-login/requests/{user_code}/approve",
            post(cli_login::approve),
        )
        .route(
            "/auth/cli-login/requests/{user_code}/deny",
            post(cli_login::deny),
        )
        .route("/auth/logout", post(sessions::logout))
        .route("/auth/renew", post(sessions::renew))
        .route("/auth/password", post(sessions::change_password))
        .route("/auth/account/delete", post(sessions::delete_account))
        .route("/onboarding/complete", post(members::complete_onboarding))
        .route(
            "/personal-access-tokens",
            get(tokens::list).post(tokens::create),
        )
        .route(
            "/personal-access-tokens/{token_id}",
            axum::routing::delete(tokens::revoke),
        )
}

/// Workspace settings, members, health and audit.
fn workspace_routes() -> Router<AppState> {
    Router::new()
        .route(
            "/workspace/members/{member_id}/identity",
            axum::routing::delete(oidc::unlink_member),
        )
        .route(
            "/data-health/background-processing",
            get(data_health::background_processing_status),
        )
        .route(
            "/data-health/summary",
            get(data_health::data_health_summary),
        )
        .route(
            "/data-health/blueprints",
            get(data_health::data_health_blueprints),
        )
        .route(
            "/data-health/freshness",
            get(data_health::data_health_freshness),
        )
        .route(
            "/data-health/completeness",
            get(data_health::data_health_completeness),
        )
        .route(
            "/data-health/contexts",
            get(data_health::data_health_contexts),
        )
        .route(
            "/data-health/relationships",
            get(data_health::data_health_relationships),
        )
        .route(
            "/data-health/storage",
            get(data_health::data_health_storage),
        )
        .route(
            "/data-health/refresh",
            post(data_health::refresh_data_health),
        )
        .route("/audit-events", get(audit_events::list))
        .route(
            "/lexicon/entries",
            get(lexicon::list)
                .put(lexicon::upsert)
                .delete(lexicon::delete),
        )
        .route("/lexicon/export", get(lexicon::export))
        .route(
            "/lexicon/import",
            post(lexicon::import).layer(axum::extract::DefaultBodyLimit::max(
                lexicon::MAX_IMPORT_BYTES,
            )),
        )
        .route("/lexicon/report", get(lexicon::report))
        .route(
            "/saved-views",
            get(saved_views::list).post(saved_views::create),
        )
        .route(
            "/saved-views/{id}",
            get(saved_views::get)
                .put(saved_views::update)
                .delete(saved_views::delete),
        )
        .route("/view-state-links", post(saved_views::create_link))
        .route("/view-state-links/{id}", get(saved_views::get_link))
        .route(
            "/event-deliveries/dead-letters",
            get(event_deliveries::list),
        )
        .route(
            "/event-deliveries/{consumer_id}/{event_id}/replay",
            post(event_deliveries::replay),
        )
        .route(
            "/workspace/identity-provider",
            get(identity_providers::get)
                .put(identity_providers::put)
                .patch(identity_providers::patch)
                .delete(identity_providers::delete),
        )
        .route("/workspace/roles", get(roles::list).post(roles::create))
        .route(
            "/workspace/navigation",
            get(workspace_navigation::configured).put(workspace_navigation::update),
        )
        .route(
            "/workspace/agent-settings",
            get(agent_settings::configured).put(agent_settings::update),
        )
        .route("/workspace/agent-usage", get(agent_settings::usage))
        .route(
            "/workspace/tag-colors",
            get(tag_colors::get).patch(tag_colors::update),
        )
        .route("/workspace/catalog-reset", post(catalog_reset::reset))
        .route("/workspace/usage", get(workspace_usage::get))
        .route(
            "/workspace/exports",
            get(workspace_exports::list).post(workspace_exports::start),
        )
        .route(
            "/workspace/exports/{workspace_export_id}",
            get(workspace_exports::get),
        )
        .route(
            "/workspace/exports/{workspace_export_id}/download",
            get(workspace_exports::download),
        )
        .route(
            "/workspace/navigation/sidebar",
            get(workspace_navigation::sidebar),
        )
        .route(
            "/workspace/assignable-roles",
            get(roles::list_assignable_roles),
        )
        .route("/workspace/permissions", get(roles::list_permissions))
        .route(
            "/workspace/token-permissions",
            get(roles::list_token_permissions),
        )
        .route(
            "/workspace/grant-targets/{scope_type}",
            get(roles::list_grant_targets),
        )
        .route("/workspace/roles/{role_id}", put(roles::update))
        .route(
            "/workspace/roles/{role_id}/duplicate",
            post(roles::duplicate),
        )
        .route("/workspace/roles/{role_id}/retire", post(roles::retire))
        .route("/directory", get(teams::directory))
        .route("/directory/users/{user_id}", get(teams::directory_user))
        .route("/workspace/teams", get(teams::list).post(teams::create))
        .route(
            "/workspace/teams/{team_id}",
            axum::routing::patch(teams::update).delete(teams::delete),
        )
        .route("/workspace/members", get(members::list_members))
        .route(
            "/workspace/members/{member_id}",
            put(members::update_member),
        )
        .route(
            "/workspace/members/{member_id}/grants",
            post(members::grant_role),
        )
        .route(
            "/workspace/members/{member_id}/grants/{grant_id}",
            axum::routing::delete(members::revoke_role),
        )
        .route(
            "/workspace/members/{member_id}/transfer-ownership",
            post(members::transfer_ownership),
        )
        .route(
            "/workspace/invitations",
            get(members::list_invitations).post(members::create_invitation),
        )
        .route("/workspace/users", post(members::create_workspace_user))
        .route(
            "/workspace/invitations/{invitation_id}",
            axum::routing::delete(members::revoke_invitation),
        )
        .route(
            "/workspace/invitations/accept",
            post(members::accept_invitation),
        )
}

/// Rules and workflows.
fn automation_routes() -> Router<AppState> {
    Router::new()
        .route("/rules", get(rules::list).post(rules::create))
        .route("/rules/validate", post(rules::validate))
        .route("/rules/{rule_id}", get(rules::get).put(rules::update))
        .route("/rules/{rule_id}/revisions", get(rules::revisions))
        .route("/rules/{rule_id}/revisions/{version}", get(rules::revision))
        .route("/rules/{rule_id}/enable", post(rules::enable))
        .route("/rules/{rule_id}/disable", post(rules::disable))
        .route("/rules/{rule_id}/run-now", post(rules::run_now))
        .route("/rule-runs", get(rules::list_runs))
        .route("/rule-runs/{run_id}", get(rules::get_run))
        .route("/rule-runs/{run_id}/replay", post(rules::replay_run))
        .route("/rule-findings", get(rules::findings))
        .route("/rule-findings/count", get(rules::finding_count))
        .route("/rule-findings/recheck", post(rules::recheck_record))
        .route("/rule-findings/acknowledge", post(rules::acknowledge_many))
        .route(
            "/rule-findings/{finding_id}/acknowledge",
            post(rules::acknowledge),
        )
        .route("/workflows", get(workflows::list).post(workflows::create))
        .route("/workflows/validate", post(workflows::validate))
        .route("/workflows/{workflow_id}", get(workflows::get))
        .route(
            "/workflows/{workflow_id}/versions",
            get(workflows::list_versions).post(workflows::create_revision),
        )
        .route(
            "/workflows/{workflow_id}/versions/{version}",
            get(workflows::get_version),
        )
        .route(
            "/workflows/{workflow_id}/versions/{version}/publish",
            post(workflows::publish),
        )
        .route(
            "/workflows/{workflow_id}/versions/{version}/enable",
            post(workflows::enable),
        )
        .route("/workflows/{workflow_id}/run-now", post(workflows::run_now))
        .route("/workflows/{workflow_id}/disable", post(workflows::disable))
        .route("/workflow-runs", get(workflows::list_runs))
        .route("/workflow-runs/summary", get(workflows::run_summaries))
        .route(
            "/workflow-runs/{run_id}/targets",
            get(workflows::list_run_targets),
        )
        .route(
            "/workflow-runs/{run_id}/replay",
            post(workflows::replay_run),
        )
}

/// Blueprints, contexts and reusable attributes.
fn blueprints_routes() -> Router<AppState> {
    Router::new()
        .route(
            "/blueprints",
            get(blueprints::list_record_blueprints).post(blueprints::create_blueprint),
        )
        .route("/blueprints/validate", post(blueprints::validate_blueprint))
        .route(
            "/reusable-attributes",
            get(reusable_attributes::list).post(reusable_attributes::create),
        )
        .route(
            "/reusable-attributes/validate",
            post(reusable_attributes::validate),
        )
        .route(
            "/reusable-attributes/{definition_id}/versions",
            post(reusable_attributes::create_revision),
        )
        .route(
            "/reusable-attributes/{definition_id}/versions/validate",
            post(reusable_attributes::validate_revision),
        )
        .route(
            "/reusable-attribute-revisions/{revision_id}/publish",
            post(reusable_attributes::publish_revision),
        )
        .route(
            "/reusable-attribute-groups",
            get(reusable_attributes::list_groups).post(reusable_attributes::create_group),
        )
        .route(
            "/reusable-attribute-groups/{group_id}",
            axum::routing::patch(reusable_attributes::update_group)
                .delete(reusable_attributes::delete_group),
        )
        .route("/blueprints/catalogue", get(blueprints::list_blueprints))
        .route(
            "/blueprints/{blueprint_id}/versions",
            get(blueprints::list_blueprint_revisions).post(blueprints::create_blueprint_revision),
        )
        .route(
            "/blueprints/{blueprint_id}/versions/validate",
            post(blueprints::validate_blueprint_revision),
        )
        .route("/blueprints/{blueprint_id}", get(blueprints::get_blueprint))
        .route(
            "/blueprints/{blueprint_id}/archive",
            post(blueprints::archive_blueprint),
        )
        .route(
            "/blueprints/{blueprint_id}/restore",
            post(blueprints::restore_blueprint),
        )
        .route(
            "/blueprints/{blueprint_id}/versions/{version}",
            get(blueprints::get_blueprint_revision),
        )
        .route(
            "/blueprints/{blueprint_id}/versions/{version}/publish",
            post(blueprints::publish_blueprint_revision),
        )
        .route(
            "/blueprints/{blueprint_id}/versions/{version}/record-publications",
            post(blueprints::publish_blueprint_records),
        )
        .route(
            "/blueprints/{blueprint_id}/versions/{version}/record-publications/publish-all",
            post(blueprints::publish_blueprint_records_all_channels),
        )
        .route(
            "/blueprints/{blueprint_id}/migration-batches",
            get(blueprints::list_blueprint_migration_batches),
        )
        .route(
            "/blueprints/{blueprint_id}/versions/{version}/safe-migration-impact",
            get(blueprints::safe_blueprint_migration_impact),
        )
        .route(
            "/blueprints/{blueprint_id}/versions/{version}/safe-migration-batches",
            post(blueprints::start_safe_blueprint_migration_batch),
        )
        .route(
            "/blueprints/{blueprint_id}/sequences",
            get(blueprints::list_generated_sequences),
        )
        .route(
            "/blueprints/{blueprint_id}/sequences/{attribute_code}/advance",
            post(blueprints::advance_generated_sequence),
        )
        .route(
            "/blueprints/by-code/{code}",
            get(blueprints::get_blueprint_by_code),
        )
        .route(
            "/blueprints/by-code/{code}/versions/{version}",
            get(blueprints::get_blueprint_by_code_and_version),
        )
        .route(
            "/blueprints/by-code/{code}/incoming-relationships",
            get(blueprints::list_incoming_relationship_blueprints),
        )
        .route(
            "/contexts",
            get(contexts::list_contexts).post(contexts::create_context),
        )
        .route("/contexts/{code}", get(contexts::get_context))
        .route(
            "/contexts/id/{id}",
            put(contexts::update_context).delete(contexts::delete_context),
        )
        .route(
            "/blueprints/{blueprint_id}/file-attributes/{attribute_code}/staged-uploads",
            // Streams and limits each file itself, like record uploads.
            post(files::upload_staged)
                .layer(axum::extract::DefaultBodyLimit::disable())
                .layer(axum::middleware::from_fn(
                    multipart_limit::limit_multipart_framing,
                )),
        )
}

/// Records and files.
fn records_routes() -> Router<AppState> {
    Router::new()
        .route(
            "/v1/records/{record_id}/export-status",
            get(extension_exports::record_export_status),
        )
        .route(
            "/v1/records/reusable-attributes",
            get(reusable_attributes::list_blueprint_filter_fields),
        )
        .route(
            "/v1/records/{record_id}/reusable-attributes",
            post(reusable_attributes::attach),
        )
        .route(
            "/v1/records/{record_id}/reusable-attribute-groups/{group_id}",
            post(reusable_attributes::attach_group),
        )
        .route(
            "/v1/records/search",
            post(record_reads::search_record_previews),
        )
        .route("/v1/records/export", post(record_imports::export))
        .route(
            "/v1/record-imports",
            get(record_imports::list)
                .post(record_imports::upload)
                .layer(axum::extract::DefaultBodyLimit::max(
                    crate::model::MAX_CSV_IMPORT_BYTES,
                )),
        )
        .route("/v1/record-imports/{import_id}", get(record_imports::get))
        .route("/v1/record-import-options", get(record_imports::options))
        .route(
            "/v1/record-imports/{import_id}/preview",
            post(record_imports::preview),
        )
        .route(
            "/v1/record-imports/{import_id}/start",
            post(record_imports::start),
        )
        .route(
            "/v1/record-imports/{import_id}/cancel",
            post(record_imports::cancel),
        )
        .route("/v1/records/labels", post(record_reads::record_labels))
        .route(
            "/v1/records/default-values",
            post(record_reads::default_values),
        )
        .route("/v1/records/form-assists", get(extension_form_assist::list))
        .route("/v1/records/form-assist", post(extension_form_assist::run))
        .route(
            "/v1/records/publications",
            post(record_reads::record_publications),
        )
        .route(
            "/v1/records/facets/relationship-tree/children",
            post(record_reads::relationship_tree_facet_children),
        )
        .route(
            "/v1/records/facets/system-tags",
            post(record_reads::system_tag_facet),
        )
        .route("/v1/records", post(records::create_record_form))
        .route("/v1/records/batch", post(records::apply_record_batch))
        .route(
            "/v1/records/{record_id}",
            get(records::get_record_form).put(records::update_record_form),
        )
        .route(
            "/v1/records/{record_id}/duplicate",
            post(records::duplicate_record),
        )
        .route(
            "/v1/records/{record_id}/duplicate/preview",
            get(records::duplicate_record_preview),
        )
        .route(
            "/v1/records/{record_id}/incoming-relationships",
            post(records::list_incoming_relationships),
        )
        .route(
            "/v1/records/{record_id}/publications",
            get(records::list_record_publications).post(records::publish_record),
        )
        .route(
            "/v1/records/{record_id}/publications/readiness",
            get(records::record_publication_readiness),
        )
        .route(
            "/v1/records/{record_id}/publications/unpublish",
            post(records::unpublish_record),
        )
        .route(
            "/v1/records/{record_id}/publications/publish-all",
            post(records::publish_record_all_channels),
        )
        .route(
            "/v1/records/{record_id}/blueprint-migration/preview",
            post(records::preview_record_migration),
        )
        .route(
            "/v1/records/{record_id}/blueprint-migration",
            post(records::migrate_record_to_latest),
        )
        .route(
            "/records/{record_id}/file-attributes/{attribute_code}/uploads",
            post(files::upload)
                .layer(axum::extract::DefaultBodyLimit::disable())
                .layer(axum::middleware::from_fn(
                    multipart_limit::limit_multipart_framing,
                )),
        )
        .route(
            "/records/{record_id}/file-attributes/{attribute_code}/references",
            put(files::update_references),
        )
        .route(
            "/v1/records/{record_id}/status-transitions",
            get(record_controls::status_transitions),
        )
        .route(
            "/v1/records/{record_id}/status-unlock",
            post(record_controls::unlock_status),
        )
        .route(
            "/v1/records/{record_id}/approvals",
            get(record_controls::approvals),
        )
        .route(
            "/v1/records/{record_id}/retention-holds",
            get(record_controls::record_holds),
        )
        .route(
            "/files/{file_id}/retention-holds",
            get(record_controls::file_holds).post(record_controls::place_hold),
        )
        .route(
            "/files/{file_id}/retention-holds/{hold_id}/release",
            post(record_controls::release_hold),
        )
        .route("/files/{file_id}", get(files::metadata))
        .route("/files/{file_id}/download", get(files::download_original))
        .route(
            "/files/{file_id}/variants/{kind}/download",
            get(files::download_variant),
        )
        .route(
            "/v1/records/{record_id}/comments",
            get(record_comments::list).post(record_comments::create),
        )
        .route(
            "/v1/records/{record_id}/comments/count",
            get(record_comments::count),
        )
        .route(
            "/v1/records/{record_id}/comments/{comment_id}",
            axum::routing::patch(record_comments::update).delete(record_comments::delete),
        )
        .route(
            "/v1/records/{record_id}/rule-findings",
            get(rules::record_findings),
        )
        .route(
            "/v1/records/{record_id}/rule-findings/count",
            get(rules::record_finding_count),
        )
        .route("/v1/records/{record_id}/rule-runs", get(rules::record_runs))
        .route("/v1/records/{record_id}/rules", get(rules::record_rules))
        .route(
            "/v1/records/{record_id}/movements",
            get(records::get_movement_ledger),
        )
        .route("/records", get(record_reads::list_previews))
        .route(
            "/records/{record_id}",
            get(record_reads::get_record).delete(records::delete_record),
        )
        .route(
            "/records/{record_id}/preview",
            get(record_reads::get_preview),
        )
        .route(
            "/records/{record_id}/events",
            get(record_events::stream_record_changes),
        )
        .route(
            "/records/{record_id}/resolved-preview",
            get(record_reads::get_resolved_preview),
        )
        .route(
            "/records/extension-field-notes",
            post(extension_field_notes::post),
        )
        .route(
            "/records/{record_id}/hierarchy",
            get(record_reads::get_record_hierarchy),
        )
        .route("/records/{record_id}/values", post(records::append_values))
        .route(
            "/records/{record_id}/changes",
            get(records::get_record_changes),
        )
        .route(
            "/records/{record_id}/values/history",
            get(records::get_value_history),
        )
        .route(
            "/records/{record_id}/values/history/{history_id}/restore",
            post(records::restore_value),
        )
        .route(
            "/records/{record_id}/relationships/replace",
            post(records::replace_relationships),
        )
        .route(
            "/records/{record_id}/relationships/remove",
            post(records::remove_relationships),
        )
        .route(
            "/records/{record_id}/values/current",
            get(records::get_current_values),
        )
}
